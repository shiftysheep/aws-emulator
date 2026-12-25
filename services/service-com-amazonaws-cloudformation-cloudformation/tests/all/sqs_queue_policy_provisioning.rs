// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares a queue's access policy really applies it — in SQS.
//!
//! The rule under test: **a resource type whose configuration IS an attribute of another
//! service's resource is deployed by writing that attribute, so a stack that reports
//! `CREATE_COMPLETE` has left the owning service holding it.** A queue's access policy is
//! its `Policy` attribute, and the two resource types that carry one — `AWS::SQS::QueuePolicy`
//! for a list of queues and `AWS::SQS::QueueInlinePolicy` for a single queue — therefore
//! deploy as a `SetQueueAttributes`: after the create waiter returns, `GetQueueAttributes`
//! reports the rendered document, the principal it grants can really use the queue, and a
//! stack update that stops granting it REVOKES that access. Four services have to agree for
//! that to hold (CloudFormation makes the call, SQS serves and then enforces it, IAM and STS
//! vend the principal), so the suite mounts all four on the one engine — in the crate whose
//! provisioning it is about, the way the other queue-deploying suites of this target do.
//!
//! The rows differ along what the rule generalises over: which of the two types carries the
//! document and therefore which property names the queue, how many queues one policy
//! resource applies to, and whether the stack's next revision keeps the grant, states a
//! different one or drops the policy resource altogether.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The element reader and the form encoder this target already has, rather than a second copy
// carried in this suite.
use crate::harness::{xml_text, xml_texts};
use crate::stack_lifecycle::form_encode;

/// The region every request here is signed for, and so the region the stack's queues, their
/// ARNs and the role belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN and queue url this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// The access key id the stack owner's calls present: the account's own published
/// credential, which holds no IAM policies and keeps full control of its own queues.
const OWNER_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// How long a settling stack is given before this suite gives up, and how long a poll waits
/// between looks: the wait is for the CONDITION — the stack leaving its `*_IN_PROGRESS`
/// status — so no outcome here depends on how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// The error shape SQS's awsJson1_0 answer names an authorization refusal by: the shape id of
/// the request framework that decides authorization, which is what a client resolves
/// `AccessDeniedException` from, since SQS's own model declares no shape for that class.
const SQS_ACCESS_DENIED_SHAPE_ID: &str = "com.amazon.coral.service#AccessDeniedException";

/// The emulator with the four services this suite exercises, mounted on ONE engine exactly
/// as `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` — which is what
/// routes the request — and carries the access key id the called service resolves the caller
/// from. The signature is never checked: request authentication is off.
fn authorization(access_key_id: &str, service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One awsQuery call, presenting `access_key_id`.
async fn query(
    router: &MultiServiceRouter,
    access_key_id: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(access_key_id, signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One CloudFormation operation, with the owner's own credential.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, String)],
) -> (u16, String) {
    query(
        router,
        OWNER_KEY,
        "cloudformation",
        "2010-05-15",
        action,
        members,
    )
    .await
}

/// One Amazon SQS operation over its awsJson1_0 wire, presenting `access_key_id`.
async fn sqs(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization(access_key_id, "sqs"))
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The queue url of the queue called `name`, as this emulator mints it.
fn queue_url(name: &str) -> String {
    format!("https://sqs.{REGION}.amazonaws.com/{ACCOUNT_ID}/{name}")
}

/// The ARN of the queue called `name`.
fn queue_arn(name: &str) -> String {
    format!("arn:aws:sqs:{REGION}:{ACCOUNT_ID}:{name}")
}

/// The stored `Policy` attribute of the queue at `url`, as the document it is, read with the
/// owner's own credential. `None` when the queue carries no policy at all.
async fn stored_policy(router: &MultiServiceRouter, case: &str, url: &str) -> Option<Value> {
    let (status, reported) = sqs(
        router,
        OWNER_KEY,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["Policy"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetQueueAttributes, got {status} with {reported}"
    );
    let document = reported
        .get("Attributes")
        .and_then(|attributes| attributes.get("Policy"))
        .and_then(Value::as_str)?;
    Some(
        serde_json::from_str(document)
            .unwrap_or_else(|_| panic!("case {case:?}: the stored policy must be a document")),
    )
}

/// Create a stack and poll until it settles, asserting the create was accepted and completed.
async fn create_and_settle(router: &MultiServiceRouter, case: &str, stack: &str, template: &Value) {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack.to_string()),
            ("TemplateBody", template.to_string()),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    assert_eq!(
        settled_status(router, case, stack).await,
        "CREATE_COMPLETE",
        "case {case:?}: the stack must have created every resource it declares"
    );
}

/// Update a stack and poll until it settles, asserting the update was accepted and completed.
async fn update_and_settle(router: &MultiServiceRouter, case: &str, stack: &str, template: &Value) {
    let (status, body) = cloudformation(
        router,
        "UpdateStack",
        &[
            ("StackName", stack.to_string()),
            ("TemplateBody", template.to_string()),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    assert_eq!(
        settled_status(router, case, stack).await,
        "UPDATE_COMPLETE",
        "case {case:?}: the stack must have applied the change it declares"
    );
}

/// Poll `DescribeStacks` until the stack leaves its `*_IN_PROGRESS` status, answering the
/// status it settled in.
async fn settled_status(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = stack_status(router, case, stack).await;
        if !reported.ends_with("_IN_PROGRESS") {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never settled, last {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The stack's reported status.
async fn stack_status(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (status, body) =
        cloudformation(router, "DescribeStacks", &[("StackName", stack.to_string())]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
    );
    xml_text(&body, "StackStatus")
        .unwrap_or_else(|| panic!("case {case:?}: DescribeStacks answered no StackStatus: {body}"))
}

/// Assume the role the stack created and answer the access key id of the session — the
/// credential the principal the policy grants then signs its SQS calls with.
async fn assumed_role_key(router: &MultiServiceRouter, case: &str, role_name: &str) -> String {
    let (status, body) = query(
        router,
        OWNER_KEY,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            (
                "RoleArn",
                format!("arn:aws:iam::{ACCOUNT_ID}:role/{role_name}"),
            ),
            ("RoleSessionName", "probe".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from AssumeRole, got {status} with {body}"
    );
    xml_text(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no AccessKeyId"))
}

/// The trust policy that lets this account assume the role the stack declares.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// The policy document a `QueuePolicy`/`QueueInlinePolicy` resource declares: one statement
/// granting `sqs:SendMessage` on each of `queues` to the principal `principal`, which the
/// template writes as an intrinsic so the deployed document carries the stack's own role.
fn grant(principal: Value, queues: &[&str]) -> Value {
    let resources: Vec<Value> = queues
        .iter()
        .map(|queue| json!({"Fn::GetAtt": [queue, "Arn"]}))
        .collect();
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "GrantTheStacksRole",
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "sqs:SendMessage",
            "Resource": resources,
        }],
    })
}

/// A send to the queue at `url` by `access_key_id`: its HTTP status, so a row can assert
/// either outcome.
async fn send(router: &MultiServiceRouter, access_key_id: &str, url: &str) -> (u16, Value) {
    sqs(
        router,
        access_key_id,
        "SendMessage",
        &json!({"QueueUrl": url, "MessageBody": "through the stack's grant"}),
    )
    .await
}

/// A deployed `AWS::SQS::QueuePolicy` lands on every queue it names: the document is readable
/// as the `Policy` attribute, the role it grants can send to those queues, and a revision
/// that stops granting the role revokes that access.
#[tokio::test]
async fn a_deployed_queue_policy_grants_the_role_and_an_update_revokes_it() {
    let router = build_router();
    let stack = "queue-policy-stack";
    let role_name = "queue-policy-stack-role";
    let first = "queue-policy-stack-a";
    let second = "queue-policy-stack-b";
    let role_arn = json!({"Fn::GetAtt": ["Role", "Arn"]});
    let template = |document: Option<Value>| {
        let mut resources = json!({
            "QueueA": {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": first}},
            "QueueB": {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": second}},
            "Role": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role_name,
                    "AssumeRolePolicyDocument": trust_policy(),
                },
            },
        });
        if let Some(document) = document {
            resources["Policy"] = json!({
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{"Ref": "QueueA"}, {"Ref": "QueueB"}],
                    "PolicyDocument": document,
                },
            });
        }
        json!({"Resources": resources})
    };

    let case = "a policy granting the stack's own role";
    create_and_settle(
        &router,
        case,
        stack,
        &template(Some(grant(role_arn.clone(), &["QueueA", "QueueB"]))),
    )
    .await;

    // The rendered document is on BOTH queues, with the role's real ARN in it rather than
    // the intrinsic the template wrote.
    let expected_principal = format!("arn:aws:iam::{ACCOUNT_ID}:role/{role_name}");
    for queue in [first, second] {
        let document = stored_policy(&router, case, &queue_url(queue))
            .await
            .unwrap_or_else(|| panic!("case {case:?}: {queue} carries no Policy at all"));
        let statement = &document["Statement"][0];
        assert_eq!(
            statement["Principal"]["AWS"],
            json!(expected_principal),
            "case {case:?}: the deployed document must name the role, got {document}"
        );
        assert!(
            statement["Resource"]
                .as_array()
                .is_some_and(|resources| resources.contains(&json!(queue_arn(queue)))),
            "case {case:?}: the deployed document must name {queue}, got {document}"
        );
    }

    // And the grant is real: the role the stack created can send to the queues it named.
    let session = assumed_role_key(&router, case, role_name).await;
    for queue in [first, second] {
        let (status, body) = send(&router, &session, &queue_url(queue)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the granted role's send to {queue} must be allowed, got {status} \
             with {body}"
        );
    }

    // A revision that grants somebody else revokes the role's access, and the document on
    // the queues is the new one.
    let case = "a revision that grants another account instead";
    let elsewhere = json!("arn:aws:iam::210987654321:root");
    update_and_settle(
        &router,
        case,
        stack,
        &template(Some(grant(elsewhere, &["QueueA", "QueueB"]))),
    )
    .await;
    for queue in [first, second] {
        let (status, body) = send(&router, &session, &queue_url(queue)).await;
        assert_eq!(
            (status, body["__type"].as_str()),
            (403, Some(SQS_ACCESS_DENIED_SHAPE_ID)),
            "case {case:?}: the revoked role's send to {queue} must be refused, got {status} \
             with {body}"
        );
    }

    // A revision that drops the policy resource takes the document off the queues entirely.
    let case = "a revision that drops the policy resource";
    update_and_settle(&router, case, stack, &template(None)).await;
    for queue in [first, second] {
        assert!(
            stored_policy(&router, case, &queue_url(queue)).await.is_none(),
            "case {case:?}: {queue} must carry no Policy once the resource is gone"
        );
    }
}

/// An `AWS::SQS::QueueInlinePolicy` is the same rule for the type that belongs to ONE queue:
/// the template may declare it, and the document it carries lands on the queue its `Queue`
/// property names.
#[tokio::test]
async fn a_deployed_queue_inline_policy_lands_on_its_own_queue() {
    let router = build_router();
    let stack = "queue-inline-policy-stack";
    let role_name = "queue-inline-policy-stack-role";
    let name = "queue-inline-policy-stack-queue";
    let case = "an inline policy on a KMS-encrypted queue";
    let template = json!({
        "Resources": {
            "Queue": {
                "Type": "AWS::SQS::Queue",
                "Properties": {"QueueName": name, "KmsMasterKeyId": "alias/aws/sqs"},
            },
            "Role": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role_name,
                    "AssumeRolePolicyDocument": trust_policy(),
                },
            },
            "Policy": {
                "Type": "AWS::SQS::QueueInlinePolicy",
                "Properties": {
                    "Queue": {"Ref": "Queue"},
                    "PolicyDocument": grant(json!({"Fn::GetAtt": ["Role", "Arn"]}), &["Queue"]),
                },
            },
        },
    });
    create_and_settle(&router, case, stack, &template).await;

    let document = stored_policy(&router, case, &queue_url(name))
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the queue carries no Policy at all"));
    assert_eq!(
        document["Statement"][0]["Principal"]["AWS"],
        json!(format!("arn:aws:iam::{ACCOUNT_ID}:role/{role_name}")),
        "case {case:?}: the deployed document must name the role, got {document}"
    );
    let session = assumed_role_key(&router, case, role_name).await;
    let (status, body) = send(&router, &session, &queue_url(name)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the granted role's send must be allowed, got {status} with {body}"
    );
    // The queue the policy belongs to keeps the rest of its declaration.
    let (status, reported) = sqs(
        &router,
        OWNER_KEY,
        "GetQueueAttributes",
        &json!({"QueueUrl": queue_url(name), "AttributeNames": ["All"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetQueueAttributes, got {status} with {reported}"
    );
    let attributes: BTreeMap<String, String> = reported["Attributes"]
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(name, value)| {
                    value.as_str().map(|value| (name.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        attributes.get("KmsMasterKeyId").map(String::as_str),
        Some("alias/aws/sqs"),
        "case {case:?}: the queue must keep the key its declaration names, got {attributes:?}"
    );
    // A queue carrying a key of the account's is not using Amazon SQS's own encryption
    // keys, which is what `SqsManagedSseEnabled` reports.
    assert_eq!(
        attributes.get("SqsManagedSseEnabled").map(String::as_str),
        Some("false"),
        "case {case:?}: a queue encrypted with a named key is not using SSE-SQS, got \
         {attributes:?}"
    );
}

// ---------------------------------------------------------------------------
// A policy naming a queue that is not there
// ---------------------------------------------------------------------------

/// One row of the missing-queue table: the policy type under test, the stack it is deployed
/// in, and the `Properties` that name a queue Amazon SQS does not hold.
struct MissingQueueRow {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    /// The name the url in the declaration is built from — a queue nothing created.
    missing_queue: &'static str,
    /// Whether the declaration names the queue in the plural `Queues` property (the type that
    /// applies one document to a LIST of queues) or in the single `Queue` one.
    names_a_list: bool,
}

/// The rows differ along what the rule generalises over: which of the two policy types carries
/// the document, and therefore which property names the queue and whether it names one or
/// several (the plural row names a queue that is there BESIDE the one that is not, so the row
/// also pins that a document is not reported as deployed because SOME queue took it).
const MISSING_QUEUE_ROWS: &[MissingQueueRow] = &[
    MissingQueueRow {
        case: "a policy over a list of queues, one of which is not there",
        stack: "queue-policy-missing-stack",
        resource_type: "AWS::SQS::QueuePolicy",
        missing_queue: "queue-policy-missing-queue",
        names_a_list: true,
    },
    MissingQueueRow {
        case: "an inline policy whose own queue is not there",
        stack: "queue-inline-missing-stack",
        resource_type: "AWS::SQS::QueueInlinePolicy",
        missing_queue: "queue-inline-missing-queue",
        names_a_list: false,
    },
];

/// A policy resource whose declaration names a queue Amazon SQS does not hold FAILS: writing
/// the document is one `SetQueueAttributes` on that queue, so the refusal that call answers
/// ("The specified queue does not exist.") is the resource's own failure, the stack rolls back,
/// and nothing reports a grant that protects nothing.
#[tokio::test]
async fn a_policy_naming_a_queue_that_is_not_there_fails_and_rolls_the_stack_back() {
    let router = build_router();

    for row in MISSING_QUEUE_ROWS {
        let case = row.case;
        // A queue that IS there, so the only thing wrong with the declaration is the queue
        // that is not: the plural row names both.
        let present = format!("{}-present", row.missing_queue);
        let absent_url = queue_url(row.missing_queue);
        let mut properties = json!({
            "PolicyDocument": grant(json!(format!("arn:aws:iam::{ACCOUNT_ID}:root")), &["Live"]),
        });
        if row.names_a_list {
            properties["Queues"] = json!([{"Ref": "Live"}, absent_url.clone()]);
        } else {
            properties["Queue"] = json!(absent_url.clone());
        }
        let template = json!({
            "Resources": {
                "Live": {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": present}},
                "Policy": {"Type": row.resource_type, "Properties": properties},
            },
        });

        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", row.stack.to_string()),
                ("TemplateBody", template.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
        );
        assert_eq!(
            settled_status(&router, case, row.stack).await,
            "ROLLBACK_COMPLETE",
            "case {case:?}: a policy on a queue that is not there must fail and roll back"
        );

        // The failure is the owning service's own refusal, on the policy resource's event.
        let (status, events) = cloudformation(
            &router,
            "DescribeStackEvents",
            &[("StackName", row.stack.to_string())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with \
             {events}"
        );
        let failed: Vec<String> = xml_texts(&events, "ResourceStatusReason")
            .into_iter()
            .filter(|reason| reason.contains("The specified queue does not exist"))
            .collect();
        assert!(
            !failed.is_empty(),
            "case {case:?}: expected the failing resource's event to carry Amazon SQS's own \
             refusal, got {events}"
        );

        // ...and the rollback took the queue the create had made back down: nothing of the
        // stack is left behind, so no queue anywhere carries a document from this deployment.
        let (status, answer) = sqs(
            &router,
            OWNER_KEY,
            "GetQueueAttributes",
            &json!({"QueueUrl": queue_url(&present), "AttributeNames": ["Policy"]}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the rolled-back stack to leave no queue behind, got \
             {status} with {answer}"
        );
    }
}
