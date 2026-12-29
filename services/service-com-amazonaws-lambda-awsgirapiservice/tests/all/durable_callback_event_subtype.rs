// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how a durable execution's history CATEGORISES the operations of its
//! callback plane: `CheckpointDurableExecution`, `SendDurableExecutionCallbackSuccess`,
//! `SendDurableExecutionCallbackFailure` and `GetDurableExecutionHistory`, over real HTTP
//! requests through the router.
//!
//! The rules asserted here, each over a table spanning its class:
//!
//! 1. **An operation the durable programming model's own call opened carries that call's family
//!    as its subtype, and EVERY event of the operation reports it** (`Event$SubType`, "the
//!    subtype of the event, providing additional categorization", a
//!    `smithy_query(query="shape",shape="OperationSubType")` of 1..32 over
//!    `^[a-zA-Z0-9-_]+$`): a wait for a callback is of the `Callback` family, so its
//!    `CallbackStarted` event and whichever terminal event closed it — `CallbackSucceeded`,
//!    `CallbackFailed` or `CallbackTimedOut` — report that subtype under one operation id, which
//!    is what lets a reader group one execution's history by operation without enumerating every
//!    `EventType`. A checkpoint that NAMES a subtype of its own is reported back as named, and an
//!    operation of a type the model names no family subtype for (a step, a wait) reports none.
//! 2. **A callback whose window closed with nothing signalled carries the service's own error for
//!    that class**: `CallbackTimedOutDetails$Error` is the error type naming the family and the
//!    way it ended, with no message wording it, and `Truncated` false.
//!
//! Nothing here sleeps on the emulator's behalf: the close of a callback's window is owed by the
//! CLOCK, so the instant it falls due is moved into the past in the store exactly as
//! `function_lifecycle.rs` moves a function's activation, and the read that follows reports what
//! the clock already owed.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    durable_callbacks, ComAmazonawsLambdaAwsgirapiserviceState,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ROLE,
};

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where the three operations addressed by a `CallbackId` are bound.
const CALLBACKS_URI: &str = "/2025-12-01/durable-execution-callbacks";

/// The handler every function here declares; nothing in this suite invokes one, because every
/// execution is started and checkpointed through the seams the run itself uses.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` the function runs under, in seconds: far longer than
/// anything a row takes, so no row's execution times out.
const EXECUTION_TIMEOUT: u64 = 3_600;

/// The function `Timeout`, in seconds.
const FUNCTION_TIMEOUT: u64 = 60;

/// The window every callback here is opened with, in seconds: long enough that none of them
/// closes on its own, so the one row whose window DOES close closes because the clock was moved
/// past it rather than because the host was slow.
const OPEN_WINDOW: u64 = 600;

/// The `OperationSubType` the programming model names a wait for a callback with, which every
/// event of such an operation reports
/// (`crate::state::durable_steps::CALLBACK_SUB_TYPE`).
const CALLBACK_SUB_TYPE: &str = "Callback";

/// The `ErrorType` a callback whose window closed with nothing signalled carries
/// (`crate::state::durable_callbacks::CALLBACK_TIMED_OUT_ERROR_TYPE`).
const CALLBACK_TIMED_OUT_ERROR_TYPE: &str = "Callback.Timeout";

/// The model's `EventType` values this suite asserts on
/// (`smithy_query(query="shape",shape="EventType")`).
const CALLBACK_STARTED: &str = "CallbackStarted";
/// See [`CALLBACK_STARTED`].
const CALLBACK_SUCCEEDED: &str = "CallbackSucceeded";
/// See [`CALLBACK_STARTED`].
const CALLBACK_FAILED: &str = "CallbackFailed";
/// See [`CALLBACK_STARTED`].
const CALLBACK_TIMED_OUT: &str = "CallbackTimedOut";

/// A durable function with no runnable handler: every execution of it is started and driven
/// through the seams the Lambda runtime drives one through.
async fn create_durable_function(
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
            "Timeout": FUNCTION_TIMEOUT,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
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

/// `GetDurableExecutionHistory` on `arn`, asking for the execution's data. The label is not
/// greedy, so the ARN's slashes are percent-encoded in the path exactly as an SDK encodes them.
async fn history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "{DURABLE_EXECUTIONS_URI}/{}/history?IncludeExecutionData=true",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// The events `GetDurableExecutionHistory` reports for `arn`, in the order it reports them.
async fn events(router: &MultiServiceRouter, arn: &str, case: &str) -> Vec<Value> {
    let read = history(router, arn).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: GetDurableExecutionHistory must answer 200, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()["Events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// `SendDurableExecutionCallbackSuccess` on one callback, carrying `result` as the payload.
async fn send_success(router: &MultiServiceRouter, callback_id: &str, result: &Value) -> Answer {
    send(
        router,
        "POST",
        &format!("{CALLBACKS_URI}/{callback_id}/succeed"),
        "application/octet-stream",
        serde_json::to_vec(result).expect("the result serializes"),
        &[],
    )
    .await
}

/// `SendDurableExecutionCallbackFailure` on one callback, carrying the error object.
async fn send_failure(router: &MultiServiceRouter, callback_id: &str, error: &Value) -> Answer {
    send(
        router,
        "POST",
        &format!("{CALLBACKS_URI}/{callback_id}/fail"),
        "application/json",
        serde_json::to_vec(error).expect("the error serializes"),
        &[],
    )
    .await
}

/// Move the instant every open callback of the execution `execution` closes at INTO THE PAST,
/// which is what the clock owes a window that has run out; the next read of the execution is what
/// applies it.
fn make_window_closed(engine: &Arc<engine::InMemoryEngine>, function: &str, execution: &str) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let held = store
        .functions
        .get_mut(function)
        .and_then(|record| record.durable_executions.get_mut(execution))
        .unwrap_or_else(|| panic!("the store must hold the execution {execution}"));
    let past = SystemTime::now() - Duration::from_secs(1);
    for callback in held.callbacks.values_mut() {
        if callback.timeout_due.is_some() {
            callback.timeout_due = Some(past);
        }
    }
}

/// How the callback of one row is OPENED: by the run's own durable context, or by a checkpoint
/// of the modelled API that names a subtype of its own (or names none).
#[derive(Debug, Clone, Copy)]
enum Opening {
    /// `DurableContext.wait_for_callback`, through the seam the run mints a callback over.
    Run,
    /// `CheckpointDurableExecution`, carrying the `OperationUpdate$SubType` named here.
    Checkpoint(Option<&'static str>),
}

/// How the callback of one row is CLOSED.
#[derive(Debug, Clone, Copy)]
enum Closing {
    /// A client signalled a success.
    Succeeded,
    /// A client signalled a failure.
    Failed,
    /// Nothing was signalled and the window ran out, which is the clock's own close.
    WindowClosed,
}

/// One row: how the callback is opened, how it closes, and what its events must report.
struct Row {
    case: &'static str,
    opening: Opening,
    closing: Closing,
    /// The `Event$SubType` every event of the operation must carry.
    sub_type: &'static str,
    /// The `EventType` of the event that closed it.
    terminal: &'static str,
}

/// The rows, differing along what rule 1 generalises over: who opened the operation, whether the
/// opening named a subtype of its own, and which of the three terminal events closed it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a wait the run's own durable context opened, signalled a success",
            opening: Opening::Run,
            closing: Closing::Succeeded,
            sub_type: CALLBACK_SUB_TYPE,
            terminal: CALLBACK_SUCCEEDED,
        },
        Row {
            case: "a wait the run's own durable context opened, signalled a failure",
            opening: Opening::Run,
            closing: Closing::Failed,
            sub_type: CALLBACK_SUB_TYPE,
            terminal: CALLBACK_FAILED,
        },
        Row {
            case: "a wait whose window closed with nothing signalled",
            opening: Opening::Run,
            closing: Closing::WindowClosed,
            sub_type: CALLBACK_SUB_TYPE,
            terminal: CALLBACK_TIMED_OUT,
        },
        Row {
            case: "a callback a checkpoint opened naming no subtype of its own",
            opening: Opening::Checkpoint(None),
            closing: Closing::Succeeded,
            sub_type: CALLBACK_SUB_TYPE,
            terminal: CALLBACK_SUCCEEDED,
        },
        Row {
            case: "a callback a checkpoint opened under a subtype of its own",
            opening: Opening::Checkpoint(Some("Settlement")),
            closing: Closing::WindowClosed,
            sub_type: "Settlement",
            terminal: CALLBACK_TIMED_OUT,
        },
    ]
}

/// The operation id every row's callback is opened under, and the name beside it.
const OPERATION_ID: &str = "callback-1";
/// See [`OPERATION_ID`].
const OPERATION_NAME: &str = "await-the-signature";

/// RULE 1 and RULE 2: every event of a wait for a callback reports the operation's subtype — the
/// family the programming model's own call names, or the one the checkpoint that opened it named
/// — so one operation's events are selectable by `(SubType, Name)`; and the event that closes a
/// window nothing signalled carries the service's own error for that class.
#[tokio::test]
async fn every_event_of_a_callback_operation_reports_the_operations_subtype() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-callback-subtype";
    create_durable_function(&router, &engine, function).await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let execution = format!("subtyped-{index}");
        let arn = crate::durable_execution_checkpoints::start_execution(
            &engine,
            function,
            &execution,
            b"{}",
        );

        // OPEN the callback, by whichever seam this row opens one over, and keep the id a
        // client signals it by.
        let callback_id = match row.opening {
            Opening::Run => {
                let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
                let minted: Value = serde_json::from_str(&durable_callbacks::answered_for_run(
                    &state,
                    function,
                    &execution,
                    &json!({
                        "action": "START",
                        "id": OPERATION_ID,
                        "name": OPERATION_NAME,
                        "timeoutSeconds": OPEN_WINDOW,
                    })
                    .to_string(),
                ))
                .expect("the seam the run mints a callback over answers a document");
                minted["callbackId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            }
            Opening::Checkpoint(sub_type) => {
                let token = crate::durable_execution_checkpoints::current_token(
                    &engine, function, &execution,
                )
                .expect("a running execution holds a checkpoint token");
                let mut update = json!({
                    "Id": OPERATION_ID,
                    "Name": OPERATION_NAME,
                    "Type": "CALLBACK",
                    "Action": "START",
                    "CallbackOptions": { "TimeoutSeconds": OPEN_WINDOW },
                });
                if let Some(named) = sub_type {
                    update["SubType"] = json!(named);
                }
                let answered = crate::durable_execution_checkpoints::checkpoint(
                    &router,
                    &arn,
                    &json!({ "CheckpointToken": token, "Updates": [update] }),
                )
                .await;
                assert_eq!(
                    answered.status,
                    200,
                    "case {case:?}: a checkpoint opening a callback must answer 200, got {} {}",
                    answered.status,
                    String::from_utf8_lossy(&answered.body)
                );
                // The operation the checkpoint reports back carries the SAME subtype its
                // events do: the categorization is the operation's own fact.
                let operations = answered.json()["NewExecutionState"]["Operations"].clone();
                let reported = operations
                    .as_array()
                    .and_then(|operations| {
                        operations
                            .iter()
                            .find(|operation| operation["Id"].as_str() == Some(OPERATION_ID))
                    })
                    .cloned()
                    .unwrap_or(Value::Null);
                assert_eq!(
                    reported["SubType"].as_str(),
                    Some(row.sub_type),
                    "case {case:?}: expected the operation to be reported under the subtype \
                     {:?}, got {operations}",
                    row.sub_type
                );
                reported["CallbackDetails"]["CallbackId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            }
        };
        assert!(
            !callback_id.is_empty(),
            "case {case:?}: opening a callback must answer the id a client signals it by"
        );

        // CLOSE it, the way this row closes one.
        match row.closing {
            Closing::Succeeded => {
                let sent =
                    send_success(&router, &callback_id, &json!({ "signed": "yes" })).await;
                assert_eq!(
                    sent.status,
                    200,
                    "case {case:?}: a success inside the window is accepted, got {} {}",
                    sent.status,
                    String::from_utf8_lossy(&sent.body)
                );
            }
            Closing::Failed => {
                let sent = send_failure(
                    &router,
                    &callback_id,
                    &json!({
                        "ErrorType": "PaymentDeclined",
                        "ErrorMessage": "the card issuer declined the charge",
                    }),
                )
                .await;
                assert_eq!(
                    sent.status,
                    200,
                    "case {case:?}: a failure inside the window is accepted, got {} {}",
                    sent.status,
                    String::from_utf8_lossy(&sent.body)
                );
            }
            // Nothing is signalled: the window's own close is what the clock owes, so the
            // instant it closes at is moved into the past and the read that follows applies it.
            Closing::WindowClosed => make_window_closed(&engine, function, &execution),
        }

        // The events of ONE operation, selected the way a reader of a history selects them:
        // by the subtype the operation carries, beside the name it was opened under.
        let recorded = events(&router, &arn, case).await;
        let of_operation: Vec<&Value> = recorded
            .iter()
            .filter(|event| {
                event["SubType"].as_str() == Some(row.sub_type)
                    && event["Name"].as_str() == Some(OPERATION_NAME)
            })
            .collect();
        let types: Vec<&str> = of_operation
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            types,
            vec![CALLBACK_STARTED, row.terminal],
            "case {case:?}: expected the two events of the operation under the subtype {:?}, \
             got {recorded:?}",
            row.sub_type
        );
        // Both of them are the SAME operation, so they carry one operation id.
        let ids: Vec<&str> = of_operation
            .iter()
            .filter_map(|event| event["Id"].as_str())
            .collect();
        assert_eq!(
            ids,
            vec![OPERATION_ID, OPERATION_ID],
            "case {case:?}: the events of one operation carry one id, got {recorded:?}"
        );
        // ...and no event of this execution carries any OTHER subtype, so nothing of a family
        // the model names none for is categorized as one.
        let other: Vec<&Value> = recorded
            .iter()
            .filter(|event| {
                event["SubType"]
                    .as_str()
                    .is_some_and(|named| named != row.sub_type)
            })
            .collect();
        assert!(
            other.is_empty(),
            "case {case:?}: expected no event under another subtype, got {other:?}"
        );

        // RULE 2: the window that closed carries the service's own error for that class.
        if matches!(row.closing, Closing::WindowClosed) {
            let closed = of_operation
                .iter()
                .find(|event| event["EventType"].as_str() == Some(CALLBACK_TIMED_OUT))
                .cloned()
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                closed["CallbackTimedOutDetails"]["Error"],
                json!({
                    "Payload": { "ErrorType": CALLBACK_TIMED_OUT_ERROR_TYPE },
                    "Truncated": false,
                }),
                "case {case:?}: expected the error a closed window carries, got {closed}"
            );
        }
    }
}

/// RULE 1, the other side of it: an operation of a type the programming model names no family
/// subtype for reports none, so the categorization stays the operation's own fact rather than
/// something every event acquires.
///
/// The rows differ along the operation type the checkpoint carries and the action taken on it.
#[tokio::test]
async fn an_operation_the_model_names_no_subtype_for_reports_none() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-no-subtype";
    create_durable_function(&router, &engine, function).await;
    let execution = "unsubtyped";
    let arn =
        crate::durable_execution_checkpoints::start_execution(&engine, function, execution, b"{}");

    // (case, the update the checkpoint carries, the `EventType` it records)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a step that started",
            json!({ "Id": "step-1", "Name": "charge", "Type": "STEP", "Action": "START" }),
            "StepStarted",
        ),
        (
            "a step that succeeded",
            json!({
                "Id": "step-1",
                "Name": "charge",
                "Type": "STEP",
                "Action": "SUCCEED",
                "Payload": "{\"charged\":true}",
            }),
            "StepSucceeded",
        ),
        (
            "a wait that started",
            json!({
                "Id": "wait-1",
                "Name": "settle",
                "Type": "WAIT",
                "Action": "START",
                "WaitOptions": { "WaitSeconds": 1 },
            }),
            "WaitStarted",
        ),
        (
            "a context that started",
            json!({ "Id": "ctx-1", "Name": "inner", "Type": "CONTEXT", "Action": "START" }),
            "ContextStarted",
        ),
    ];

    for (case, update, event_type) in &rows {
        let token = crate::durable_execution_checkpoints::current_token(&engine, function, execution)
            .expect("a running execution holds a checkpoint token");
        let answered = crate::durable_execution_checkpoints::checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": token, "Updates": [update] }),
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: a checkpoint of a running execution must answer 200, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        let recorded = events(&router, &arn, case).await;
        let event = recorded
            .iter()
            .find(|event| event["EventType"].as_str() == Some(*event_type))
            .cloned()
            .unwrap_or(Value::Null);
        assert!(
            !event.is_null(),
            "case {case:?}: expected the {event_type} event the checkpoint records, got \
             {recorded:?}"
        );
        assert!(
            event["SubType"].is_null(),
            "case {case:?}: expected the event to report no subtype, got {event}"
        );
    }
}
