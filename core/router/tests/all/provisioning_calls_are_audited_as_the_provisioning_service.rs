// SPDX-License-Identifier: CC0-1.0

//! The CloudTrail record of a call a STACK made: which principal it is attributed to, and
//! which service it names as the one that made it.
//!
//! RULE: a call one service of this emulator makes to another service's API while carrying
//! out a caller's own call is recorded as a management event of the service that was CALLED
//! — its `eventSource`, its operation's `eventName` — with the identity of the client whose
//! call needed it and `userIdentity.invokedBy` naming the service that made it. A call the
//! client made itself names no such service. That one fact is how an auditor tells the two
//! apart, which is the whole point of auditing an infrastructure deployment: the stack
//! lifecycle is the caller's, and the resource calls the deployment made are
//! CloudFormation's.
//!
//! WHICH identity such a call is attributed to is the identity the service made it AS. A
//! stack that names a service role makes its calls as a session of that role —
//! "CloudFormation uses the role's credentials to make calls on your behalf"
//! (`CreateStack$RoleARN`) — so the record names that session and its issuing role, not the
//! principal that asked for the deployment; a stack that names none is carried out with the
//! caller's own credentials, and the record names that caller.
//!
//! Only a cross-service suite can pin it: CloudFormation makes the calls (awsQuery), the
//! services that own the declared resources serve and record them (Amazon SQS over awsJson,
//! AWS Systems Manager over awsJson), IAM holds the role a deployment acts as (awsQuery), and
//! the records are read back through `cloudtrail:LookupEvents` (awsJson1_1) — five services
//! over ONE engine, as `core/router/src/lib.rs` mounts them.
//!
//! The rows span what the rule generalises over: which service was called, which wire it
//! publishes, whether the call CREATED a resource or CHANGED one, which identity the
//! deployment acted as, and — the control half of the same rule — whether the call was made
//! by a service for the client or by the client itself, over both a called service's API and
//! CloudFormation's own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this test crate states ONCE.
use crate::query_wire::{authorization, element, form_encode, opt_element};

/// The Region every call here is signed for, and so the Region the records live in.
const REGION: &str = "us-west-2";

/// The service principal of the service that makes a stack's resource calls, which is what
/// the record of such a call names as `invokedBy`.
const CLOUDFORMATION: &str = "cloudformation.amazonaws.com";

/// The `eventSource` of each service whose API this deployment reaches.
const SQS: &str = "sqs.amazonaws.com";
const SSM: &str = "ssm.amazonaws.com";

/// The stack this suite deploys, and the resources its template declares.
const STACK: &str = "audited-provisioning-stack";
const STACK_QUEUE: &str = "audited-provisioning-stack-queue";
const STACK_PARAMETER: &str = "/audited-provisioning/stack-parameter";

/// The stack deployed under a service ROLE, and the queue it declares: a deployment that
/// names a role makes its calls as a session of that role, so the records of those calls
/// name that session rather than the principal that asked for the deployment.
const ROLE_STACK: &str = "audited-provisioning-role-stack";
const ROLE_STACK_QUEUE: &str = "audited-provisioning-role-stack-queue";
const DEPLOYMENT_ROLE: &str = "audited-provisioning-deployer";

/// The session name CloudFormation's own calls are made under, which is the last segment of
/// the session principal a deployment acting as a role is attributed to.
const SESSION_NAME: &str = "AWSCloudFormation";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The queue the CLIENT creates itself, beside the one its stack creates: the control row,
/// whose record must name no service at all.
const CLIENT_QUEUE: &str = "audited-provisioning-client-queue";

/// The visibility timeout the template declares, and the one its update asks for — an
/// in-place change of a mutable property, which the deployment applies through the owning
/// service's own update API.
const FIRST_TIMEOUT: &str = "30";
const UPDATED_TIMEOUT: &str = "45";

/// How long a deployment is given to settle, and how often it is looked at. The wait is on
/// the CONDITION — the stack reaching a terminal status — so nothing here sleeps a fixed
/// span on the deployment's behalf, and the deadline is far longer than the spans this
/// emulator gives these transitions, so a loaded host cannot decide the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(240);
const POLL: Duration = Duration::from_millis(100);

/// The four services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, the two services that own the
/// declared resources, and CloudTrail, which reports the records they wrote.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: every call carries a credential scope so
    // the router can name the target service, and the signature itself is not under test.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(engine),
    );
    router
}

/// One answered request: its status and its body verbatim.
struct Answered {
    status: u16,
    body: Bytes,
}

impl Answered {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// Dispatch one request as it arrives on the wire, signed for `signing_name`.
async fn dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answered {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("authorization", authorization(signing_name, REGION));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response =
        Box::pin(router.dispatch(builder.body(body).expect("a well-formed request"))).await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        body,
    }
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> Answered {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    dispatch(
        router,
        "cloudformation",
        &[("content-type", "application/x-www-form-urlencoded")],
        Bytes::from(body),
    )
    .await
}

/// Call one awsJson operation of `signing_name`, as its own SDK does.
async fn json_rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target: &str,
    request: &Value,
) -> Answered {
    dispatch(
        router,
        signing_name,
        &[("content-type", content_type), ("x-amz-target", target)],
        Bytes::from(request.to_string()),
    )
    .await
}

/// The template the role-backed stack deploys: one queue, in the service that owns it.
fn role_stack_template() -> String {
    json!({
        "Resources": {
            "Queue": {
                "Type": "AWS::SQS::Queue",
                "Properties": {"QueueName": ROLE_STACK_QUEUE},
            },
        }
    })
    .to_string()
}

/// The trust policy letting CloudFormation assume the deployment role, which is what a stack
/// naming it is admitted by.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": CLOUDFORMATION},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The template the stack deploys: one resource in each of the two owning services, with the
/// mutable property the update changes.
fn template(timeout: &str) -> String {
    json!({
        "Resources": {
            "Queue": {
                "Type": "AWS::SQS::Queue",
                "Properties": {"QueueName": STACK_QUEUE, "VisibilityTimeout": timeout},
            },
            "Parameter": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": STACK_PARAMETER,
                    "Type": "String",
                    "Value": "the value the stack put",
                },
            },
        }
    })
    .to_string()
}

/// Poll `stack` until it reports a status that is not `*_IN_PROGRESS`, and answer that
/// status.
async fn settled_status(router: &MultiServiceRouter, stack: &str) -> String {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answered = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        let body = answered.text();
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        let settled = answered.status != 200
            || (!reported.is_empty() && !reported.ends_with("_IN_PROGRESS"));
        if settled || Instant::now() >= giving_up_at {
            return reported;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Every resource failure the stack reported, which a deployment that did not reach the
/// status it must quotes.
async fn reported_failures(router: &MultiServiceRouter, stack: &str) -> String {
    let answered = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    answered.text()
}

/// The parsed `CloudTrailEvent` documents `cloudtrail:LookupEvents` reports for one event
/// name — the way a client reads an account's event history back.
async fn lookup(router: &MultiServiceRouter, event_name: &str) -> Vec<Value> {
    let answered = json_rpc(
        router,
        "cloudtrail",
        "application/x-amz-json-1.1",
        "CloudTrail_20131101.LookupEvents",
        &json!({
            "LookupAttributes": [{
                "AttributeKey": "EventName",
                "AttributeValue": event_name,
            }],
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "LookupEvents(EventName={event_name}) must succeed, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()["Events"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "LookupEvents reports an Events list, got {}",
                answered.text()
            )
        })
        .iter()
        .map(|event| {
            let document = event["CloudTrailEvent"]
                .as_str()
                .unwrap_or_else(|| panic!("an event carries its CloudTrailEvent: {event}"));
            serde_json::from_str(document)
                .unwrap_or_else(|error| panic!("CloudTrailEvent is JSON ({error}): {document}"))
        })
        .collect()
}

/// One call the account's event history must hold, and whose record this suite judges.
struct Row {
    /// What the row is, named in every assertion it drives.
    case: &'static str,
    /// The service whose API was called, as its records' `eventSource` names it.
    event_source: &'static str,
    /// The operation that was called, as the called service publishes it.
    event_name: &'static str,
    /// Where in the record's `requestParameters` the resource this call was about is named,
    /// which is what tells this call from another of the same operation.
    parameter: &'static str,
    /// The text that parameter carries for THIS call.
    names: String,
    /// The service that made the call, as `userIdentity.invokedBy` must name it — `None`
    /// for a call the client made itself.
    invoked_by: Option<&'static str>,
    /// The identity the call was made AS, as `userIdentity.arn` must name it.
    arn: String,
    /// `userIdentity.type` of that identity.
    principal_type: &'static str,
    /// The ARN of the entity that ISSUED the identity, for a call made as a session of a
    /// role — `sessionContext.sessionIssuer.arn`. `None` for a call made by a principal
    /// that issued nothing, whose record carries no session block at all.
    issued_by: Option<String>,
}

/// The record among the event history's records of one operation that is about this row's
/// resource.
fn record_of<'a>(row: &Row, events: &'a [Value]) -> &'a Value {
    let found: Vec<&Value> = events
        .iter()
        .filter(|event| {
            event
                .pointer(row.parameter)
                .and_then(Value::as_str)
                .is_some_and(|named| named.contains(row.names.as_str()))
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {:?}: expected exactly one {} record naming {:?} at {}, got {events:?}",
        row.case,
        row.event_name,
        row.names,
        row.parameter
    );
    found[0]
}

#[tokio::test]
async fn a_call_a_stack_made_names_cloudformation_and_the_identity_it_deployed_as() {
    let router = emulator();

    // The principal every call here is signed by, as event history names it: the IAM user the
    // emulator's published credential speaks for
    // (`service_common::caller_principal::ambient_user_arn`).
    let caller = format!("arn:aws:iam::{ACCOUNT}:user/emulator");
    // ...and the session principal a deployment acting as the role is attributed to.
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{DEPLOYMENT_ROLE}");
    let role_session = format!("arn:aws:sts::{ACCOUNT}:assumed-role/{DEPLOYMENT_ROLE}/{SESSION_NAME}");

    // The control row's queue, created by the CLIENT over Amazon SQS's own wire.
    let created = json_rpc(
        &router,
        "sqs",
        "application/x-amz-json-1.0",
        "AmazonSQS.CreateQueue",
        &json!({"QueueName": CLIENT_QUEUE}),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "the client's own CreateQueue must succeed, got {} with {:?}",
        created.status,
        created.text()
    );

    // The role a stack below deploys under, written by IAM's own `CreateRole` on this engine.
    let (status, body) = crate::query_wire::query(
        &router,
        "iam",
        REGION,
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", DEPLOYMENT_ROLE),
            ("AssumeRolePolicyDocument", &trust_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole must succeed, got {status} with {body:?}"
    );
    assert_eq!(
        element(&body, "Arn"),
        role_arn,
        "setup: the role is the one the stack names"
    );

    // The deployment: the stack creates a queue in Amazon SQS and a parameter in AWS Systems
    // Manager, each through that service's own create API.
    let submitted = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template(FIRST_TIMEOUT)),
        ],
    )
    .await;
    assert_eq!(
        submitted.status,
        200,
        "CreateStack must be accepted, got {} with {:?}",
        submitted.status,
        submitted.text()
    );
    let stack_id = element(&submitted.text(), "StackId");
    let settled = settled_status(&router, STACK).await;
    assert_eq!(
        settled,
        "CREATE_COMPLETE",
        "the stack must create its resources, got {settled:?}; the events it recorded: {}",
        reported_failures(&router, STACK).await
    );

    // ...and the update: the one mutable property the revision changes is applied to the
    // queue the stack already created, through the owning service's own update API.
    let updated = cloudformation(
        &router,
        "UpdateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template(UPDATED_TIMEOUT)),
        ],
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "UpdateStack must be accepted, got {} with {:?}",
        updated.status,
        updated.text()
    );
    let settled = settled_status(&router, STACK).await;
    assert_eq!(
        settled,
        "UPDATE_COMPLETE",
        "the update must be applied in place, got {settled:?}; the events it recorded: {}",
        reported_failures(&router, STACK).await
    );

    // And the same deployment under a service ROLE, whose calls are made as a session of it.
    let under_role = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", ROLE_STACK),
            ("TemplateBody", &role_stack_template()),
            ("RoleARN", &role_arn),
        ],
    )
    .await;
    assert_eq!(
        under_role.status,
        200,
        "CreateStack with a service role must be accepted, got {} with {:?}",
        under_role.status,
        under_role.text()
    );
    let settled = settled_status(&router, ROLE_STACK).await;
    assert_eq!(
        settled,
        "CREATE_COMPLETE",
        "the role-backed stack must create its queue, got {settled:?}; the events it \
         recorded: {}",
        reported_failures(&router, ROLE_STACK).await
    );

    let rows = [
        Row {
            case: "the queue the stack created",
            event_source: SQS,
            event_name: "CreateQueue",
            parameter: "/requestParameters/queueName",
            names: STACK_QUEUE.to_string(),
            invoked_by: Some(CLOUDFORMATION),
            arn: caller.clone(),
            principal_type: "IAMUser",
            issued_by: None,
        },
        Row {
            case: "the attribute change the stack's update applied",
            event_source: SQS,
            event_name: "SetQueueAttributes",
            parameter: "/requestParameters/queueUrl",
            names: STACK_QUEUE.to_string(),
            invoked_by: Some(CLOUDFORMATION),
            arn: caller.clone(),
            principal_type: "IAMUser",
            issued_by: None,
        },
        Row {
            case: "the parameter the stack put in another service",
            event_source: SSM,
            event_name: "PutParameter",
            parameter: "/requestParameters/name",
            names: STACK_PARAMETER.to_string(),
            invoked_by: Some(CLOUDFORMATION),
            arn: caller.clone(),
            principal_type: "IAMUser",
            issued_by: None,
        },
        Row {
            case: "the queue a stack deploying under its service role created",
            event_source: SQS,
            event_name: "CreateQueue",
            parameter: "/requestParameters/queueName",
            names: ROLE_STACK_QUEUE.to_string(),
            invoked_by: Some(CLOUDFORMATION),
            arn: role_session.clone(),
            principal_type: "AssumedRole",
            issued_by: Some(role_arn.clone()),
        },
        Row {
            case: "the queue the client created itself",
            event_source: SQS,
            event_name: "CreateQueue",
            parameter: "/requestParameters/queueName",
            names: CLIENT_QUEUE.to_string(),
            invoked_by: None,
            arn: caller.clone(),
            principal_type: "IAMUser",
            issued_by: None,
        },
        Row {
            case: "the stack lifecycle call the client made",
            event_source: CLOUDFORMATION,
            event_name: "CreateStack",
            parameter: "/requestParameters/stackName",
            names: STACK.to_string(),
            invoked_by: None,
            arn: caller.clone(),
            principal_type: "IAMUser",
            issued_by: None,
        },
        Row {
            case: "the stack update the client asked for",
            event_source: CLOUDFORMATION,
            event_name: "UpdateStack",
            parameter: "/requestParameters/stackName",
            names: STACK.to_string(),
            invoked_by: None,
            arn: caller.clone(),
            principal_type: "IAMUser",
            issued_by: None,
        },
    ];

    for row in &rows {
        let events = lookup(&router, row.event_name).await;
        let record = record_of(row, &events);
        assert_eq!(
            record.get("eventSource"),
            Some(&json!(row.event_source)),
            "case {:?}: the record belongs to the service that was CALLED, got {record}",
            row.case
        );
        let named = record.pointer("/userIdentity/invokedBy").cloned();
        assert_eq!(
            named,
            row.invoked_by.map(|principal| json!(principal)),
            "case {:?}: expected invokedBy {:?}, got {named:?} in {record}",
            row.case,
            row.invoked_by
        );
        // ...and the identity the call was made AS, which for a deployment under a service
        // role is a session of that role and not the principal that asked for it.
        let identity = record.pointer("/userIdentity/arn").cloned();
        assert_eq!(
            identity,
            Some(json!(row.arn)),
            "case {:?}: expected the call attributed to {:?}, got {identity:?} in {record}",
            row.case,
            row.arn
        );
        let kind = record.pointer("/userIdentity/type").cloned();
        assert_eq!(
            kind,
            Some(json!(row.principal_type)),
            "case {:?}: expected the identity type {:?}, got {kind:?} in {record}",
            row.case,
            row.principal_type
        );
        let issuer = record
            .pointer("/userIdentity/sessionContext/sessionIssuer/arn")
            .cloned();
        assert_eq!(
            issuer,
            row.issued_by.as_ref().map(|arn| json!(arn)),
            "case {:?}: expected the session issued by {:?}, got {issuer:?} in {record}",
            row.case,
            row.issued_by
        );
    }

    // The stack the records are about is the one that was deployed, which is what joins this
    // history to the deployment that produced it.
    assert!(
        stack_id.contains(STACK),
        "the deployed stack id names the stack, got {stack_id:?}"
    );
}
