// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHOSE span a durable execution's WAIT is spent out of, over real HTTP
//! requests through the router: `Invoke`, `GetDurableExecution` and
//! `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **a durable execution's WAIT is the EXECUTION's own
//! and not one invocation's, so it is bounded by `DurableConfig$ExecutionTimeout` — "the maximum
//! time (in seconds) that a durable execution can run before timing out. This timeout applies to
//! the entire durable execution, not individual function invocations"
//! (`smithy_query(query="shape", shape="DurableConfig")`) — and never by the function's own
//! `Timeout`, "the amount of time (in seconds) that Lambda allows a function to run before
//! stopping it". An execution whose handler waits for longer than its function's `Timeout`
//! therefore runs on and reaches the terminal `SUCCEEDED` its handler produced, carrying the
//! handler's own value, with the wait recorded as the operation it is.**
//!
//! The rows differ along what the rule generalises over: how far the handler's wait reaches past
//! the span its function's `Timeout` allows one invocation — a wait inside that span, one just
//! past it, and one several times it — and the other side of the rule closes the suite: an
//! execution whose wait reaches past its own `ExecutionTimeout` IS ended by that timeout, as the
//! `TIMED_OUT` it owes.
//!
//! Nothing here asserts on the wall clock and nothing sleeps for a fixed span: the terminal
//! status each row reaches is waited for by looking again until it has been reached, under a
//! generous deadline, and no assertion turns on how long anything took.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the durable-execution operations are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The request header `Invoke$DurableExecutionName` is bound to, the header the invocation type
/// travels in, and the response header `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The `ExecutionStatus` values this suite asserts on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";
/// See [`SUCCEEDED`].
const TIMED_OUT: &str = "TIMED_OUT";

/// The `EventType` of the event a wait that elapsed is recorded as
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_WAIT_SUCCEEDED: &str = "WaitSucceeded";

/// The module the package holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The function `Timeout` every row runs under, in seconds: the shortest span the member admits
/// (`smithy_query(query="shape", shape="Timeout")`: `@range(min: 1)`), so every wait past it is a
/// wait past what one invocation of the function is allowed.
const FUNCTION_TIMEOUT: u64 = 1;

/// The `DurableConfig$ExecutionTimeout` the rows that must SUCCEED run under, in seconds: longer
/// than any of their waits, so none of them is ended by it.
const EXECUTION_TIMEOUT: u64 = 900;

/// How long a poll may look for the terminal status an execution reaches before the test gives
/// up: generous against the waits the rows take, so a loaded host still reaches them. Nothing is
/// asserted about how long any of them really took.
const POLL_DEADLINE: Duration = Duration::from_secs(110);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The handler: one durable WAIT of the span its event names, and then its own value.
const WAITS_AND_RETURNS: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]), name="cool-off")
    return {"waited": event["wait_seconds"]}
"#;

/// A .zip deployment package holding `source` as the handler's module.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A durable function running the waiting handler under `execution_timeout`, brought to the state
/// an invocation needs.
async fn create_waiting_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    execution_timeout: u64,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "DurableConfig": { "ExecutionTimeout": execution_timeout },
            "Code": { "ZipFile": zip_file(&package(WAITS_AND_RETURNS)) },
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

/// Start the execution `execution` of `function`, waiting `wait_seconds`, through an invocation
/// nobody waits for, and answer the ARN it was registered under.
async fn start_execution(
    router: &MultiServiceRouter,
    function: &str,
    execution: &str,
    wait_seconds: u64,
) -> String {
    let started = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(&json!({ "wait_seconds": wait_seconds }))
            .expect("the event serializes"),
        &[
            (INVOCATION_TYPE_HEADER, "Event".to_string()),
            (NAME_HEADER, execution.to_string()),
        ],
    )
    .await;
    assert_eq!(
        started.status,
        202,
        "an asynchronous Invoke must be accepted, got {} {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    started
        .header(ARN_HEADER)
        .expect("the invocation of a durable function answers its execution's ARN")
}

/// `GetDurableExecution` on `arn`. The label is not greedy, so the ARN's slashes travel
/// percent-encoded exactly as an SDK encodes them.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", arn.replace('/', "%2F")),
        &Value::Null,
    )
    .await
}

/// Look at the execution `arn` addresses until it reports a TERMINAL status, and answer that
/// reading; `case` names the row in whatever this fails with.
async fn wait_for_terminal(router: &MultiServiceRouter, arn: &str, case: &str) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = get_execution(router, arn).await;
        let status = read.string("Status").unwrap_or_default();
        if !matches!(status.as_str(), "RUNNING" | "PAUSING" | "PAUSED") {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never left {status:?}: {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `EventType` of every event the history of `arn` reports, in order.
async fn event_types(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
    json_call(
        router,
        "GET",
        &format!(
            "{DURABLE_EXECUTIONS_URI}/{}/history",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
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

/// One row: how long the handler waits, against the one-second span its function's `Timeout`
/// allows an invocation.
struct WaitRow {
    case: &'static str,
    /// The span the handler's own durable wait asks for, in seconds.
    wait_seconds: u64,
}

/// The rows: a wait inside the span one invocation is allowed, one just past it, and one several
/// times it.
fn wait_rows() -> Vec<WaitRow> {
    vec![
        WaitRow {
            case: "a wait inside the span the function's Timeout allows one invocation",
            wait_seconds: 1,
        },
        WaitRow {
            case: "a wait just past that span",
            wait_seconds: 2,
        },
        WaitRow {
            case: "a wait several times that span",
            wait_seconds: 6,
        },
        WaitRow {
            case: "a wait many times that span",
            wait_seconds: 25,
        },
    ]
}

/// RULE: a durable execution's wait is bounded by the execution's own `ExecutionTimeout` and not
/// by the function's `Timeout`, so an execution whose handler waits past that `Timeout` still
/// reaches the terminal status its handler produced.
#[tokio::test]
async fn a_durable_wait_past_the_functions_timeout_still_reaches_its_terminal_status() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-wait-past-the-timeout";
    create_waiting_function(&router, &engine, function, EXECUTION_TIMEOUT).await;

    for (index, row) in wait_rows().iter().enumerate() {
        let name = format!("waited-{index}");
        let arn = start_execution(&router, function, &name, row.wait_seconds).await;
        let settled = wait_for_terminal(&router, &arn, row.case).await;
        assert_eq!(
            (
                settled.string("Status"),
                settled.string("Result"),
            ),
            (
                Some(SUCCEEDED.to_string()),
                // The handler's own value, as the runtime that ran it renders a document.
                Some(format!("{{\"waited\": {}}}", row.wait_seconds)),
            ),
            "case {:?}: expected the status and the result the handler produced, got {} {}",
            row.case,
            settled.status,
            String::from_utf8_lossy(&settled.body)
        );
        // …and the wait itself is recorded as the operation it is, so the execution really took
        // it rather than skipping it.
        let recorded = event_types(&router, &arn).await;
        assert!(
            recorded.iter().any(|event| event == EVENT_WAIT_SUCCEEDED),
            "case {:?}: expected the wait that elapsed to be recorded, got {recorded:?}",
            row.case
        );
    }
}

/// RULE (the other side): the timeout a durable execution's wait IS bounded by is the execution's
/// own, so a wait reaching past `ExecutionTimeout` ends the execution as the `TIMED_OUT` that
/// timeout owes.
#[tokio::test]
async fn a_durable_wait_past_the_executions_own_timeout_ends_it_as_timed_out() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-wait-past-the-execution-timeout";
    // The shortest `ExecutionTimeout` the model admits (`@range(min: 1)`), so the wait below
    // reaches past it.
    create_waiting_function(&router, &engine, function, 1).await;

    let case = "a wait past the execution's own ExecutionTimeout";
    let arn = start_execution(&router, function, "timed-out", 6).await;
    let settled = wait_for_terminal(&router, &arn, case).await;
    assert_eq!(
        settled.string("Status"),
        Some(TIMED_OUT.to_string()),
        "case {case:?}: expected the execution's own timeout to end it, got {} {}",
        settled.status,
        String::from_utf8_lossy(&settled.body)
    );
}
