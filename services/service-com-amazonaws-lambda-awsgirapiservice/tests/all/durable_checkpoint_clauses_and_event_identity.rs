// SPDX-License-Identifier: CC0-1.0

//! How `CheckpointDurableExecution` STATES a broken constraint of its own input, and WHAT a
//! history event reports about the operation it belongs to.
//!
//! Two rules are under test, each a property of the whole durable-checkpoint plane rather than
//! of one call:
//!
//! 1. the clauses about ONE member are stated in the order this service's validator evaluates
//!    that member's requirements — for the shape a `CheckpointToken` targets the `@pattern`
//!    EXPRESSION before the `@length` bound — and a clause about an ENUMERATED member lists the
//!    value set the SERVICE publishes for that type, which for `OperationType` holds a value the
//!    on-disk model does not declare and lists them in the service's own order;
//! 2. the NAME, the PARENT and the SUBTYPE a history event reports are facts about the
//!    OPERATION rather than about one event of it, so every event of one operation reports the
//!    ones that operation was recorded with — an update that restates none of them changes none
//!    of them.
//!
//! Both drive the real operations over HTTP and assert on the wire answer, so a clause or an
//! event member assembled anywhere but from the request and the stored execution fails here.

use std::io::Write as _;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{checkpoint, current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, zip_file, Answer, ROLE,
};

/// The module every package below holds its handler in, and the handler it names.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` the function here runs under, in seconds: far longer
/// than anything a row needs, so no row's execution times out while it is driven.
const EXECUTION_TIMEOUT: u64 = 3_600;

/// The error code AWS answers a broken input constraint with on this service's protocol.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A .zip deployment package holding a handler that returns its event: no row RUNS the
/// function, so the code only has to be a package this service accepts.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(b"def lambda_handler(event, context):\n    return event\n")
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A durable function named `name`, brought to the state an execution of it needs.
async fn given_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package()) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `GetDurableExecutionHistory` on `arn`. The label is not greedy, so the ARN's slashes are
/// percent-encoded in the path exactly as an SDK encodes them.
async fn history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// The `message` a refusal carries, under either casing the JSON envelope uses.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// The envelope AWS states `clauses` in: the count, then one clause per broken requirement.
fn envelope(clauses: &[String]) -> String {
    let detected = if clauses.len() == 1 {
        "1 validation error detected".to_string()
    } else {
        format!("{} validation errors detected", clauses.len())
    };
    format!("{detected}: {}", clauses.join("; "))
}

/// One clause: the value the request carried, the member it carried it in, and the requirement
/// that value broke.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The `@pattern` requirement quoting `expression`, as every clause of this service quotes one:
/// the model's text without the whole-value anchor pair.
fn grammar(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The enum requirement listing `values`, in the order the clause lists them.
fn enum_set(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// One row of the refusal table: how a failing assertion names it, the checkpoint request it
/// sends, and the whole message the refusal must carry.
struct RefusalCase {
    case: &'static str,
    body: Value,
    message: String,
}

/// RULE 1: the clauses about one member are stated in the order this service's validator
/// evaluates that member's requirements — the `CheckpointToken` shape's EXPRESSION before its
/// `@length` bound — and an enum clause lists the value set this service publishes for the
/// type, which for `OperationType` is a set the on-disk model does not declare in full, listed
/// in the service's own order.
///
/// The rows differ along what the rule generalises over: how many of one member's requirements
/// the value broke (both at once, one alone), WHICH member carried the value (the token at the
/// top level of the input, an update's `Type` and its `Action` nested inside the `Updates`
/// list), which position in that list the offending update sits at, and which enumerated type
/// the clause lists — the one whose published set this service restates and one it does not.
#[tokio::test]
async fn a_checkpoints_clauses_are_stated_in_the_order_its_requirements_are_evaluated() {
    // The constraints the members under test declare
    // (`smithy_query(query="shape", shape="CheckpointToken,OperationType,OperationAction")`):
    // `CheckpointToken` is `@length(min: 1, max: 2048)` with this expression, `OperationType`
    // declares the six values below and `OperationAction` these five.
    const TOKEN_PATTERN: &str = "[A-Za-z0-9+/]+={0,2}";
    const TOKEN_MINIMUM: &str = "Member must have length greater than or equal to 1";
    // The value set this service PUBLISHES for `OperationType`, which carries `DISTRIBUTED_MAP`
    // beside the six the model declares and lists them in this order
    // (`crate::service`'s published-value-set table states the source).
    const PUBLISHED_OPERATION_TYPES: &[&str] = &[
        "DISTRIBUTED_MAP",
        "CALLBACK",
        "STEP",
        "CONTEXT",
        "WAIT",
        "CHAINED_INVOKE",
        "EXECUTION",
    ];
    // …and `OperationAction`, which this service states in the order a recorded refusal of a
    // value outside it lists (`crate::service`'s reported-enum-order table states the source),
    // which is not the order the model declares.
    const STATED_ACTIONS: &[&str] = &["SUCCEED", "START", "RETRY", "CANCEL", "FAIL"];

    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-checkpoint-clauses";
    given_durable_function(&router, &engine, function).await;
    let arn = start_execution(&engine, function, "clauses", b"{}");
    let token = current_token(&engine, function, "clauses")
        .expect("a running execution holds a checkpoint token");

    let rows = [
        RefusalCase {
            case: "an empty token, outside its expression and under its minimum at once",
            body: json!({ "CheckpointToken": "", "Updates": [] }),
            message: envelope(&[
                clause("", "checkpointToken", &grammar(TOKEN_PATTERN)),
                clause("", "checkpointToken", TOKEN_MINIMUM),
            ]),
        },
        RefusalCase {
            case: "a token outside its expression alone",
            body: json!({ "CheckpointToken": "not a token!", "Updates": [] }),
            message: envelope(&[clause(
                "not a token!",
                "checkpointToken",
                &grammar(TOKEN_PATTERN),
            )]),
        },
        RefusalCase {
            case: "an update whose Type is outside the published value set",
            body: json!({
                "CheckpointToken": token,
                "Updates": [{ "Id": "timer-1", "Type": "TIMER", "Action": "START" }],
            }),
            message: envelope(&[clause(
                "TIMER",
                "updates.1.member.type",
                &enum_set(PUBLISHED_OPERATION_TYPES),
            )]),
        },
        RefusalCase {
            case: "the SECOND update's Type, in the case the enum does not admit",
            body: json!({
                "CheckpointToken": token,
                "Updates": [
                    { "Id": "step-1", "Type": "STEP", "Action": "START" },
                    { "Id": "step-2", "Type": "step", "Action": "START" },
                ],
            }),
            message: envelope(&[clause(
                "step",
                "updates.2.member.type",
                &enum_set(PUBLISHED_OPERATION_TYPES),
            )]),
        },
        RefusalCase {
            case: "an update whose Action is outside its own value set",
            body: json!({
                "CheckpointToken": token,
                "Updates": [{ "Id": "step-1", "Type": "STEP", "Action": "PAUSE" }],
            }),
            message: envelope(&[clause(
                "PAUSE",
                "updates.1.member.action",
                &enum_set(STATED_ACTIONS),
            )]),
        },
    ];

    for row in &rows {
        let refused = checkpoint(&router, &arn, &row.body).await;
        assert_eq!(
            (
                refused.status,
                refused
                    .string("__type")
                    .or_else(|| refused.string("code"))
                    .unwrap_or_default(),
                message(&refused),
            ),
            (400, VALIDATION_EXCEPTION.to_string(), row.message.clone()),
            "case {:?}: expected 400 {VALIDATION_EXCEPTION} {:?}, got {} {}",
            row.case,
            row.message,
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
    }

    // …and nothing a refused checkpoint carried was recorded: the history still holds only the
    // event the start appended.
    let events = history(&router, &arn).await;
    let types: Vec<String> = events
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["EventType"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        types,
        vec!["ExecutionStarted".to_string()],
        "case {:?}: a refused checkpoint records nothing, got {}",
        "the history after every refusal",
        String::from_utf8_lossy(&events.body)
    );
}

/// `GetDurableExecutionState` on `arn`, presented with the token `token` a holder of the
/// execution's current checkpoint state reads it with.
async fn execution_state(router: &MultiServiceRouter, arn: &str, token: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/state?CheckpointToken={}",
            arn.replace('/', "%2F"),
            token.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D")
        ),
        &Value::Null,
    )
    .await
}

/// `GetDurableExecution` on `arn`.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// Apply `updates` to `arn` as one checkpoint carrying `token`, and answer the token the next
/// checkpoint must carry.
async fn applied(
    router: &MultiServiceRouter,
    arn: &str,
    token: &str,
    updates: Value,
) -> String {
    let answered = checkpoint(
        router,
        arn,
        &json!({ "CheckpointToken": token, "Updates": updates }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "the checkpoint {updates} must be applied, got {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    answered
        .string("CheckpointToken")
        .expect("a checkpoint of a running execution answers the next token")
}

/// RULE: an execution's operations and its own outcome are read back as the checkpoints
/// RECORDED them — the status each operation reached, the payload a terminal `EXECUTION`
/// update carried as `Result`, and the error one carried as `Error` — so the holder of a live
/// token reads the state the service now holds rather than nothing.
///
/// The rows differ along what the rule generalises over: which operation the updates moved (a
/// wait, a step), which action moved it (started, cancelled, failed), and which outcome the
/// execution itself was settled on (succeeded carrying a payload, failed carrying an error).
#[tokio::test]
async fn an_executions_operations_and_outcome_read_back_as_the_checkpoints_recorded_them() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-state-readback";
    given_durable_function(&router, &engine, function).await;

    // (case, the terminal update of the EXECUTION itself, what the read must then report)
    struct OutcomeRow {
        case: &'static str,
        settling: Value,
        status: &'static str,
        result: Option<&'static str>,
        error: Option<Value>,
    }
    let rows = [
        OutcomeRow {
            case: "an execution settled on the payload its checkpoint carried",
            settling: json!({
                "Id": "execution",
                "Type": "EXECUTION",
                "Action": "SUCCEED",
                "Payload": "{\"order\":\"ord-1\",\"hold\":\"CANCELLED\"}",
            }),
            status: "SUCCEEDED",
            result: Some("{\"order\":\"ord-1\",\"hold\":\"CANCELLED\"}"),
            error: None,
        },
        OutcomeRow {
            case: "an execution settled on the error its checkpoint carried",
            settling: json!({
                "Id": "execution",
                "Type": "EXECUTION",
                "Action": "FAIL",
                "Error": { "ErrorType": "CallableRuntimeError", "ErrorMessage": "the step failed" },
            }),
            status: "FAILED",
            result: None,
            error: Some(json!({
                "ErrorType": "CallableRuntimeError",
                "ErrorMessage": "the step failed",
            })),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let execution = format!("readback-{index}");
        let arn = start_execution(&engine, function, &execution, b"{}");
        let mut token = current_token(&engine, function, &execution)
            .expect("a running execution holds a checkpoint token");

        // One step that FAILED and one wait that was STARTED and then CANCELLED, each applied
        // by its own checkpoint, with the state read between them.
        token = applied(
            &router,
            &arn,
            &token,
            json!([
                { "Id": "step-1", "Type": "STEP", "Action": "START", "Name": "charge" },
                { "Id": "step-1", "Type": "STEP", "Action": "FAIL",
                  "Error": { "ErrorType": "Boom", "ErrorMessage": "declined" } },
            ]),
        )
        .await;
        token = applied(
            &router,
            &arn,
            &token,
            json!([{ "Id": "hold-1", "Type": "WAIT", "Action": "START",
                     "WaitOptions": { "WaitSeconds": 60 } }]),
        )
        .await;

        // The holder of the live token reads the operations the checkpoints recorded.
        let started = execution_state(&router, &arn, &token).await;
        let statuses = |answer: &Answer| -> Vec<(String, String)> {
            answer
                .json()
                .get("Operations")
                .and_then(Value::as_array)
                .map(|operations| {
                    operations
                        .iter()
                        .filter_map(|operation| {
                            Some((
                                operation["Id"].as_str()?.to_string(),
                                operation["Status"].as_str()?.to_string(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let reported = statuses(&started);
        assert!(
            reported.contains(&("step-1".to_string(), "FAILED".to_string()))
                && reported.contains(&("hold-1".to_string(), "STARTED".to_string())),
            "case {:?}: expected the failed step and the started wait, got {}",
            row.case,
            String::from_utf8_lossy(&started.body)
        );

        token = applied(
            &router,
            &arn,
            &token,
            json!([{ "Id": "hold-1", "Type": "WAIT", "Action": "CANCEL" }]),
        )
        .await;
        let cancelled = execution_state(&router, &arn, &token).await;
        let reported = statuses(&cancelled);
        assert!(
            reported.contains(&("hold-1".to_string(), "CANCELLED".to_string())),
            "case {:?}: expected the cancelled wait, got {}",
            row.case,
            String::from_utf8_lossy(&cancelled.body)
        );

        // …and the execution's own outcome is the one its terminal update carried.
        let settled = checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": token, "Updates": [row.settling.clone()] }),
        )
        .await;
        assert_eq!(
            settled.status,
            200,
            "case {:?}: the settling checkpoint must be applied, got {} {}",
            row.case,
            settled.status,
            String::from_utf8_lossy(&settled.body)
        );
        let read = get_execution(&router, &arn).await;
        let body = read.json();
        assert_eq!(
            (
                body["Status"].as_str(),
                body.get("Result").and_then(Value::as_str),
                body.get("Error").cloned(),
            ),
            (Some(row.status), row.result, row.error.clone()),
            "case {:?}: expected the outcome the checkpoint recorded, got {body}",
            row.case
        );
    }
}

/// One row of the operation-identity table: the operation's type, the actions that open and
/// then close it, and the options its START needs.
struct IdentityCase {
    case: &'static str,
    operation: &'static str,
    /// The action that OPENS the operation, which is where its identity is stated.
    opened: &'static str,
    /// The action taken on it afterwards, whose update restates none of that identity.
    closed: &'static str,
    /// What the closing update carries beside the identity it omits.
    carried: Value,
    /// The further members the START needs for the history to take the event at all.
    options: Value,
    /// The `EventType` of the two events, in order.
    events: (&'static str, &'static str),
}

/// RULE 2: `Event$Name`, `Event$ParentId` and `Event$SubType` report the operation's own name,
/// the context it runs inside and its categorization — facts about the OPERATION rather than
/// about one event of it — so every event of one operation reports the ones it was recorded
/// with, and an update that restates none of them changes none of them.
///
/// The rows differ along what the rule generalises over: which TYPE of operation the events
/// belong to (a step, a wait, a context, a chained invocation), which action closed it
/// (succeeded, failed, cancelled) and which details member the closing event therefore carries.
#[tokio::test]
async fn every_event_of_one_operation_reports_the_identity_that_operation_was_recorded_with() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-event-identity";
    given_durable_function(&router, &engine, function).await;

    let rows = [
        IdentityCase {
            case: "a step that succeeded",
            operation: "STEP",
            opened: "START",
            closed: "SUCCEED",
            carried: json!({ "Payload": "{\"charged\":true}" }),
            options: json!({}),
            events: ("StepStarted", "StepSucceeded"),
        },
        IdentityCase {
            case: "a step that failed",
            operation: "STEP",
            opened: "START",
            closed: "FAIL",
            carried: json!({ "Error": { "ErrorType": "Boom", "ErrorMessage": "declined" } }),
            options: json!({}),
            events: ("StepStarted", "StepFailed"),
        },
        IdentityCase {
            case: "a wait that was cancelled",
            operation: "WAIT",
            opened: "START",
            closed: "CANCEL",
            carried: json!({}),
            options: json!({ "WaitOptions": { "WaitSeconds": 60 } }),
            events: ("WaitStarted", "WaitCancelled"),
        },
        IdentityCase {
            case: "a context that succeeded",
            operation: "CONTEXT",
            opened: "START",
            closed: "SUCCEED",
            carried: json!({ "Payload": "{\"child\":1}" }),
            options: json!({}),
            events: ("ContextStarted", "ContextSucceeded"),
        },
        IdentityCase {
            case: "a chained invocation that succeeded",
            operation: "CHAINED_INVOKE",
            opened: "START",
            closed: "SUCCEED",
            carried: json!({ "Payload": "{\"answered\":true}" }),
            options: json!({ "ChainedInvokeOptions": { "FunctionName": "the-child" } }),
            events: ("ChainedInvokeStarted", "ChainedInvokeSucceeded"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let execution = format!("identity-{index}");
        let arn = start_execution(&engine, function, &execution, b"{}");
        let token = current_token(&engine, function, &execution)
            .expect("a running execution holds a checkpoint token");
        // The identity the operation is OPENED with, stated once.
        let identity = (
            format!("the-{}-operation", row.operation.to_lowercase()),
            format!("parent-{index}"),
            format!("family-{index}"),
        );
        let mut opening = json!({
            "Id": "operation-1",
            "Type": row.operation,
            "Action": row.opened,
            "Name": identity.0,
            "ParentId": identity.1,
            "SubType": identity.2,
        });
        for (member, value) in row.options.as_object().into_iter().flatten() {
            opening[member] = value.clone();
        }
        let opened = checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": token, "Updates": [opening] }),
        )
        .await;
        assert_eq!(
            opened.status,
            200,
            "case {:?}: the opening checkpoint must be applied, got {} {}",
            row.case,
            opened.status,
            String::from_utf8_lossy(&opened.body)
        );
        let next = opened
            .string("CheckpointToken")
            .unwrap_or_else(|| panic!("case {:?}: a checkpoint answers the next token", row.case));

        // …and the update that CLOSES it restates none of that identity.
        let mut closing = json!({
            "Id": "operation-1",
            "Type": row.operation,
            "Action": row.closed,
        });
        for (member, value) in row.carried.as_object().into_iter().flatten() {
            closing[member] = value.clone();
        }
        let closed = checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": next, "Updates": [closing] }),
        )
        .await;
        assert_eq!(
            closed.status,
            200,
            "case {:?}: the closing checkpoint must be applied, got {} {}",
            row.case,
            closed.status,
            String::from_utf8_lossy(&closed.body)
        );

        let events = history(&router, &arn).await;
        let recorded: Vec<Value> = events
            .json()
            .get("Events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let about: Vec<&Value> = recorded
            .iter()
            .filter(|event| event["Id"].as_str() == Some("operation-1"))
            .collect();
        let types: Vec<&str> = about
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            types,
            vec![row.events.0, row.events.1],
            "case {:?}: expected both events of the operation, got {}",
            row.case,
            String::from_utf8_lossy(&events.body)
        );
        let stated: Vec<(Option<&str>, Option<&str>, Option<&str>)> = about
            .iter()
            .map(|event| {
                (
                    event["Name"].as_str(),
                    event["ParentId"].as_str(),
                    event["SubType"].as_str(),
                )
            })
            .collect();
        let expected = vec![
            (
                Some(identity.0.as_str()),
                Some(identity.1.as_str()),
                Some(identity.2.as_str()),
            );
            2
        ];
        assert_eq!(
            stated, expected,
            "case {:?}: every event of one operation reports the identity it was recorded \
             with, expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}
