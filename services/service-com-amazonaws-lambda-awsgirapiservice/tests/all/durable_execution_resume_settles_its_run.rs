// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a RESUME owes a durable execution whose run has already produced
//! its outcome: `PauseDurableExecution`, `ResumeDurableExecution`, `GetDurableExecution` and
//! `GetDurableExecutionHistory` over real HTTP requests through the router.
//!
//! The RULE asserted over the table below: a PAUSED execution is one that has NOT ended —
//! "while an execution is paused, Lambda doesn't invoke your function, but pending operations
//! such as waits and callbacks continue to complete" (`PauseDurableExecution`) — so the work its
//! run had already done is not lost by the pause and is not reported as an outcome while the
//! execution is paused either: the outcome waits, and the resume, which "changes to `RUNNING`
//! when Lambda processes the request" (`ResumeDurableExecution`), is what settles the execution
//! on it. So a client that pauses an execution and resumes it afterwards reaches the terminal
//! status its run produced, rather than one that stays live for ever.
//!
//! The rows differ along what the rule generalises over: what the run came to (a handler that
//! returned a result, and one that raised an error) and the result each outcome carries — and
//! the suite closes on the other side of the rule: an outcome reported while the execution is
//! still RUNNING, because the pause a caller asked for has not taken effect yet, settles it
//! there and then.
//!
//! Nothing here sleeps: the pause and the resume are each owed by the CLOCK, so their due
//! instants are moved into the past in the store exactly as `function_lifecycle.rs` moves a
//! function's activation.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::ops::types::ErrorObject;
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    durable_run, ComAmazonawsLambdaAwsgirapiserviceState, DurableOutcome,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::start_execution;
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where the durable-execution operations are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The `ExecutionStatus` values this suite asserts on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const RUNNING: &str = "RUNNING";
const PAUSED: &str = "PAUSED";
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// The model's `EventType` values this suite asserts on
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_EXECUTION_RESUMED: &str = "ExecutionResumed";
const EVENT_EXECUTION_SUCCEEDED: &str = "ExecutionSucceeded";
const EVENT_EXECUTION_FAILED: &str = "ExecutionFailed";

/// A durable function to hold the executions, brought to the state a start needs. Its package
/// never runs here: every row drives the seam a RUN reports its outcome over
/// (`state::durable_run::settle`), so what the rows differ along is that outcome and nothing
/// about a handler.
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

/// Report an outcome of the RUN of the execution `name` of `function`, over the one seam a run
/// reports one on.
fn run_reports(
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    name: &str,
    outcome: &DurableOutcome,
) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    durable_run::settle(&state, function, name, outcome);
}

/// One row: what the run came to, and the terminal status and last event the resumed execution
/// must reach.
struct ResumeRow {
    case: &'static str,
    /// What the run came to.
    outcome: fn() -> DurableOutcome,
    /// The `ExecutionStatus` the resumed execution must reach.
    terminal: &'static str,
    /// The `EventType` its history must end with.
    last_event: &'static str,
    /// The result a read of it must report, where the outcome carried one.
    result: Option<&'static str>,
}

/// The rows: a run that returned and a run that raised.
fn resume_rows() -> Vec<ResumeRow> {
    vec![
        ResumeRow {
            case: "a run that returned a result while the execution was paused",
            outcome: || DurableOutcome::Succeeded(Some(json!({ "paid": true }).to_string())),
            terminal: SUCCEEDED,
            last_event: EVENT_EXECUTION_SUCCEEDED,
            result: Some(r#"{"paid":true}"#),
        },
        ResumeRow {
            case: "a run that raised while the execution was paused",
            outcome: || {
                DurableOutcome::Failed(ErrorObject {
                    error_message: Some("the card was declined".to_string()),
                    error_type: Some("ValueError".to_string()),
                    ..ErrorObject::default()
                })
            },
            terminal: FAILED,
            last_event: EVENT_EXECUTION_FAILED,
            result: None,
        },
        ResumeRow {
            case: "a run that returned nothing at all while the execution was paused",
            outcome: || DurableOutcome::Succeeded(None),
            terminal: SUCCEEDED,
            last_event: EVENT_EXECUTION_SUCCEEDED,
            result: None,
        },
    ]
}

/// RULE: the outcome a run reports against a paused execution waits for the resume, which
/// settles the execution on it — so an execution paused and then resumed reaches the terminal
/// status its run produced.
#[tokio::test]
async fn a_resumed_execution_reaches_the_status_its_run_produced() {
    for (index, row) in resume_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-resume-settles";
        create_durable_function(&router, &engine, function).await;
        let name = format!("resumed-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");

        let paused = lifecycle_call(&router, &arn, "pause").await;
        assert_eq!(
            paused.status,
            202,
            "case {:?}: the pause must be accepted, got {} {}",
            row.case,
            paused.status,
            String::from_utf8_lossy(&paused.body)
        );
        make_pause_due(&engine);
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            (read.status, read.string("Status")),
            (200, Some(PAUSED.to_string())),
            "case {:?}: the execution must be {PAUSED} when its run reports, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        // The RUN reports what it came to. The execution has not ended, so nothing of that
        // outcome is reported while it is paused…
        run_reports(&engine, function, &name, &(row.outcome)());
        let still_paused = get_execution(&router, &arn).await;
        assert_eq!(
            still_paused.string("Status"),
            Some(PAUSED.to_string()),
            "case {:?}: a paused execution reports no outcome of its run, got {}",
            row.case,
            String::from_utf8_lossy(&still_paused.body)
        );

        // …and the resume is what settles it on that outcome.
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
        let settled = get_execution(&router, &arn).await;
        assert_eq!(
            (
                settled.status,
                settled.string("Status"),
                settled.string("Result"),
            ),
            (
                200,
                Some(row.terminal.to_string()),
                row.result.map(str::to_string),
            ),
            "case {:?}: expected the status its run produced, got {} {}",
            row.case,
            settled.status,
            String::from_utf8_lossy(&settled.body)
        );
        let recorded = event_types(&router, &arn).await;
        assert_eq!(
            recorded.last().map(String::as_str),
            Some(row.last_event),
            "case {:?}: expected the history to end with {}, got {recorded:?}",
            row.case,
            row.last_event
        );
        // …after the resume itself, which is the move that let the outcome through.
        assert!(
            recorded
                .iter()
                .any(|event| event == EVENT_EXECUTION_RESUMED),
            "case {:?}: expected the resume to be recorded, got {recorded:?}",
            row.case
        );
    }

    // The other side of the rule: a pause is ACCEPTED while the execution is still RUNNING and
    // "the status changes when Lambda processes the request", so an outcome its run reports
    // before that move falls due settles the execution there and then — nothing waits for a
    // resume that the execution never needed.
    let case = "an outcome reported before the accepted pause took effect";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-resume-settles";
    create_durable_function(&router, &engine, function).await;
    let name = "settled-before-the-pause";
    let arn = start_execution(&engine, function, name, b"{}");
    let paused = lifecycle_call(&router, &arn, "pause").await;
    assert_eq!(
        paused.status,
        202,
        "case {case:?}: the pause must be accepted, got {} {}",
        paused.status,
        String::from_utf8_lossy(&paused.body)
    );
    let running = get_execution(&router, &arn).await;
    assert_eq!(
        running.string("Status"),
        Some(RUNNING.to_string()),
        "case {case:?}: an accepted pause leaves the execution {RUNNING} until it takes effect, \
         got {}",
        String::from_utf8_lossy(&running.body)
    );
    run_reports(
        &engine,
        function,
        name,
        &DurableOutcome::Succeeded(Some(json!({ "paid": true }).to_string())),
    );
    let settled = get_execution(&router, &arn).await;
    assert_eq!(
        (settled.string("Status"), settled.string("Result")),
        (
            Some(SUCCEEDED.to_string()),
            Some(json!({ "paid": true }).to_string())
        ),
        "case {case:?}: expected the run's outcome to settle the execution at once, got {}",
        String::from_utf8_lossy(&settled.body)
    );
    // …and the pause the clock still owed moves nothing afterwards: a terminal status is final.
    make_pause_due(&engine);
    let after = get_execution(&router, &arn).await;
    assert_eq!(
        after.string("Status"),
        Some(SUCCEEDED.to_string()),
        "case {case:?}: a terminal execution is not moved by the pause that was still due, got {}",
        String::from_utf8_lossy(&after.body)
    );
}
