// SPDX-License-Identifier: CC0-1.0

//! A SAM function's EventBridge-rule event really leaves an invocable target behind: Amazon
//! EventBridge holds the rule with the function's own ARN as its target and the declared input
//! on it.
//!
//! The rule under test: **the `AWS::Serverless-2016-10-31` transform expands an event source
//! that becomes an `AWS::Events::Rule` into a rule whose single target names the function —
//! which CloudFormation resolves to the ARN AWS Lambda minted for it as the rule is deployed —
//! and carries the members the event declares about that target, so `events
//! ListTargetsByRule` on the generated rule reports a target whose `Arn` is that function's ARN
//! and whose `Input` is the text the event declared.** Three crates have to agree for that to
//! hold (CloudFormation expands the macro and makes the calls, EventBridge holds the rule and
//! its targets, Lambda and IAM answer for the function and the role the transform synthesizes),
//! so the suite lives here rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: whether the event declares an input at
//! all, whether it names a target id of its own instead of taking the generated one, and which
//! event type the rule is expanded from (`Schedule`, `EventBridgeRule`) and so whether the rule
//! is driven by a schedule expression or by an event pattern.
//!
//! Every expected value is computed here from what the row declares, except each rule's name and
//! each function's ARN — the identifiers the stack published and the owning services minted,
//! which is exactly what makes the target invocable rather than a value this suite chose. What
//! the PROCESSED template carries for the same expansion is
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/sam_rule_event_target_members.rs`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element reader this test crate writes ONCE
// (`tests/all/query_wire.rs`), the crate's one SigV4 header builder, and its one waiter for a
// stack's clock-owed transition: the wait is on the CONDITION, looked for again until it holds.
use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::query_wire::{form_encode, opt_element};
use crate::rds_docdb_neptune_signing_name_routing::authorization;

/// The Region every request here is signed for, and so the Region the stack's resources belong
/// to.
const REGION: &str = "us-east-1";

/// The `StackStatus` the rule is stated about.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The stack every row is deployed in: one stack, so the rows are expanded by one macro run.
const STACK: &str = "sam-rule-target-invocable";

/// The emulator with the four services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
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

/// Call one Amazon EventBridge operation (`sigv4Name: events`, service shape `AWSEvents`,
/// `awsJson1_1`).
async fn events(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header("authorization", authorization("events"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// One AWS Lambda read over that service's restJson wire.
async fn lambda(router: &MultiServiceRouter, path: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("authorization", authorization("lambda"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The physical id the stack published for one of its logical resources — for a rule, the name
/// EventBridge holds it under; for a function, the name AWS Lambda holds it under.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    logical_id: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "DescribeStackResource",
        &[("StackName", STACK), ("LogicalResourceId", logical_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResource for {logical_id}, got \
         {status} with body {body}"
    );
    opt_element(&body, "PhysicalResourceId").unwrap_or_else(|| {
        panic!("case {case:?}: no <PhysicalResourceId> for {logical_id} in {body}")
    })
}

/// The ARN AWS Lambda itself reports for the function it holds under `name`
/// (`GetFunctionConfiguration$FunctionArn`) — the ARN a target has to name for the invocation to
/// reach anything.
async fn function_arn(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, reported) = lambda(
        router,
        &format!("/2015-03-31/functions/{name}/configuration"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetFunctionConfiguration on {name:?}, got {status} \
         with body {reported}"
    );
    reported
        .get("FunctionArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no FunctionArn for {name:?} in {reported}"))
        .to_string()
}

/// The payload a row's invocation is handed, as `Target$Input` carries one: "valid JSON text
/// passed to the target".
const BATCH_INPUT: &str = r#"{"batch":"overnight"}"#;

/// One row of the table: one `AWS::Serverless::Function` with one EventBridge-rule event, and
/// what EventBridge must then report for the single target of the rule it became.
struct Row {
    case: &'static str,
    /// The function's logical id, and the name the event is declared under: the rule the
    /// transform adds carries the two concatenated as its own logical id.
    function: &'static str,
    event: &'static str,
    /// The event's `Type`, as the AWS SAM event-source reference spells it.
    event_type: &'static str,
    /// The event's `Properties`, as this row declares them.
    properties: Value,
    /// The `Id` the installed target must carry.
    expected_id: &'static str,
    /// The `Input` it must carry — `None` for a row whose event declares none.
    expected_input: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Schedule event declaring the input its invocation carries",
            function: "Batcher",
            event: "Tick",
            event_type: "Schedule",
            properties: json!({ "Schedule": "rate(1 minute)", "Input": BATCH_INPUT }),
            expected_id: "BatcherTickLambdaTarget",
            expected_input: Some(BATCH_INPUT),
        },
        Row {
            case: "a Schedule event declaring no input",
            function: "Plain",
            event: "Tick",
            event_type: "Schedule",
            properties: json!({ "Schedule": "rate(10 minutes)" }),
            expected_id: "PlainTickLambdaTarget",
            expected_input: None,
        },
        Row {
            case: "an EventBridgeRule event naming the target's own id beside an input",
            function: "Router",
            event: "Objects",
            event_type: "EventBridgeRule",
            properties: json!({
                "Pattern": {"source": ["aws.s3"], "detail-type": ["Object Created"]},
                "Input": BATCH_INPUT,
                "Target": {"Id": "objects-to-router"},
            }),
            expected_id: "objects-to-router",
            expected_input: Some(BATCH_INPUT),
        },
    ]
}

/// The SAM template every row is declared in: one function per row, each with the one event that
/// row states.
fn sam_template(rows: &[Row]) -> String {
    let resources: serde_json::Map<String, Value> = rows
        .iter()
        .map(|row| {
            let mut events = serde_json::Map::new();
            events.insert(
                row.event.to_string(),
                json!({ "Type": row.event_type, "Properties": row.properties.clone() }),
            );
            (
                row.function.to_string(),
                json!({
                    "Type": "AWS::Serverless::Function",
                    "Properties": {
                        "Handler": "index.handler",
                        "Runtime": "python3.12",
                        "InlineCode": "def handler(event, context):\n    return 1\n",
                        "Events": Value::Object(events),
                    }
                }),
            )
        })
        .collect();
    json!({
        "Transform": "AWS::Serverless-2016-10-31",
        "Resources": Value::Object(resources),
    })
    .to_string()
}

#[tokio::test]
async fn a_sam_event_sources_rule_target_names_the_function_and_carries_its_input() {
    let router = build_router();
    let rows = rows();

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &sam_template(&rows)),
            // The role the transform synthesizes for each function is acknowledged with
            // CAPABILITY_IAM, and the macro itself with CAPABILITY_AUTO_EXPAND.
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let (settled, described) = wait_for_stack_status(&router, STACK, CREATE_COMPLETE).await;
    assert_eq!(
        settled, CREATE_COMPLETE,
        "expected the stack to deploy the expanded template, got {settled:?} with body {described}"
    );

    for row in &rows {
        let case = row.case;
        let rule_logical_id = format!("{}{}", row.function, row.event);
        let rule_name = physical_id(&router, case, &rule_logical_id).await;
        let function_name = physical_id(&router, case, row.function).await;
        let expected_arn = function_arn(&router, case, &function_name).await;

        let (status, listed) =
            events(&router, "ListTargetsByRule", &json!({ "Rule": rule_name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListTargetsByRule on {rule_name:?}, got \
             {status} with body {listed}"
        );
        let targets = listed
            .get("Targets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            targets.len(),
            1,
            "case {case:?}: expected the rule {rule_name:?} to carry exactly one target, got \
             {listed}"
        );
        let target = &targets[0];
        assert_eq!(
            target.get("Arn").and_then(Value::as_str),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the target to name the function's own ARN \
             {expected_arn:?}, got {target}"
        );
        assert_eq!(
            target.get("Id").and_then(Value::as_str),
            Some(row.expected_id),
            "case {case:?}: expected the target id {:?}, got {target}",
            row.expected_id
        );
        assert_eq!(
            target.get("Input").and_then(Value::as_str),
            row.expected_input,
            "case {case:?}: expected the target input {:?}, got {target}",
            row.expected_input
        );
    }
}
