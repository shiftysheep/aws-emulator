// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that reports `CREATE_COMPLETE` has really created the
//! `AWS::SQS::Queue` resources its template declares — in SQS.
//!
//! The rule under test: **a stack reaches its completed status only once the service that
//! owns each declared resource has created it, and the handle the stack publishes for that
//! resource (`Ref`/`Fn::GetAtt`) resolves in that service.** For a queue the handle is its
//! url, so after the create waiter returns, `SendMessage`/`ReceiveMessage`/`DeleteMessage`
//! and `GetQueueAttributes` on the stack's own output succeed — rather than SQS answering
//! `AWS.SimpleQueueService.NonExistentQueue` for a url its own stack just published. Two
//! services have to agree for that to hold (CloudFormation makes the call, Amazon SQS serves
//! it), so the suite mounts Amazon SQS beside CloudFormation on the one engine, the way the
//! other suites of this target that deploy a queue already do: it belongs to the crate whose
//! provisioning it is about, and the emulator's own test binary links every service crate
//! once, so a two-service suite costs nothing extra here.
//!
//! The rows differ along what the rule generalises over: whether the template NAMES the
//! queue or leaves the name to CloudFormation, how many queues one stack declares, which
//! attributes the properties set (and whether they are written as numbers, booleans,
//! strings or an object), whether the queue is standard or FIFO, and whether one queue's
//! property refers to another queue of the same stack. Every expected value is computed
//! from what the row declares, never read back out of the answer being checked.
//!
//! The deletion half and the refusal half are rows of the same rule: deleting the stack
//! deletes the queues it created, and a queue SQS REFUSES to create leaves the stack
//! `ROLLBACK_COMPLETE` naming the resource rather than publishing a dangling url.
//!
//! The UPDATE half is the same rule for a stack that already has the queue: **a deployment
//! that re-declares a resource it created with a different configuration applies that
//! change through the owning service's own update API, and the stack reaches its completed
//! status with the resource's identity untouched.** For a queue the configuration is its
//! attributes and its tags, so the change is a `SetQueueAttributes` plus a
//! `TagQueue`/`UntagQueue` — never a replacement, and never a completed stack whose
//! change went nowhere.
//!
//! And the DROPPED-PROPERTY half is where that rule meets the reset a property an update no
//! longer declares asks for: the property goes back to the value a queue created without it
//! carries — the attribute's own documented default, or the empty value that removes an
//! attribute whose form admits text of any length — and is refused only where Amazon SQS
//! publishes no value to put it back to at all.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    failed_action, resource_failure_summary,
};
use smithy_server_runtime::MultiServiceRouter;

// The readings of an awsQuery answer and the form encoder this target already has, rather
// than a second copy carried in this suite: `harness` holds the element readers, and the
// stack suites beside this one hold the form encoder and the `Outputs` pairing.
use crate::harness::{xml_text, xml_texts};
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_lifecycle::form_encode;

/// The region every request here is signed for, and so the region the stack's queues and
/// their ARNs belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN and queue url this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// How long a settling stack, or a queue a stack's teardown deletes, is given before this
/// suite gives up: far longer than a stack's clock-owed transition, so a loaded host cannot
/// decide the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between looks.
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// How many characters CloudFormation's generated-name suffix carries.
const GENERATED_SUFFIX_LEN: usize = 12;

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly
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
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Amazon SQS operation over its awsJson1_0 wire.
async fn sqs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One SQS call that must succeed.
async fn sqs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: Value) -> Value {
    let (status, parsed) = sqs(router, operation, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SQS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// The wire error code of an SQS refusal: awsJson1_0 carries it as the body's `__type`.
fn sqs_error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// Poll `DescribeStacks` until the stack leaves its `*_IN_PROGRESS` status, answering the
/// body it settled with. The wait is for the CONDITION rather than for a time, so the outcome
/// never depends on how fast the host runs.
async fn poll_until_settled(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never settled, last {reported:?} in {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Run one stack operation and poll until the stack settles, answering the `DescribeStacks`
/// body. `action` is `CreateStack` or `UpdateStack`.
async fn deploy_and_poll(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        action,
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    poll_until_settled(router, case, stack_name).await
}

/// Create a stack, poll until it settles, and answer the `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    deploy_and_poll(router, case, "CreateStack", stack_name, template).await
}

/// Update a stack with a new template, poll until it settles, and answer the
/// `DescribeStacks` body.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    deploy_and_poll(router, case, "UpdateStack", stack_name, template).await
}

/// Poll Amazon SQS until the queue at `url` is GONE — a `ReceiveMessage` refused with
/// `QueueDoesNotExist` — which is the condition a stack's teardown is waited on.
async fn poll_until_queue_is_gone(router: &MultiServiceRouter, case: &str, url: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answer) = sqs(router, "ReceiveMessage", &json!({"QueueUrl": url})).await;
        if status == 400 && sqs_error_code(&answer) == "QueueDoesNotExist" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the queue at {url} was never deleted, last {status} with {answer}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Every attribute SQS reports for the queue at `url`.
async fn reported_attributes(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeMap<String, String> {
    let reported = sqs_ok(
        router,
        case,
        "GetQueueAttributes",
        json!({"QueueUrl": url, "AttributeNames": ["All"]}),
    )
    .await;
    reported
        .get("Attributes")
        .and_then(Value::as_object)
        .map(|attributes| {
            attributes
                .iter()
                .filter_map(|(name, value)| {
                    value.as_str().map(|value| (name.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tags SQS reports for the queue at `url`. A queue with no tag reports no `Tags`
/// member at all, which is the empty map here.
async fn reported_tags(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeMap<String, String> {
    let reported = sqs_ok(router, case, "ListQueueTags", json!({"QueueUrl": url})).await;
    reported
        .get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The logical id [`one_queue_template`] declares its queue under, and so the resource
/// the stack's `Ref` and every assertion below address. Named once here, so the template
/// and the assertion cannot name two different resources.
///
/// It is NOT a tag on the queue: `CreateQueue` refuses a caller a tag key in the reserved
/// `aws:` namespace, so CloudFormation leaves its three `aws:cloudformation:*` records off
/// a queue — see the tag assertion in the update test.
const QUEUE_LOGICAL_ID: &str = "Queue";

/// The template one of the update rows deploys: one `AWS::SQS::Queue` carrying
/// `properties`, publishing its url, under [`QUEUE_LOGICAL_ID`].
fn one_queue_template(properties: &str) -> String {
    format!(
        r#"{{"Resources":{{"{QUEUE_LOGICAL_ID}":{{"Type":"AWS::SQS::Queue","Properties":{properties}}}}},
             "Outputs":{{"QueueUrl":{{"Value":{{"Ref":"{QUEUE_LOGICAL_ID}"}}}}}}}}"#
    )
}

/// One row of the in-place update table: the properties the queue is created with, the
/// properties the update declares for it, and what SQS must report once the update
/// completes.
struct UpdateRow {
    case: &'static str,
    stack_name: &'static str,
    /// The name the template declares for the queue, or `None` where CloudFormation
    /// generates it — a resource kept by its identity either way, so the update applies to
    /// the queue the create made.
    declared_name: Option<&'static str>,
    /// The `Properties` object the create declares, as template text.
    created: &'static str,
    /// The `Properties` object the update declares, as template text.
    updated: &'static str,
    /// Attributes `GetQueueAttributes` must report after the update.
    expected_attributes: &'static [(&'static str, &'static str)],
    /// The tag map `ListQueueTags` must report after the update.
    expected_tags: &'static [(&'static str, &'static str)],
}

/// The rows differ along what the rule generalises over: which attribute changes, whether
/// the update CHANGES a declared property, ADDS one the create did not declare or re-values
/// several at once, the form of the value (integer, boolean, opaque text, a JSON object),
/// whether the change is to the queue's attributes or to its tags (added, re-valued and
/// dropped), and whether the template named the queue or CloudFormation generated the name.
/// No row changes the queue's NAME, which is what makes each change an in-place one rather
/// than a replacement.
const UPDATE_ROWS: &[UpdateRow] = &[
    UpdateRow {
        case: "an integer attribute given a new value",
        stack_name: "update-integer-stack",
        declared_name: Some("update-integer-queue"),
        created: r#"{"QueueName":"update-integer-queue","VisibilityTimeout":60}"#,
        updated: r#"{"QueueName":"update-integer-queue","VisibilityTimeout":120}"#,
        expected_attributes: &[("VisibilityTimeout", "120")],
        expected_tags: &[],
    },
    UpdateRow {
        case: "an attribute of a queue whose name CloudFormation generated",
        stack_name: "update-generated-stack",
        declared_name: None,
        created: r#"{"MessageRetentionPeriod":600}"#,
        updated: r#"{"MessageRetentionPeriod":1200,"DelaySeconds":3}"#,
        expected_attributes: &[("MessageRetentionPeriod", "1200"), ("DelaySeconds", "3")],
        expected_tags: &[],
    },
    UpdateRow {
        case: "attributes the create never declared are added",
        stack_name: "update-added-stack",
        declared_name: Some("update-added-queue"),
        created: r#"{"QueueName":"update-added-queue","VisibilityTimeout":60}"#,
        updated: r#"{"QueueName":"update-added-queue","VisibilityTimeout":60,
             "DelaySeconds":10,"ReceiveMessageWaitTimeSeconds":20}"#,
        expected_attributes: &[
            ("VisibilityTimeout", "60"),
            ("DelaySeconds", "10"),
            ("ReceiveMessageWaitTimeSeconds", "20"),
        ],
        expected_tags: &[],
    },
    UpdateRow {
        case: "several attributes at once, one of them a document written as an object",
        stack_name: "update-several-stack",
        declared_name: Some("update-several-queue"),
        created: r#"{"QueueName":"update-several-queue","VisibilityTimeout":30,
             "MessageRetentionPeriod":600,
             "RedriveAllowPolicy":{"redrivePermission":"allowAll"}}"#,
        updated: r#"{"QueueName":"update-several-queue","VisibilityTimeout":43200,
             "MessageRetentionPeriod":1209600,
             "RedriveAllowPolicy":{"redrivePermission":"denyAll"}}"#,
        expected_attributes: &[
            ("VisibilityTimeout", "43200"),
            ("MessageRetentionPeriod", "1209600"),
            // The object the update declared, as the compact JSON string the attribute is
            // documented to carry, with its members in the order the template wrote them.
            ("RedriveAllowPolicy", r#"{"redrivePermission":"denyAll"}"#),
        ],
        expected_tags: &[],
    },
    UpdateRow {
        case: "an opaque text attribute re-pointed at another key",
        stack_name: "update-rekey-stack",
        declared_name: Some("update-rekey-queue"),
        created: r#"{"QueueName":"update-rekey-queue","SqsManagedSseEnabled":false,
             "KmsMasterKeyId":"alias/aws/sqs"}"#,
        updated: r#"{"QueueName":"update-rekey-queue","SqsManagedSseEnabled":false,
             "KmsMasterKeyId":"alias/aws/s3"}"#,
        expected_attributes: &[
            ("SqsManagedSseEnabled", "false"),
            ("KmsMasterKeyId", "alias/aws/s3"),
        ],
        expected_tags: &[],
    },
    UpdateRow {
        case: "a boolean attribute flipped, which takes the queue off its KMS key",
        stack_name: "update-boolean-stack",
        declared_name: Some("update-boolean-queue"),
        created: r#"{"QueueName":"update-boolean-queue","SqsManagedSseEnabled":false,
             "KmsMasterKeyId":"alias/aws/sqs"}"#,
        // Only one server-side encryption option is supported per queue, so enabling the
        // Amazon SQS owned key goes with clearing the KMS key the queue was on — and the
        // queue then reports the one option it is on, the cleared key id gone with it.
        updated: r#"{"QueueName":"update-boolean-queue","SqsManagedSseEnabled":true,
             "KmsMasterKeyId":""}"#,
        expected_attributes: &[("SqsManagedSseEnabled", "true")],
        expected_tags: &[],
    },
    UpdateRow {
        case: "tags only: one added, one re-valued, one dropped",
        stack_name: "update-tags-stack",
        declared_name: Some("update-tags-queue"),
        created: r#"{"QueueName":"update-tags-queue",
             "Tags":[{"Key":"team","Value":"platform"},{"Key":"env","Value":"staging"},
               {"Key":"retire","Value":"soon"}]}"#,
        updated: r#"{"QueueName":"update-tags-queue",
             "Tags":[{"Key":"team","Value":"payments"},{"Key":"env","Value":"staging"},
               {"Key":"owner","Value":"core"}]}"#,
        // No attribute was declared on either side, so the queue keeps the documented
        // CreateQueue default.
        expected_attributes: &[("VisibilityTimeout", "30")],
        expected_tags: &[("env", "staging"), ("owner", "core"), ("team", "payments")],
    },
    UpdateRow {
        case: "an attribute and the tags changed in the same update",
        stack_name: "update-both-stack",
        declared_name: Some("update-both-queue"),
        created: r#"{"QueueName":"update-both-queue","MessageRetentionPeriod":60,
             "Tags":[{"Key":"team","Value":"platform"}]}"#,
        updated: r#"{"QueueName":"update-both-queue","MessageRetentionPeriod":86400,
             "Tags":[{"Key":"team","Value":"platform"},{"Key":"tier","Value":"gold"}]}"#,
        expected_attributes: &[("MessageRetentionPeriod", "86400")],
        expected_tags: &[("team", "platform"), ("tier", "gold")],
    },
];

/// An update that changes a mutable property of an `AWS::SQS::Queue` the stack already
/// created is APPLIED to that queue and the stack reaches `UPDATE_COMPLETE`: the queue
/// keeps its identity and everything it holds (nothing is replaced), and SQS reports the
/// configuration the new template declares.
#[tokio::test]
async fn an_update_applies_changed_queue_properties_in_place() {
    let router = build_router();

    for row in UPDATE_ROWS {
        let case = row.case;
        let body = create_and_settle(
            &router,
            case,
            row.stack_name,
            &one_queue_template(row.created),
        )
        .await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete before the update, got {body}"
        );
        let url = outputs_of(case, &body)
            .get("QueueUrl")
            .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl output in {body}"))
            .clone();
        // The name the stack gave the queue: the declared one, or CloudFormation's
        // generated `<stack>-<logical id>-<suffix>`, which the update must keep.
        let queue_name = match row.declared_name {
            Some(declared) => {
                assert_eq!(
                    url,
                    queue_url(declared),
                    "case {case:?}: expected the declared queue's url"
                );
                declared.to_string()
            }
            None => {
                let name = url.rsplit('/').next().unwrap_or_default().to_string();
                assert!(
                    is_generated_name(&name, row.stack_name, "Queue"),
                    "case {case:?}: expected a generated <stack>-<logical id>-<suffix> name, \
                     got {name:?}"
                );
                name
            }
        };

        // What the queue is before the update: the instant it was created, and one message
        // it holds. A REPLACED queue would carry neither afterwards.
        let created_timestamp = reported_attributes(&router, case, &url)
            .await
            .get("CreatedTimestamp")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no CreatedTimestamp for {url}"));
        let payload = format!("before the update of {queue_name}");
        sqs_ok(
            &router,
            case,
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": payload}),
        )
        .await;

        let body = update_and_settle(
            &router,
            case,
            row.stack_name,
            &one_queue_template(row.updated),
        )
        .await;
        let reason = xml_text(&body, "StackStatusReason").unwrap_or_default();
        assert_eq!(
            (
                xml_text(&body, "StackStatus").as_deref(),
                reason.as_str()
            ),
            (Some("UPDATE_COMPLETE"), ""),
            "case {case:?}: expected the update to be applied in place, got {body}"
        );

        // The configuration the update declared is the configuration the queue has, and
        // every attribute it did not name is left alone.
        let attributes = reported_attributes(&router, case, &url).await;
        for (attribute, value) in row.expected_attributes {
            assert_eq!(
                attributes.get(*attribute).map(String::as_str),
                Some(*value),
                "case {case:?}: expected {attribute}={value} after the update, got {attributes:?}"
            );
        }
        let tags = reported_tags(&router, case, &url).await;
        // Exactly the tags the update declares. Amazon SQS's `CreateQueue` refuses a
        // CALLER a tag key in the reserved `aws:` namespace, so CloudFormation leaves its
        // three `aws:cloudformation:*` records off a queue rather than having the stack
        // fail over tags it adds of its own accord — the documented exception in the
        // provisioner's `applicable_tags`, which `AWS::IAM::Role` and the other
        // reserved-namespace types already take.
        let expected_tags: BTreeMap<String, String> = row
            .expected_tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            tags, expected_tags,
            "case {case:?}: expected exactly the declared tag map after the update, got {tags:?}"
        );

        // The same queue, not a new one: the name still resolves to the same url, the
        // queue was created at the same instant, and the message sent before the update is
        // still there.
        let resolved = sqs_ok(
            &router,
            case,
            "GetQueueUrl",
            json!({"QueueName": queue_name}),
        )
        .await;
        assert_eq!(
            resolved.get("QueueUrl").and_then(Value::as_str),
            Some(url.as_str()),
            "case {case:?}: expected the update to keep the queue's url, got {resolved}"
        );
        assert_eq!(
            attributes.get("CreatedTimestamp").map(String::as_str),
            Some(created_timestamp.as_str()),
            "case {case:?}: expected the queue the stack created, not a replacement"
        );
        let received = sqs_ok(
            &router,
            case,
            "ReceiveMessage",
            json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
        )
        .await;
        let bodies: Vec<&str> = received
            .get("Messages")
            .and_then(Value::as_array)
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| message.get("Body").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            bodies,
            vec![payload.as_str()],
            "case {case:?}: expected the in-place update to keep the queue's messages, got \
             {received}"
        );
    }
}

/// The url a queue named `name` is addressed at in this emulator.
fn queue_url(name: &str) -> String {
    format!("https://sqs.{REGION}.amazonaws.com/{ACCOUNT_ID}/{name}")
}

// ---------------------------------------------------------------------------
// What a declared property changed OUTSIDE the stack is reported as
// ---------------------------------------------------------------------------

/// The change one drift row makes to the queue BEHIND the stack's back, with none of
/// CloudFormation's own calls involved.
#[derive(Debug, Clone, Copy)]
enum OutOfBand {
    /// A declared tag given another value, through Amazon SQS's own `TagQueue`.
    TagRevalued,
    /// A declared tag taken off the queue, through `UntagQueue`.
    TagRemoved,
    /// The declared dead-letter configuration given another `maxReceiveCount`.
    RedrivePolicyRevalued,
    /// The declared dead-letter configuration taken off the queue altogether: an attribute
    /// whose form admits text of any length is removed by setting it to an empty string.
    RedrivePolicyRemoved,
    /// Nothing at all — the control row, whose resource is in sync.
    Nothing,
}

/// One row of the drift table: what is changed behind the stack's back, the drift status the
/// queue must then be reported with, and the path prefix one of its property differences must
/// name.
struct DriftRow {
    case: &'static str,
    stack_name: &'static str,
    queue_name: &'static str,
    dead_letter_name: &'static str,
    change: OutOfBand,
    expected_status: &'static str,
    /// The prefix of a `PropertyPath` the report must carry, or `None` where the resource is
    /// in sync and the report must carry no difference at all.
    expected_path_prefix: Option<&'static str>,
}

/// The rows differ along what the rule generalises over: WHICH declared property reality left
/// (the tag set a service holds through its own tagging calls, and the dead-letter
/// configuration it holds as an attribute), HOW it left it (a value changed, the property
/// removed outright) and the row where nothing changed at all.
const DRIFT_ROWS: &[DriftRow] = &[
    DriftRow {
        case: "a declared tag given another value out of band",
        stack_name: "drift-tag-stack",
        queue_name: "drift-tag-queue",
        dead_letter_name: "drift-tag-dlq",
        change: OutOfBand::TagRevalued,
        expected_status: "MODIFIED",
        expected_path_prefix: Some("/Tags"),
    },
    DriftRow {
        case: "a declared tag taken off the queue out of band",
        stack_name: "drift-untag-stack",
        queue_name: "drift-untag-queue",
        dead_letter_name: "drift-untag-dlq",
        change: OutOfBand::TagRemoved,
        expected_status: "MODIFIED",
        expected_path_prefix: Some("/Tags"),
    },
    DriftRow {
        case: "the declared dead-letter configuration re-valued out of band",
        stack_name: "drift-redrive-stack",
        queue_name: "drift-redrive-queue",
        dead_letter_name: "drift-redrive-dlq",
        change: OutOfBand::RedrivePolicyRevalued,
        expected_status: "MODIFIED",
        expected_path_prefix: Some("/RedrivePolicy"),
    },
    DriftRow {
        case: "the declared dead-letter configuration removed out of band",
        stack_name: "drift-undrive-stack",
        queue_name: "drift-undrive-queue",
        dead_letter_name: "drift-undrive-dlq",
        change: OutOfBand::RedrivePolicyRemoved,
        expected_status: "MODIFIED",
        expected_path_prefix: Some("/RedrivePolicy"),
    },
    DriftRow {
        case: "nothing changed outside the stack",
        stack_name: "drift-insync-stack",
        queue_name: "drift-insync-queue",
        dead_letter_name: "drift-insync-dlq",
        change: OutOfBand::Nothing,
        expected_status: "IN_SYNC",
        expected_path_prefix: None,
    },
];

/// A template declaring a queue whose `Tags` and `RedrivePolicy` the drift rows change behind
/// the stack's back, beside the dead-letter queue that configuration names.
fn drift_template(queue_name: &str, dead_letter_name: &str) -> String {
    format!(
        r#"{{"Resources":{{
             "DeadLetters":{{"Type":"AWS::SQS::Queue",
               "Properties":{{"QueueName":"{dead_letter_name}"}}}},
             "{QUEUE_LOGICAL_ID}":{{"Type":"AWS::SQS::Queue","Properties":{{
               "QueueName":"{queue_name}",
               "Tags":[{{"Key":"team","Value":"blue"}},{{"Key":"env","Value":"staging"}}],
               "RedrivePolicy":{{"deadLetterTargetArn":{{"Fn::GetAtt":["DeadLetters","Arn"]}},
                 "maxReceiveCount":5}}}}}}}},
           "Outputs":{{"QueueUrl":{{"Value":{{"Ref":"{QUEUE_LOGICAL_ID}"}}}}}}}}"#
    )
}

/// Run a drift detection over the stack and poll until it CONCLUDES, answering the
/// `DescribeStackResourceDrifts` body. The wait is for the condition, never for a time.
async fn detected_drifts(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let (status, started) =
        cloudformation(router, "DetectStackDrift", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DetectStackDrift, got {status} with {started}"
    );
    let detection_id = xml_text(&started, "StackDriftDetectionId")
        .unwrap_or_else(|| panic!("case {case:?}: no StackDriftDetectionId in {started}"));
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(
            router,
            "DescribeStackDriftDetectionStatus",
            &[("StackDriftDetectionId", &detection_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the detection status, got {status} with \
             {body}"
        );
        let reported = xml_text(&body, "DetectionStatus").unwrap_or_default();
        if reported != "DETECTION_IN_PROGRESS" {
            assert_eq!(
                reported, "DETECTION_COMPLETE",
                "case {case:?}: expected the detection to complete, got {body}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the detection never concluded, last {reported:?} in {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
    let (status, report) = cloudformation(
        router,
        "DescribeStackResourceDrifts",
        &[("StackName", stack_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResourceDrifts, got {status} with \
         {report}"
    );
    report
}

/// A declared property a client changed OUTSIDE the stack is reported as drift: the queue is
/// `MODIFIED` and the report names the path of every value the template and the live queue
/// disagree about — whichever call of the owning service holds that property, its attributes
/// or its tags. A queue nothing touched is `IN_SYNC` with no difference at all.
#[tokio::test]
async fn drift_detection_sees_an_out_of_band_change_to_a_declared_property() {
    let router = build_router();

    for row in DRIFT_ROWS {
        let case = row.case;
        let body = create_and_settle(
            &router,
            case,
            row.stack_name,
            &drift_template(row.queue_name, row.dead_letter_name),
        )
        .await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete before the change, got {body}"
        );
        let url = queue_url(row.queue_name);

        // The change itself: Amazon SQS's own calls, with nothing of CloudFormation's
        // involved — which is what makes the live queue differ from what the stack declared.
        match row.change {
            OutOfBand::TagRevalued => {
                sqs_ok(
                    &router,
                    case,
                    "TagQueue",
                    json!({"QueueUrl": url, "Tags": {"team": "red"}}),
                )
                .await;
            }
            OutOfBand::TagRemoved => {
                sqs_ok(
                    &router,
                    case,
                    "UntagQueue",
                    json!({"QueueUrl": url, "TagKeys": ["team"]}),
                )
                .await;
            }
            OutOfBand::RedrivePolicyRevalued => {
                let policy = json!({
                    "deadLetterTargetArn": queue_arn(row.dead_letter_name),
                    "maxReceiveCount": 9,
                })
                .to_string();
                sqs_ok(
                    &router,
                    case,
                    "SetQueueAttributes",
                    json!({"QueueUrl": url, "Attributes": {"RedrivePolicy": policy}}),
                )
                .await;
            }
            OutOfBand::RedrivePolicyRemoved => {
                sqs_ok(
                    &router,
                    case,
                    "SetQueueAttributes",
                    json!({"QueueUrl": url, "Attributes": {"RedrivePolicy": ""}}),
                )
                .await;
            }
            OutOfBand::Nothing => {}
        }

        let report = detected_drifts(&router, case, row.stack_name).await;
        let reported = reported_drift_of(&report, QUEUE_LOGICAL_ID)
            .unwrap_or_else(|| panic!("case {case:?}: no drift reported for the queue: {report}"));
        assert_eq!(
            xml_text(&reported, "StackResourceDriftStatus").as_deref(),
            Some(row.expected_status),
            "case {case:?}: expected the queue to be reported {:?}, got {reported}",
            row.expected_status
        );
        let paths = xml_texts(&reported, "PropertyPath");
        match row.expected_path_prefix {
            Some(prefix) => assert!(
                paths.iter().any(|path| path.starts_with(prefix)),
                "case {case:?}: expected a difference under {prefix}, got {paths:?} in \
                 {reported}"
            ),
            None => assert!(
                paths.is_empty(),
                "case {case:?}: expected no difference at all, got {paths:?}"
            ),
        }
    }
}

/// The whole reported record for one logical id, out of a `DescribeStackResourceDrifts` body.
///
/// One record is the slice from that logical id to the NEXT record's, the reports being
/// serialised one after another: every member of the record the read is about — its drift
/// status and the differences under it — is inside that slice.
fn reported_drift_of(report: &str, logical_id: &str) -> Option<String> {
    let marker = format!("<LogicalResourceId>{logical_id}</LogicalResourceId>");
    let start = report.find(&marker)?;
    let rest = &report[start + marker.len()..];
    let end = rest.find("<LogicalResourceId>").unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// The ARN a queue named `name` carries.
fn queue_arn(name: &str) -> String {
    format!("arn:aws:sqs:{REGION}:{ACCOUNT_ID}:{name}")
}

/// What the row says about one queue the template declares.
struct DeclaredQueue {
    /// The output key whose value is the queue's url (`{"Ref": <logical id>}`).
    url_output: &'static str,
    /// The resource's logical id, which the generated name is built from.
    logical_id: &'static str,
    /// The name the template declares, or `None` where CloudFormation generates it.
    declared_name: Option<&'static str>,
    /// Attributes `GetQueueAttributes` must report for the created queue, computed from
    /// what the row's template declares.
    expected_attributes: &'static [(&'static str, &'static str)],
    /// Whether this row exercises the message plane on the queue's url.
    ///
    /// Every created queue is read back through `GetQueueUrl`/`GetQueueAttributes`; a
    /// send/receive/delete round trip is asserted wherever SQS serves one. It is not for
    /// a FIFO queue, because SQS's own `SendMessage` to a FIFO queue is still one of this
    /// emulator's 501 stubs — which is that operation's own issue, not this stack's.
    message_plane: bool,
}

/// One row: a template and the queues it declares.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: &'static str,
    queues: &'static [DeclaredQueue],
}

const ROWS: &[Row] = &[
    Row {
        case: "an unnamed queue with no properties, whose name CloudFormation generates",
        stack_name: "unnamed-queue-stack",
        template: r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue"}},
             "Outputs":{"QueueUrl":{"Value":{"Ref":"Queue"}}}}"#,
        queues: &[DeclaredQueue {
            url_output: "QueueUrl",
            logical_id: "Queue",
            declared_name: None,
            // The documented CreateQueue defaults, which a template that sets nothing
            // leaves the queue with.
            expected_attributes: &[
                ("VisibilityTimeout", "30"),
                ("MessageRetentionPeriod", "345600"),
                ("DelaySeconds", "0"),
                ("MaximumMessageSize", "1048576"),
                ("ReceiveMessageWaitTimeSeconds", "0"),
            ],
            message_plane: true,
        }],
    },
    Row {
        case: "a named queue whose properties are attributes written as numbers and tags",
        stack_name: "named-queue-stack",
        template: r#"{"Resources":{"Events":{"Type":"AWS::SQS::Queue",
               "Properties":{"QueueName":"stack-events-queue","VisibilityTimeout":120,
                 "MessageRetentionPeriod":600,"DelaySeconds":5,
                 "ReceiveMessageWaitTimeSeconds":10,
                 "Tags":[{"Key":"team","Value":"platform"}]}}},
             "Outputs":{"EventsUrl":{"Value":{"Ref":"Events"}},
               "EventsArn":{"Value":{"Fn::GetAtt":["Events","Arn"]}},
               "EventsName":{"Value":{"Fn::GetAtt":["Events","QueueName"]}}}}"#,
        queues: &[DeclaredQueue {
            url_output: "EventsUrl",
            logical_id: "Events",
            declared_name: Some("stack-events-queue"),
            expected_attributes: &[
                ("VisibilityTimeout", "120"),
                ("MessageRetentionPeriod", "600"),
                ("DelaySeconds", "5"),
                ("ReceiveMessageWaitTimeSeconds", "10"),
            ],
            message_plane: true,
        }],
    },
    Row {
        case: "a FIFO queue, whose properties are booleans and a value set",
        stack_name: "fifo-queue-stack",
        template: r#"{"Resources":{"Ordered":{"Type":"AWS::SQS::Queue",
               "Properties":{"QueueName":"stack-ordered-queue.fifo","FifoQueue":true,
                 "ContentBasedDeduplication":true,"DeduplicationScope":"queue",
                 "FifoThroughputLimit":"perQueue"}}},
             "Outputs":{"OrderedUrl":{"Value":{"Ref":"Ordered"}}}}"#,
        queues: &[DeclaredQueue {
            url_output: "OrderedUrl",
            logical_id: "Ordered",
            declared_name: Some("stack-ordered-queue.fifo"),
            expected_attributes: &[
                ("FifoQueue", "true"),
                ("ContentBasedDeduplication", "true"),
                ("DeduplicationScope", "queue"),
                ("FifoThroughputLimit", "perQueue"),
            ],
            message_plane: false,
        }],
    },
    Row {
        case: "two queues, one a dead-letter target the other's RedrivePolicy object names",
        stack_name: "redrive-queue-stack",
        template: r#"{"Resources":{
               "DeadLetters":{"Type":"AWS::SQS::Queue",
                 "Properties":{"QueueName":"stack-dead-letters"}},
               "Work":{"Type":"AWS::SQS::Queue",
                 "Properties":{"QueueName":"stack-work","VisibilityTimeout":60,
                   "RedrivePolicy":{"maxReceiveCount":3,
                     "deadLetterTargetArn":{"Fn::GetAtt":["DeadLetters","Arn"]}}}}},
             "Outputs":{"WorkUrl":{"Value":{"Ref":"Work"}},
               "DeadLettersUrl":{"Value":{"Ref":"DeadLetters"}}}}"#,
        queues: &[
            DeclaredQueue {
                url_output: "WorkUrl",
                logical_id: "Work",
                declared_name: Some("stack-work"),
                expected_attributes: &[
                    ("VisibilityTimeout", "60"),
                    // The object the template declared, as the compact JSON string the
                    // attribute is documented to carry, with the intrinsic resolved to the
                    // other queue's ARN — in the rendering SQS reports a redrive policy in,
                    // which is the owning service's and not the template's member order.
                    (
                        "RedrivePolicy",
                        r#"{"deadLetterTargetArn":"arn:aws:sqs:us-east-1:000000000000:stack-dead-letters","maxReceiveCount":3}"#,
                    ),
                ],
                message_plane: true,
            },
            DeclaredQueue {
                url_output: "DeadLettersUrl",
                logical_id: "DeadLetters",
                declared_name: Some("stack-dead-letters"),
                expected_attributes: &[("VisibilityTimeout", "30")],
                message_plane: true,
            },
        ],
    },
];

/// Whether `name` is the `<stack>-<logical id>-<suffix>` name CloudFormation generates for
/// a resource the template does not name.
fn is_generated_name(name: &str, stack_name: &str, logical_id: &str) -> bool {
    let prefix = format!("{stack_name}-{logical_id}-");
    name.strip_prefix(&prefix).is_some_and(|suffix| {
        suffix.len() == GENERATED_SUFFIX_LEN
            && suffix
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
    })
}

#[tokio::test]
async fn a_completed_stack_has_created_every_queue_it_declares_in_sqs() {
    let router = build_router();

    for row in ROWS {
        let body = create_and_settle(&router, row.case, row.stack_name, row.template).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {:?}: expected the stack to complete, got {body}",
            row.case
        );
        let outputs = outputs_of(row.case, &body);

        for queue in row.queues {
            let case = format!("{} [{}]", row.case, queue.logical_id);
            let url = outputs
                .get(queue.url_output)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no {} output in {body}", queue.url_output)
                })
                .clone();

            // The name the stack gave the queue: the declared one, or CloudFormation's
            // generated `<stack>-<logical id>-<suffix>`.
            let name = match queue.declared_name {
                Some(declared) => {
                    assert_eq!(
                        url,
                        queue_url(declared),
                        "case {case:?}: expected the Ref to be the declared queue's url"
                    );
                    declared.to_string()
                }
                None => {
                    let name = url.rsplit('/').next().unwrap_or_default().to_string();
                    assert_eq!(
                        url,
                        queue_url(&name),
                        "case {case:?}: expected a queue url of this account, got {url}"
                    );
                    assert!(
                        is_generated_name(&name, row.stack_name, queue.logical_id),
                        "case {case:?}: expected a generated <stack>-<logical id>-<suffix> \
                         name, got {name:?}"
                    );
                    name
                }
            };

            // SQS itself resolves the name the stack gave the queue, and answers the same
            // url: the two halves agree about which queue exists.
            let resolved = sqs_ok(
                &router,
                &case,
                "GetQueueUrl",
                json!({"QueueName": name}),
            )
            .await;
            assert_eq!(
                resolved.get("QueueUrl").and_then(Value::as_str),
                Some(url.as_str()),
                "case {case:?}: expected SQS to resolve the stack's queue name to its url, \
                 got {resolved}"
            );

            // The configuration the template declared is the configuration the queue has.
            let reported = sqs_ok(
                &router,
                &case,
                "GetQueueAttributes",
                json!({"QueueUrl": url, "AttributeNames": ["All"]}),
            )
            .await;
            let attributes = reported
                .get("Attributes")
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                attributes.get("QueueArn").and_then(Value::as_str),
                Some(queue_arn(&name).as_str()),
                "case {case:?}: expected the created queue's own ARN, got {attributes}"
            );
            for (attribute, value) in queue.expected_attributes {
                assert_eq!(
                    attributes.get(*attribute).and_then(Value::as_str),
                    Some(*value),
                    "case {case:?}: expected {attribute}={value}, got {attributes}"
                );
            }

            // And the message plane works on the url the stack published: a send, a
            // receive of the same body, and a delete of what was received.
            if !queue.message_plane {
                continue;
            }
            let payload = format!("hello {}", queue.logical_id);
            let sent = sqs_ok(
                &router,
                &case,
                "SendMessage",
                json!({"QueueUrl": url, "MessageBody": payload}),
            )
            .await;
            assert!(
                sent.get("MessageId").and_then(Value::as_str).is_some(),
                "case {case:?}: expected a MessageId from SendMessage, got {sent}"
            );
            let received = sqs_ok(
                &router,
                &case,
                "ReceiveMessage",
                json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
            )
            .await;
            let messages = received
                .get("Messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                messages.len(),
                1,
                "case {case:?}: expected the one message that was sent, got {received}"
            );
            assert_eq!(
                messages[0].get("Body").and_then(Value::as_str),
                Some(payload.as_str()),
                "case {case:?}: expected the body that was sent, got {received}"
            );
            let handle = messages[0]
                .get("ReceiptHandle")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no ReceiptHandle in {received}"));
            sqs_ok(
                &router,
                &case,
                "DeleteMessage",
                json!({"QueueUrl": url, "ReceiptHandle": handle}),
            )
            .await;
        }
    }
}

#[tokio::test]
async fn deleting_the_stack_deletes_the_queues_it_created() {
    let router = build_router();
    let case = "two queues deleted with their stack";
    let stack_name = "deleted-queue-stack";
    let template = r#"{"Resources":{
           "Kept":{"Type":"AWS::SQS::Queue","Properties":{"QueueName":"deleted-stack-kept"}},
           "Other":{"Type":"AWS::SQS::Queue"}},
         "Outputs":{"KeptUrl":{"Value":{"Ref":"Kept"}},
           "OtherUrl":{"Value":{"Ref":"Other"}}}}"#;

    let body = create_and_settle(&router, case, stack_name, template).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the stack to complete, got {body}"
    );
    let outputs = outputs_of(case, &body);
    let urls: Vec<String> = ["KeptUrl", "OtherUrl"]
        .iter()
        .map(|key| {
            outputs
                .get(*key)
                .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
                .clone()
        })
        .collect();
    for url in &urls {
        sqs_ok(
            &router,
            case,
            "GetQueueAttributes",
            json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
        )
        .await;
    }

    let (status, body) =
        cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );

    // Every queue the stack created is gone from SQS, which is what makes the stack's
    // resources the stack's own rather than leftovers. The wait is for that CONDITION.
    for url in &urls {
        poll_until_queue_is_gone(&router, case, url).await;
    }
}

#[tokio::test]
async fn a_queue_sqs_refuses_to_create_fails_the_stack() {
    let router = build_router();
    let case = "a visibility timeout outside the documented range";
    let stack_name = "refused-queue-stack";
    // "Valid values: An integer from 0 to 43,200 (12 hours)" — a value SQS's own
    // CreateQueue refuses, which is what the stack must report rather than completing.
    let template = r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue",
           "Properties":{"QueueName":"refused-stack-queue","VisibilityTimeout":99999}}},
         "Outputs":{"QueueUrl":{"Value":{"Ref":"Queue"}}}}"#;

    let body = create_and_settle(&router, case, stack_name, template).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the failed create to be rolled back rather than publish a \
         queue url nothing answers to, got {body}"
    );
    // A rollback that was carried out reports no stack-level reason: the summary of which
    // resource failed is on the events of the create that failed, and SQS's own refusal is on
    // that resource's event.
    let reason = xml_text(&body, "StackStatusReason").unwrap_or_default();
    assert!(
        reason.is_empty(),
        "case {case:?}: expected no reason on the rolled-back stack, got {reason:?}"
    );
    let (_, events) =
        cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    assert!(
        xml_texts(&events, "ResourceStatusReason")
            .iter()
            .any(|reported| reported.contains("VisibilityTimeout")),
        "case {case:?}: expected the failing resource's event to carry SQS's own refusal, \
         got {events}"
    );

    // And nothing was created: the name the template asked for resolves to no queue.
    let (status, answer) = sqs(
        &router,
        "GetQueueUrl",
        &json!({"QueueName": "refused-stack-queue"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected no queue of that name, got {status} with {answer}"
    );
    assert_eq!(
        sqs_error_code(&answer),
        "QueueDoesNotExist",
        "case {case:?}: expected QueueDoesNotExist, got {answer}"
    );
}

// ---------------------------------------------------------------------------
// A dropped property whose reset the same update already asks for
// ---------------------------------------------------------------------------

/// What an update that stops declaring a property must leave behind.
#[derive(Debug, Clone, Copy)]
enum DroppedOutcome {
    /// The queue is brought to the declared configuration in place: the stack reaches
    /// `UPDATE_COMPLETE` and the queue keeps its url and its messages.
    Applied,
    /// Amazon SQS publishes no value to put the property back to, so the update is refused
    /// naming it (the value is the property the failing resource's event must name) and the
    /// stack rolls back with the queue exactly as it was.
    Refused(&'static str),
}

/// One row of the dropped-property table: the properties the queue is created with, the
/// properties the update declares, and what the queue must report once the stack settles.
struct DroppedRow {
    case: &'static str,
    stack_name: &'static str,
    queue_name: &'static str,
    /// The `Properties` object the create declares, as template text.
    created: &'static str,
    /// The `Properties` object the update declares, as template text.
    updated: &'static str,
    outcome: DroppedOutcome,
    /// Attributes `GetQueueAttributes` must report once the stack has settled.
    expected_attributes: &'static [(&'static str, &'static str)],
    /// Attributes `GetQueueAttributes` must no longer report at all.
    absent_attributes: &'static [&'static str],
}

/// The rows differ along what the rule generalises over: WHICH property the update drops (a
/// number, a JSON document, the opaque key id), WHAT it goes back to (the attribute's own
/// documented default, or the empty value that removes it), how many are dropped at once,
/// WHICH option an encryption change then puts the queue on (the Amazon SQS owned key, a
/// customer managed key, neither named), the DIRECTION of that migration, the one property
/// Amazon SQS publishes no reset value for — plus the row where nothing is dropped at all,
/// which re-values both KMS attributes in a single update.
///
/// The attribute vocabulary and every expected default are Amazon SQS's own: `VisibilityTimeout`
/// ("Valid values: An integer from 0 to 43,200 (12 hours). Default: 30"),
/// `MessageRetentionPeriod` ("Default: 345,600 (4 days)"), `MaximumMessageSize` ("Default:
/// 1,048,576 bytes (1 MiB)"), `ReceiveMessageWaitTimeSeconds` ("Default: 0"),
/// `RedriveAllowPolicy` (a JSON object), `KmsMasterKeyId` ("the ID of an Amazon Web Services
/// managed customer master key (CMK) for Amazon SQS or a custom CMK"),
/// `KmsDataKeyReusePeriodSeconds` ("an integer representing seconds, between 60 seconds (1
/// minute) and 86,400 seconds (24 hours)") and `SqsManagedSseEnabled` ("enables server-side
/// queue encryption using SQS owned encryption keys"), of which "only one server-side
/// encryption option is supported per queue".
const DROPPED_ROWS: &[DroppedRow] = &[
    DroppedRow {
        case: "the visibility timeout dropped, which goes back to its documented default",
        stack_name: "dropped-timeout-stack",
        queue_name: "dropped-timeout-queue",
        created: r#"{"QueueName":"dropped-timeout-queue","VisibilityTimeout":90,
             "MessageRetentionPeriod":600}"#,
        updated: r#"{"QueueName":"dropped-timeout-queue","MessageRetentionPeriod":600}"#,
        outcome: DroppedOutcome::Applied,
        // The dropped property is back to the documented default; the one the update still
        // declares keeps the value it declares.
        expected_attributes: &[("VisibilityTimeout", "30"), ("MessageRetentionPeriod", "600")],
        absent_attributes: &[],
    },
    DroppedRow {
        case: "three numeric properties dropped in one update",
        stack_name: "dropped-numbers-stack",
        queue_name: "dropped-numbers-queue",
        created: r#"{"QueueName":"dropped-numbers-queue","MessageRetentionPeriod":600,
             "MaximumMessageSize":2048,"ReceiveMessageWaitTimeSeconds":10}"#,
        updated: r#"{"QueueName":"dropped-numbers-queue"}"#,
        outcome: DroppedOutcome::Applied,
        expected_attributes: &[
            ("MessageRetentionPeriod", "345600"),
            ("MaximumMessageSize", "1048576"),
            ("ReceiveMessageWaitTimeSeconds", "0"),
        ],
        absent_attributes: &[],
    },
    DroppedRow {
        case: "a JSON document dropped, which the queue stops carrying at all",
        stack_name: "dropped-document-stack",
        queue_name: "dropped-document-queue",
        created: r#"{"QueueName":"dropped-document-queue",
             "RedriveAllowPolicy":{"redrivePermission":"denyAll"}}"#,
        updated: r#"{"QueueName":"dropped-document-queue"}"#,
        outcome: DroppedOutcome::Applied,
        expected_attributes: &[],
        absent_attributes: &["RedriveAllowPolicy"],
    },
    DroppedRow {
        case: "the key and its reuse period dropped for the Amazon SQS owned key",
        stack_name: "sse-managed-stack",
        queue_name: "sse-managed-queue",
        created: r#"{"QueueName":"sse-managed-queue","KmsMasterKeyId":"alias/aws/sqs",
             "KmsDataKeyReusePeriodSeconds":70}"#,
        updated: r#"{"QueueName":"sse-managed-queue","SqsManagedSseEnabled":true}"#,
        outcome: DroppedOutcome::Applied,
        expected_attributes: &[("SqsManagedSseEnabled", "true")],
        absent_attributes: &["KmsMasterKeyId", "KmsDataKeyReusePeriodSeconds"],
    },
    DroppedRow {
        case: "the key and its reuse period dropped with no option declared in their place",
        stack_name: "sse-cleared-stack",
        queue_name: "sse-cleared-queue",
        created: r#"{"QueueName":"sse-cleared-queue","KmsMasterKeyId":"alias/aws/sqs",
             "KmsDataKeyReusePeriodSeconds":3600}"#,
        updated: r#"{"QueueName":"sse-cleared-queue"}"#,
        outcome: DroppedOutcome::Applied,
        // A queue taken off the Amazon SQS owned key is not put back on it by dropping the
        // KMS key it was moved to, so it reports the option it is on and no key.
        expected_attributes: &[("SqsManagedSseEnabled", "false")],
        absent_attributes: &["KmsMasterKeyId", "KmsDataKeyReusePeriodSeconds"],
    },
    DroppedRow {
        case: "nothing dropped: another key and another reuse period in one update",
        stack_name: "sse-rekey-stack",
        queue_name: "sse-rekey-queue",
        created: r#"{"QueueName":"sse-rekey-queue","KmsMasterKeyId":"alias/aws/sqs",
             "KmsDataKeyReusePeriodSeconds":70}"#,
        updated: r#"{"QueueName":"sse-rekey-queue","KmsMasterKeyId":"alias/aws/s3",
             "KmsDataKeyReusePeriodSeconds":3600}"#,
        outcome: DroppedOutcome::Applied,
        expected_attributes: &[
            ("KmsMasterKeyId", "alias/aws/s3"),
            ("KmsDataKeyReusePeriodSeconds", "3600"),
            ("SqsManagedSseEnabled", "false"),
        ],
        absent_attributes: &[],
    },
    DroppedRow {
        case: "the other direction: the Amazon SQS owned key replaced by a KMS key",
        stack_name: "sse-keyed-stack",
        queue_name: "sse-keyed-queue",
        created: r#"{"QueueName":"sse-keyed-queue","SqsManagedSseEnabled":true}"#,
        updated: r#"{"QueueName":"sse-keyed-queue","SqsManagedSseEnabled":false,
             "KmsMasterKeyId":"alias/aws/sqs","KmsDataKeyReusePeriodSeconds":600}"#,
        outcome: DroppedOutcome::Applied,
        expected_attributes: &[
            ("KmsMasterKeyId", "alias/aws/sqs"),
            ("KmsDataKeyReusePeriodSeconds", "600"),
            ("SqsManagedSseEnabled", "false"),
        ],
        absent_attributes: &[],
    },
    DroppedRow {
        case: "the reuse period dropped while the queue stays on its key",
        stack_name: "sse-period-stack",
        queue_name: "sse-period-queue",
        created: r#"{"QueueName":"sse-period-queue","KmsMasterKeyId":"alias/aws/sqs",
             "KmsDataKeyReusePeriodSeconds":600}"#,
        // The queue stays on the key, so the period is not reset by anything this update
        // asks for: it would have to be put back to Amazon SQS's own documented default,
        // which `SetQueueAttributes` cannot be asked for.
        updated: r#"{"QueueName":"sse-period-queue","KmsMasterKeyId":"alias/aws/sqs"}"#,
        outcome: DroppedOutcome::Refused("KmsDataKeyReusePeriodSeconds"),
        expected_attributes: &[
            ("KmsMasterKeyId", "alias/aws/sqs"),
            ("KmsDataKeyReusePeriodSeconds", "600"),
            ("SqsManagedSseEnabled", "false"),
        ],
        absent_attributes: &[],
    },
];

/// A property an update no longer declares is RESET: the queue goes back to the value a queue
/// created without that property carries — the attribute's own documented default, or the
/// empty value that removes an attribute whose form admits text of any length — and the stack
/// reaches `UPDATE_COMPLETE`. Only a property Amazon SQS publishes no such value for is
/// refused, with the queue left exactly as it is.
///
/// The reset reaches the queue through that service's own `SetQueueAttributes`, so the queue
/// keeps its url and its messages: same queue, re-configured, never replaced. The encryption
/// rows are the case where one setting spans three attributes — an empty `KmsMasterKeyId`
/// takes a queue off its KMS key and `KmsDataKeyReusePeriodSeconds` is the period that key is
/// used under, so a declaration leaving the queue on no customer managed key drops the period
/// with the key.
#[tokio::test]
async fn an_update_resets_a_dropped_property_to_the_value_a_queue_without_it_carries() {
    let router = build_router();

    for row in DROPPED_ROWS {
        let case = row.case;
        let body = deploy_and_poll(
            &router,
            case,
            "CreateStack",
            row.stack_name,
            &one_queue_template(row.created),
        )
        .await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete before the update, got {body}"
        );
        let url = outputs_of(case, &body)
            .get("QueueUrl")
            .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl output in {body}"))
            .clone();
        assert_eq!(
            url,
            queue_url(row.queue_name),
            "case {case:?}: expected the declared queue's url"
        );
        let created_timestamp = reported_attributes(&router, case, &url)
            .await
            .get("CreatedTimestamp")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no CreatedTimestamp for {url}"));
        // One message held across the deployment: a REPLACED queue would not have it.
        let payload = format!("before the update of {}", row.queue_name);
        sqs_ok(
            &router,
            case,
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": payload}),
        )
        .await;

        let body = deploy_and_poll(
            &router,
            case,
            "UpdateStack",
            row.stack_name,
            &one_queue_template(row.updated),
        )
        .await;
        let status = xml_text(&body, "StackStatus").unwrap_or_default();
        let reason = xml_text(&body, "StackStatusReason").unwrap_or_default();
        match row.outcome {
            DroppedOutcome::Applied => assert_eq!(
                (status.as_str(), reason.as_str()),
                ("UPDATE_COMPLETE", ""),
                "case {case:?}: expected the update to be applied in place, got {body}"
            ),
            DroppedOutcome::Refused(property) => {
                assert_eq!(
                    (status.as_str(), reason.as_str()),
                    (
                        "UPDATE_ROLLBACK_COMPLETE",
                        resource_failure_summary(failed_action::UPDATE, ["Queue"]).as_str()
                    ),
                    "case {case:?}: expected the refused reset to roll the stack back, got \
                     {body}"
                );
                let (_, events) = cloudformation(
                    &router,
                    "DescribeStackEvents",
                    &[("StackName", row.stack_name)],
                )
                .await;
                assert!(
                    xml_texts(&events, "ResourceStatusReason")
                        .iter()
                        .any(|reported| reported.contains(property)),
                    "case {case:?}: expected the failing resource's event to name {property}, \
                     got {events}"
                );
            }
        }

        // What the queue reports is what the settled stack says it is.
        let attributes = reported_attributes(&router, case, &url).await;
        for (attribute, value) in row.expected_attributes {
            assert_eq!(
                attributes.get(*attribute).map(String::as_str),
                Some(*value),
                "case {case:?}: expected {attribute}={value}, got {attributes:?}"
            );
        }
        for attribute in row.absent_attributes {
            assert!(
                !attributes.contains_key(*attribute),
                "case {case:?}: expected {attribute} to be reported no longer, got \
                 {attributes:?}"
            );
        }

        // The same queue throughout: the url still resolves to it, it was created at the
        // same instant, and the message sent before the deployment is still there.
        let resolved = sqs_ok(
            &router,
            case,
            "GetQueueUrl",
            json!({"QueueName": row.queue_name}),
        )
        .await;
        assert_eq!(
            resolved.get("QueueUrl").and_then(Value::as_str),
            Some(url.as_str()),
            "case {case:?}: expected the deployment to keep the queue's url, got {resolved}"
        );
        assert_eq!(
            attributes.get("CreatedTimestamp").map(String::as_str),
            Some(created_timestamp.as_str()),
            "case {case:?}: expected the queue the stack created, not a replacement"
        );
        let received = sqs_ok(
            &router,
            case,
            "ReceiveMessage",
            json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
        )
        .await;
        let bodies: Vec<&str> = received
            .get("Messages")
            .and_then(Value::as_array)
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| message.get("Body").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            bodies,
            vec![payload.as_str()],
            "case {case:?}: expected the queue to keep what it holds, got {received}"
        );

        // And it still round-trips a message under whichever encryption option the
        // declaration left it on.
        let after = format!("after the update of {}", row.queue_name);
        sqs_ok(
            &router,
            case,
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": after}),
        )
        .await;
        let received = sqs_ok(
            &router,
            case,
            "ReceiveMessage",
            json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
        )
        .await;
        assert_eq!(
            received["Messages"][0]["Body"].as_str(),
            Some(after.as_str()),
            "case {case:?}: expected the queue to still round-trip a message, got {received}"
        );
    }
}

// ---------------------------------------------------------------------------
// The service refusal a resource handler quotes
// ---------------------------------------------------------------------------

/// Amazon SQS's own sentence for a queue attribute value it does not accept: it names the
/// attribute and nothing else, so every out-of-range value of one attribute is refused with
/// the same sentence.
const SQS_REFUSED_PERIOD: &str =
    "Invalid value for the parameter KmsDataKeyReusePeriodSeconds.";

/// What an AWS SDK appends to a service's own sentence when a call it made was refused: the
/// service it called, the status it answered and the id of the refused request.
const SQS_SDK_DIAGNOSTICS: &str = " (Service: Sqs, Status Code: 400, Request ID: ";

/// And, past that block, the attempt the SDK was on when the call was refused.
const SDK_ATTEMPT_COUNT: &str = ") (SDK Attempt Count: ";

/// How CloudFormation opens a reason that QUOTES a resource provider's answer.
const QUOTED_BY_THE_HANDLER: &str = "Resource handler returned message: \"";

/// The published range `KmsDataKeyReusePeriodSeconds` accepts — "an integer representing
/// seconds, between 60 seconds (1 minute) and 86,400 seconds (24 hours)" — so each row here
/// is a value one step outside one of its two bounds, or far outside it.
const PERIODS_OUT_OF_RANGE: &[(&str, &str, &str)] = &[
    ("one below the published minimum", "period-min-stack", "59"),
    ("one above the published maximum", "period-max-stack", "86401"),
    ("far below the published minimum", "period-low-stack", "30"),
];

/// When the service that owns a resource REFUSES the call a stack's update makes, the
/// resource's `UPDATE_FAILED` reason is the resource handler quoting that service's own
/// sentence WITH the diagnostics an AWS SDK appends to a refused call — the service it
/// called, the status it answered, the id of the refused request and the attempt it was on —
/// so a client can correlate the stack failure with the service call that failed.
///
/// The request id and the attempt count are per-call values, so what is asserted of them is
/// that they are there and well formed, not what one run produced.
#[tokio::test]
async fn a_refused_queue_update_quotes_the_services_sentence_with_its_sdk_diagnostics() {
    let router = build_router();

    for (case, stack_name, period) in PERIODS_OUT_OF_RANGE {
        let queue_name = format!("{stack_name}-queue");
        let created = format!(
            r#"{{"QueueName":"{queue_name}","KmsMasterKeyId":"alias/aws/sqs",
                 "KmsDataKeyReusePeriodSeconds":600}}"#
        );
        let body = deploy_and_poll(
            &router,
            case,
            "CreateStack",
            stack_name,
            &one_queue_template(&created),
        )
        .await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete before the update, got {body}"
        );

        let updated = format!(
            r#"{{"QueueName":"{queue_name}","KmsMasterKeyId":"alias/aws/sqs",
                 "KmsDataKeyReusePeriodSeconds":{period}}}"#
        );
        let body = deploy_and_poll(
            &router,
            case,
            "UpdateStack",
            stack_name,
            &one_queue_template(&updated),
        )
        .await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("UPDATE_ROLLBACK_COMPLETE"),
            "case {case:?}: expected the refused update to roll the stack back, got {body}"
        );

        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        let reason = xml_texts(&events, "ResourceStatusReason")
            .into_iter()
            .find(|reported| reported.contains(SQS_REFUSED_PERIOD))
            .unwrap_or_else(|| {
                panic!("case {case:?}: no event quotes the service's refusal in {events}")
            });

        assert!(
            reason.starts_with(QUOTED_BY_THE_HANDLER),
            "case {case:?}: expected the reason to quote the resource handler's answer, got \
             {reason:?}"
        );
        assert!(
            reason.contains(&format!("{SQS_REFUSED_PERIOD}{SQS_SDK_DIAGNOSTICS}")),
            "case {case:?}: expected the service's sentence followed by the SDK's service, \
             status and request id, got {reason:?}"
        );
        assert!(
            reason.contains("HandlerErrorCode: InvalidRequest)"),
            "case {case:?}: expected the refusal to be classified as InvalidRequest, got \
             {reason:?}"
        );

        // The two per-call values the block carries are there and well formed: an id of the
        // refused request, and the attempt the SDK was on.
        let after_service = reason
            .split_once(SQS_SDK_DIAGNOSTICS)
            .unwrap_or_else(|| panic!("case {case:?}: no SDK diagnostics in {reason:?}"))
            .1;
        let (request_id, after_id) = after_service
            .split_once(SDK_ATTEMPT_COUNT)
            .unwrap_or_else(|| panic!("case {case:?}: no SDK attempt count in {reason:?}"));
        assert!(
            !request_id.is_empty() && !request_id.contains(' '),
            "case {case:?}: expected an id for the refused request, got {request_id:?}"
        );
        let attempts = after_id
            .split_once(')')
            .unwrap_or_else(|| panic!("case {case:?}: unterminated attempt count in {reason:?}"))
            .0;
        assert!(
            attempts.parse::<u32>().is_ok_and(|count| count >= 1),
            "case {case:?}: expected the attempt the SDK was on, got {attempts:?}"
        );
    }
}
