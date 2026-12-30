// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a PAUSE does to an open CALLBACK of a durable execution:
//! `PauseDurableExecution`, `SendDurableExecutionCallbackSuccess`,
//! `SendDurableExecutionCallbackFailure`, `ResumeDurableExecution` and
//! `GetDurableExecutionHistory` over real HTTP requests through the router, with the seam the
//! RUN reads a callback it waits on over (`state::DurableStepJournal::callback`).
//!
//! The RULE asserted over the table below: "while an execution is paused, Lambda doesn't invoke
//! your function, but pending operations such as waits and callbacks continue to complete"
//! (`PauseDurableExecution`), and a paused execution is one that has NOT ended — so a pause
//! neither closes nor completes an open callback: a client's signal is ACCEPTED while the
//! execution is paused and recorded on its history where it happened, and what the pause holds
//! back is the HANDLER it would be delivered to, which is handed what arrived only once the
//! execution is running again. Only an execution that has ENDED closes its callbacks, which is
//! the modelled `CallbackTimeoutException` ("the callback ID token has either expired or the
//! callback associated with the token has already been closed").
//!
//! The rows differ along what the rule generalises over: which signal a client sends (a success
//! carrying a result, a success carrying none, and a failure carrying an error) and whether the
//! execution was paused when it arrived — and the suite closes on the other side of the rule:
//! the same signal against an execution a caller STOPPED is refused.
//!
//! Nothing here sleeps: the pause and the resume are each owed by the CLOCK, so their due
//! instants are moved into the past in the store exactly as `function_lifecycle.rs` moves a
//! function's activation.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    durable_callbacks, ComAmazonawsLambdaAwsgirapiserviceState, DurableStepJournal,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::start_execution;
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ROLE,
};

/// Where the durable-execution operations are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where the callback operations are bound
/// (`/2025-12-01/durable-execution-callbacks/{CallbackId}`).
const CALLBACKS_URI: &str = "/2025-12-01/durable-execution-callbacks";

/// The `ExecutionStatus` values this suite asserts on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const RUNNING: &str = "RUNNING";
const PAUSED: &str = "PAUSED";
const STOPPED: &str = "STOPPED";

/// The model's `EventType` values this suite asserts on
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_CALLBACK_STARTED: &str = "CallbackStarted";
const EVENT_CALLBACK_SUCCEEDED: &str = "CallbackSucceeded";
const EVENT_CALLBACK_FAILED: &str = "CallbackFailed";

/// The states a reading of a callback reports it in, as the runtime's own durable SDK reads them
/// off the answer (`state::durable_callbacks`).
const STATE_WAITING: &str = "WAITING";
const STATE_SUCCEEDED: &str = "SUCCEEDED";
const STATE_FAILED: &str = "FAILED";

/// The operation id every row's callback belongs to.
const OPERATION_ID: &str = "await-the-charge";

/// A durable function to hold the executions, brought to the state a start needs. Its package
/// never runs here: every row drives the two seams a callback is reached over — a client's own
/// signal, and the reading the run takes — so what the rows differ along is the signal and the
/// execution's status, and nothing about a handler.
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
            "Runtime": "python3.13",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 60,
            "DurableConfig": { "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(512)) },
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

/// A `DurableExecutionArn` in a path label that is not greedy: its slashes are percent-encoded
/// exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// One of the lifecycle moves, asked of the execution `arn` addresses.
async fn lifecycle_call(router: &MultiServiceRouter, arn: &str, operation: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/{operation}", in_path(arn)),
        &json!({}),
    )
    .await
}

/// `GetDurableExecution` on `arn`.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// The `EventType` of every event the history of `arn` reports, in order.
async fn event_types(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
    let answered = json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/history", in_path(arn)),
        &Value::Null,
    )
    .await;
    answered
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["EventType"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Move the instant every accepted pause falls due into the past, so the move the clock owes is
/// observed without waiting for it.
fn make_pause_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.paused_due.is_some() {
                execution.lifecycle.paused_due = Some(past);
            }
        }
    }
}

/// Move the instant every accepted resume falls due into the past; see [`make_pause_due`].
fn make_resume_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.running_due.is_some() {
                execution.lifecycle.running_due = Some(past);
            }
        }
    }
}

/// MINT the callback the run of the execution `name` of `function` waits on, exactly as that
/// run's own `wait_for_callback` mints one, and answer the id a client signals it by.
fn open_callback(engine: &Arc<engine::InMemoryEngine>, function: &str, name: &str) -> String {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let execution = store
        .functions
        .get_mut(function)
        .and_then(|record| record.durable_executions.get_mut(name))
        .unwrap_or_else(|| panic!("the store must hold the execution {name} of {function}"));
    durable_callbacks::open_callback(
        execution,
        function,
        name,
        &durable_callbacks::CallbackOpening {
            operation_id: OPERATION_ID.to_string(),
            // Generous windows: no row here is about a window closing.
            timeout_seconds: Some(600),
            heartbeat_timeout_seconds: Some(600),
            ..durable_callbacks::CallbackOpening::default()
        },
        SystemTime::now(),
    )
    .expect("minting the callback the run waits on must answer its id")
}

/// What the RUN of the execution `name` of `function` is told about the callback `callback_id`,
/// read over the one seam a run reads a callback it waits on over.
fn run_reads_callback(
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    name: &str,
    callback_id: &str,
) -> Value {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let journal = DurableStepJournal::new(&state, function, name);
    let answered = journal.callback(&json!({ "action": "POLL", "callbackId": callback_id }).to_string());
    serde_json::from_str(&answered).unwrap_or_else(|error| {
        panic!("the reading of a callback must answer a document, got {error}: {answered}")
    })
}

/// Send one signal to the callback `callback_id`, as a client holding nothing but that id does.
async fn signal(router: &MultiServiceRouter, callback_id: &str, row: &CallbackRow) -> Answer {
    send(
        router,
        "POST",
        &format!("{CALLBACKS_URI}/{callback_id}/{}", row.path),
        "application/json",
        row.sent.clone().into_bytes(),
        &[],
    )
    .await
}

/// One row: the signal a client sends, and what the execution's history and the run's own reading
/// must report once it has been accepted.
struct CallbackRow {
    case: &'static str,
    /// Whether the accepted pause has taken effect when the signal arrives.
    paused: bool,
    /// The last path segment the signal is bound to (`succeed` or `fail`).
    path: &'static str,
    /// The body the client sends: the `Result` of a success, or the `Error` of a failure.
    sent: String,
    /// The `EventType` the accepted signal must append.
    event: &'static str,
    /// The state the run must be told the callback is in once the execution is running again.
    state: &'static str,
    /// The `result` that reading must carry, where the signal carried one.
    result: Option<&'static str>,
}

/// The rows: the three signals that CLOSE a callback, sent while the execution is paused, and one
/// sent while the pause a caller asked for has not taken effect yet.
fn callback_rows() -> Vec<CallbackRow> {
    vec![
        CallbackRow {
            case: "a success carrying a result, sent while the execution is paused",
            paused: true,
            path: "succeed",
            sent: json!({ "charged": 1_250 }).to_string(),
            event: EVENT_CALLBACK_SUCCEEDED,
            state: STATE_SUCCEEDED,
            result: Some(r#"{"charged":1250}"#),
        },
        CallbackRow {
            case: "a success carrying no result at all, sent while the execution is paused",
            paused: true,
            path: "succeed",
            sent: String::new(),
            event: EVENT_CALLBACK_SUCCEEDED,
            state: STATE_SUCCEEDED,
            result: None,
        },
        CallbackRow {
            case: "a failure carrying an error, sent while the execution is paused",
            paused: true,
            path: "fail",
            sent: json!({
                "ErrorType": "PaymentDeclined",
                "ErrorMessage": "the card issuer declined the charge",
            })
            .to_string(),
            event: EVENT_CALLBACK_FAILED,
            state: STATE_FAILED,
            result: None,
        },
        CallbackRow {
            case: "a success sent while the accepted pause has not taken effect",
            paused: false,
            path: "succeed",
            sent: json!({ "charged": 99 }).to_string(),
            event: EVENT_CALLBACK_SUCCEEDED,
            state: STATE_SUCCEEDED,
            result: Some(r#"{"charged":99}"#),
        },
    ]
}

/// RULE: a pause neither closes nor completes an open callback — a client's signal is accepted
/// and recorded while the execution is paused, and the run waiting on it is handed what arrived
/// only once the execution is running again.
#[tokio::test]
async fn a_pause_holds_an_open_callback_until_the_resume() {
    for (index, row) in callback_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-paused-callback";
        create_durable_function(&router, &engine, function).await;
        let name = format!("awaiting-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");
        let callback_id = open_callback(&engine, function, &name);
        assert!(
            event_types(&router, &arn)
                .await
                .iter()
                .any(|event| event == EVENT_CALLBACK_STARTED),
            "case {:?}: the callback the run waits on must be recorded as started",
            row.case
        );

        let paused = lifecycle_call(&router, &arn, "pause").await;
        assert_eq!(
            paused.status,
            202,
            "case {:?}: the pause must be accepted, got {} {}",
            row.case,
            paused.status,
            String::from_utf8_lossy(&paused.body)
        );
        if row.paused {
            make_pause_due(&engine);
        }
        let expected_status = if row.paused { PAUSED } else { RUNNING };
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            (read.status, read.string("Status")),
            (200, Some(expected_status.to_string())),
            "case {:?}: the execution must be {expected_status} when the signal arrives, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        // The client's signal is ACCEPTED: a paused execution's callbacks are not closed by the
        // pause, so nothing here is the modelled `CallbackTimeoutException`.
        let signalled = signal(&router, &callback_id, row).await;
        assert_eq!(
            signalled.status,
            200,
            "case {:?}: the signal must be accepted, got {} {}",
            row.case,
            signalled.status,
            String::from_utf8_lossy(&signalled.body)
        );
        // …and it is RECORDED where it happened: a pending operation completes on a paused
        // execution, whose history is not closed.
        let recorded = event_types(&router, &arn).await;
        assert!(
            recorded.iter().any(|event| event == row.event),
            "case {:?}: expected the history to carry {}, got {recorded:?}",
            row.case,
            row.event
        );

        // What the pause holds back is the RUN: while the execution is paused the handler
        // waiting on the callback is told it is still waiting, whatever has been signalled.
        let while_paused = run_reads_callback(&engine, function, &name, &callback_id);
        let expected_while_paused = if row.paused {
            STATE_WAITING
        } else {
            row.state
        };
        assert_eq!(
            while_paused["state"].as_str(),
            Some(expected_while_paused),
            "case {:?}: expected the run to be told {expected_while_paused}, got {while_paused}",
            row.case
        );

        // …and the resume is what hands the run what arrived.
        let resumed = lifecycle_call(&router, &arn, "resume").await;
        assert_eq!(
            resumed.status,
            202,
            "case {:?}: the resume must be accepted, got {} {}",
            row.case,
            resumed.status,
            String::from_utf8_lossy(&resumed.body)
        );
        make_pause_due(&engine);
        make_resume_due(&engine);
        let delivered = run_reads_callback(&engine, function, &name, &callback_id);
        assert_eq!(
            (
                delivered["state"].as_str(),
                delivered["result"].as_str().map(str::to_string),
            ),
            (Some(row.state), row.result.map(str::to_string)),
            "case {:?}: expected the resumed run to be handed the signal, got {delivered}",
            row.case
        );
    }
}

/// RULE (the other side): an execution that has ENDED closes its callbacks, so a signal reaching
/// one is the modelled `CallbackTimeoutException` — what a pause never does.
#[tokio::test]
async fn a_stopped_executions_callback_is_closed_to_every_signal() {
    let case = "a success sent to the callback of a stopped execution";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-stopped-callback";
    create_durable_function(&router, &engine, function).await;
    let name = "awaiting-the-stop";
    let arn = start_execution(&engine, function, name, b"{}");
    let callback_id = open_callback(&engine, function, name);

    let stopped = lifecycle_call(&router, &arn, "stop").await;
    assert_eq!(
        stopped.status,
        200,
        "case {case:?}: the stop must be accepted, got {} {}",
        stopped.status,
        String::from_utf8_lossy(&stopped.body)
    );
    let read = get_execution(&router, &arn).await;
    assert_eq!(
        read.string("Status"),
        Some(STOPPED.to_string()),
        "case {case:?}: the execution must be {STOPPED}, got {}",
        String::from_utf8_lossy(&read.body)
    );

    let refused = signal(
        &router,
        &callback_id,
        &CallbackRow {
            case,
            paused: false,
            path: "succeed",
            sent: json!({ "charged": 1 }).to_string(),
            event: EVENT_CALLBACK_SUCCEEDED,
            state: STATE_SUCCEEDED,
            result: None,
        },
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "case {case:?}: the signal must be refused 400, got {} {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );
    assert!(
        refused.error_code().contains("CallbackTimeoutException"),
        "case {case:?}: expected the modelled CallbackTimeoutException, got {:?}",
        refused.error_code()
    );
    assert!(
        !event_types(&router, &arn)
            .await
            .iter()
            .any(|event| event == EVENT_CALLBACK_SUCCEEDED),
        "case {case:?}: a refused signal must append nothing"
    );
}
