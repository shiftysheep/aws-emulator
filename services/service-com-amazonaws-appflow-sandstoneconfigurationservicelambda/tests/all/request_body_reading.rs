// SPDX-License-Identifier: CC0-1.0

//! How a request BODY is read before any handler of this service runs, end to end over HTTP.
//!
//! Two rules are under test, both properties of the READING rather than of one operation:
//!
//! * a member the model declares a `string` and the body carries as a JSON number or boolean
//!   states the TEXT that scalar was written with, and the request is served from that text —
//!   so the value reaches the handler's lookup, the answer quotes it back, and whatever the
//!   model requires of the value is still required of the coerced text
//!   (`crate::service::body_scalar_text` states the rule; here it is driven through the wire);
//! * a body that does not read into the operation's modelled input at all names no values to
//!   judge, and AppFlow's REST front door refuses it with its own error code and the fixed
//!   sentence "Request can't be parsed" — the same door that refuses a body carrying no value
//!   for a required member.
//!
//! The harness (`call`, `Answer`, the store seeds) is the one `flow_lifecycle` drives the
//! service with, so these cases reach it exactly the way a client does.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::service_state;

use super::flow_lifecycle::{appflow, appflow_with_engine, call, stored_flow};

/// The error code AppFlow's REST front door names for a body it refused, which no shape in
/// this service's model declares (`service_common::front_door::BAD_REQUEST_EXCEPTION`,
/// restated here so the test reads the wire value a client branches on).
const FRONT_DOOR_CODE: &str = "BadRequestException";

/// The sentence that door states for a body it could not read into the operation's modelled
/// input: fixed text with no variable part at all.
const UNREADABLE_REQUEST: &str = "Request can't be parsed";

/// The error shape a lookup miss answers with
/// (`smithy_query(query="operation", operation="CancelFlowExecutions")`: @httpError 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error shape a value outside a declared requirement is refused with
/// (`smithy_query(query="shape", shape="ValidationException")`: @httpError 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `message` a refusal or a modelled failure carries.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or_default()
}

/// RULE: a `string` member the body carries as a JSON number or boolean states the text that
/// scalar was written with, and the request is served from that text.
///
/// Each row is observed where the text is VISIBLE to a client: the operation looks the value
/// up, misses, and names the value it looked for in its own not-found sentence. The rows
/// differ along the JSON type the body carried (each kind of number, both booleans, and the
/// string spelling the same text as the control), along the member carrying it (a flow name,
/// a connector label) and along the operation addressed — the reading belongs to the member's
/// TYPE, so it holds for every operation that takes one.
#[tokio::test]
async fn a_string_member_is_read_from_the_text_of_any_scalar() {
    let router = appflow();
    // (case, the operation's path, the body, the sentence the answer states)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a flow name sent as a whole number",
            "/cancel-flow-executions",
            json!({ "flowName": 7 }),
            "No Flow Definition with flow name found: 7".to_string(),
        ),
        (
            "a flow name sent as a negative whole number",
            "/cancel-flow-executions",
            json!({ "flowName": -7 }),
            "No Flow Definition with flow name found: -7".to_string(),
        ),
        (
            "a flow name sent as a fraction",
            "/cancel-flow-executions",
            json!({ "flowName": 1.5 }),
            "No Flow Definition with flow name found: 1.5".to_string(),
        ),
        (
            "a flow name sent as a large whole number",
            "/cancel-flow-executions",
            json!({ "flowName": 18446744073709551615u64 }),
            "No Flow Definition with flow name found: 18446744073709551615".to_string(),
        ),
        (
            "a flow name sent as the boolean true",
            "/cancel-flow-executions",
            json!({ "flowName": true }),
            "No Flow Definition with flow name found: true".to_string(),
        ),
        (
            "a flow name sent as the boolean false",
            "/cancel-flow-executions",
            json!({ "flowName": false }),
            "No Flow Definition with flow name found: false".to_string(),
        ),
        (
            // The control: the same text sent as a string answers the same sentence.
            "a flow name sent as the string spelling that number",
            "/cancel-flow-executions",
            json!({ "flowName": "7" }),
            "No Flow Definition with flow name found: 7".to_string(),
        ),
        (
            // A member of another operation, whose own requirements the coerced text still
            // satisfies: `FlowName`'s pattern admits two characters or more.
            "a flow name sent as a number to the describe",
            "/describe-flow",
            json!({ "flowName": 77 }),
            "There is no flow with the name 77".to_string(),
        ),
        (
            "a connector label sent as a number",
            "/describe-connector",
            json!({ "connectorType": "CustomConnector", "connectorLabel": 77 }),
            "Connector with label 77 not found.".to_string(),
        ),
        (
            "a connector label sent as a boolean",
            "/describe-connector",
            json!({ "connectorType": "CustomConnector", "connectorLabel": true }),
            "Connector with label true not found.".to_string(),
        ),
    ];

    for (case, path, body, stated) in &rows {
        let answer = call(&router, path, body).await;
        assert_eq!(
            (answer.status, answer.error.as_str(), message(&answer.body)),
            (404, NOT_FOUND, stated.as_str()),
            "case {case:?}: expected 404 {NOT_FOUND} {stated:?}, got {} {:?} {:?}",
            answer.status,
            answer.error,
            answer.body
        );
    }
}

/// RULE: the reading changes WHAT a value is, never what it has to satisfy — a coerced text
/// outside a requirement the model declares is refused exactly as the same text sent as a
/// string would have been, with the value quoted back.
///
/// The rows are a value on each side of the one requirement `ConnectorLabel` declares that
/// text can break (`smithy_query(query="operation", operation="DescribeConnector")`:
/// `@pattern ^[a-zA-Z0-9][\w!@#.-]+$`, which admits two characters or more): a one-character
/// number is refused, and a two-character one reaches the lookup.
#[tokio::test]
async fn a_coerced_value_is_held_to_everything_the_model_requires_of_it() {
    let router = appflow();

    let refused = call(
        &router,
        "/describe-connector",
        &json!({ "connectorType": "CustomConnector", "connectorLabel": 7 }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error.as_str()),
        (400, VALIDATION_EXCEPTION),
        "case {:?}: expected the coerced text to be held to the member's pattern, got {} {:?}",
        "a one-character number as a connector label",
        refused.status,
        refused.body
    );
    assert!(
        message(&refused.body).contains("Value '7'"),
        "case {:?}: expected the refusal to quote the coerced text, got {:?}",
        "a one-character number as a connector label",
        refused.body
    );

    let found = call(
        &router,
        "/describe-connector",
        &json!({ "connectorType": "CustomConnector", "connectorLabel": 77 }),
    )
    .await;
    assert_eq!(
        (found.status, found.error.as_str()),
        (404, NOT_FOUND),
        "case {:?}: expected the coerced text to reach the lookup, got {} {:?}",
        "a two-character number as a connector label",
        found.status,
        found.body
    );
}

/// RULE: the reading reaches every `string` the body carries, at every nesting level — a run
/// id inside the `executionIds` list is read from the scalar that carries it, and the
/// classification reports that text back.
#[tokio::test]
async fn a_string_nested_in_a_body_list_is_read_from_its_scalar() {
    let (router, engine) = appflow_with_engine();
    let flow_name = "scalar-run-ids-flow";
    {
        let state = service_state(&*engine).expect("the AppFlow store is on this engine");
        let mut store = state.lock();
        store
            .flows
            .insert(flow_name.to_string(), stored_flow(flow_name));
    }

    let answer = call(
        &router,
        "/cancel-flow-executions",
        &json!({ "flowName": flow_name, "executionIds": [7, true, "8"] }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error.as_str()),
        (200, ""),
        "expected the cancellation to be served, got {} {:?}",
        answer.status,
        answer.body
    );

    let mut reported: Vec<String> = answer
        .get("invalidExecutions")
        .as_array()
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    reported.sort();
    assert_eq!(
        reported,
        vec!["7".to_string(), "8".to_string(), "true".to_string()],
        "expected each run id to be read as the text its scalar was written with, got {:?}",
        answer.body
    );
}

/// RULE: a body that does not read into the operation's modelled input names no values to
/// judge, so AppFlow's front door refuses it with its own error code and the fixed sentence
/// that states nothing but that the request could not be parsed.
///
/// The rows differ along HOW the body fails to read: a list where the model declares a
/// string, a string / a number / an object where it declares a list, and a member sent as
/// JSON `null`. None of them names a member or a value in the answer.
#[tokio::test]
async fn a_body_that_does_not_read_as_the_input_is_refused_as_unparseable() {
    let router = appflow();
    for (case, body) in [
        (
            "run ids sent as a string",
            json!({ "flowName": "unparseable-flow", "executionIds": "one-run" }),
        ),
        (
            "run ids sent as a number",
            json!({ "flowName": "unparseable-flow", "executionIds": 7 }),
        ),
        (
            "run ids sent as an object",
            json!({ "flowName": "unparseable-flow", "executionIds": { "id": "one-run" } }),
        ),
        (
            "a flow name sent as a list",
            json!({ "flowName": ["unparseable-flow"] }),
        ),
        (
            "a flow name sent as an object",
            json!({ "flowName": { "name": "unparseable-flow" } }),
        ),
        ("a flow name sent as null", json!({ "flowName": null })),
    ] {
        let refused = call(&router, "/cancel-flow-executions", &body).await;
        assert_eq!(
            (
                refused.status,
                refused.error.as_str(),
                message(&refused.body)
            ),
            (400, FRONT_DOOR_CODE, UNREADABLE_REQUEST),
            "case {case:?}: expected 400 {FRONT_DOOR_CODE} {UNREADABLE_REQUEST:?}, got {} {:?} \
             {:?}",
            refused.status,
            refused.error,
            refused.body
        );
    }
}
