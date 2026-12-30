// SPDX-License-Identifier: CC0-1.0

//! An end-to-end test of what a PAUSE does to the handler of a durable execution that is really
//! running, over real HTTP requests through the router: `Invoke`, `PauseDurableExecution`,
//! `ResumeDurableExecution`, `GetDurableExecution` and `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **"while an execution is paused, Lambda doesn't invoke
//! your function" and "if an invocation is in progress, the execution status changes to `PAUSING`
//! until the invocation reaches its next checkpoint, and then changes to `PAUSED`"
//! (`PauseDurableExecution`) — so a paused execution takes NO further operation of its handler:
//! the invocation stops at its next checkpoint, and the resume, which "changes to `RUNNING` when
//! Lambda processes the request" (`ResumeDurableExecution`), is what lets the handler on. So
//! whatever operation the handler takes after the wait it was paused in is recorded AFTER the
//! `ExecutionResumed` event, never before it.**
//!
//! The rows differ along what the rule generalises over: which operation of the programming model
//! the handler takes after the wait (a STEP and another WAIT) — the pause holds each of them the
//! same way, because what it holds is the handler rather than one kind of work.
//!
//! Nothing here asserts on the wall clock and nothing sleeps for a fixed span: every move the
//! CLOCK owes is waited for by looking again until it has been made, under a generous deadline,
//! and the assertion is on the ORDER of the events the execution recorded rather than on when
//! each of them happened. `crate::durable_wait_resumes_and_finishes` pins that such an execution
//! still finishes; this suite is the one that pins what it may do while it is paused.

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
const RUNNING: &str = "RUNNING";
/// See [`RUNNING`].
const PAUSED: &str = "PAUSED";
/// See [`RUNNING`].
const SUCCEEDED: &str = "SUCCEEDED";

/// The `EventType` values this suite reads the order of
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_WAIT_STARTED: &str = "WaitStarted";
/// See [`EVENT_WAIT_STARTED`].
const EVENT_EXECUTION_RESUMED: &str = "ExecutionResumed";

/// The module the package holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long the handler's own durable wait is, in seconds: long enough that the pause a client
/// asks for while the handler is in it takes effect before the wait is over, which is what makes
/// the run meet the pause inside the wait. Nothing is asserted about how long it really took.
const WAIT_SECONDS: u64 = 12;

/// The function `Timeout`, in seconds: far longer than the wait and the two moves together, so
/// nothing here is about a span running out.
const FUNCTION_TIMEOUT: u64 = 300;

/// The `DurableConfig$ExecutionTimeout` the function runs under, in seconds: longer still.
const EXECUTION_TIMEOUT: u64 = 3_600;

/// How long a poll may look for a move the clock owes before the test gives up: generous against
/// the spans those moves are owed after, so a loaded host still reaches them.
const POLL_DEADLINE: Duration = Duration::from_secs(180);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The handler: one durable WAIT, then the operation the event names, then its own answer.
const WAITS_THEN_WORKS: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution, durable_step


@durable_step
def settle(context, ticket):
    return {"settled": ticket}


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]), name="cool-off")
    if event["after"] == "step":
        return {"after": context.step(settle(event["ticket"]))}
    context.wait(Duration.from_seconds(0), name="second-thought")
    return {"after": event["ticket"]}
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

/// One lifecycle move, asked of the execution `arn` addresses.
async fn lifecycle_call(router: &MultiServiceRouter, arn: &str, operation: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!(
            "{DURABLE_EXECUTIONS_URI}/{}/{operation}",
            arn.replace('/', "%2F")
        ),
        &json!({}),
    )
    .await
}

/// Every event the history of `arn` reports, in order.
async fn events(router: &MultiServiceRouter, arn: &str) -> Vec<Value> {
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
    .cloned()
    .unwrap_or_default()
}

/// The `EventId` of the FIRST event of type `wanted`, and `None` for a history carrying none.
fn first_event_id(recorded: &[Value], wanted: &str) -> Option<i64> {
    recorded
        .iter()
        .find(|event| event["EventType"].as_str() == Some(wanted))
        .and_then(|event| event["EventId"].as_i64())
}

/// The `EventType` of every event, for a failing assertion to report.
fn event_types(recorded: &[Value]) -> Vec<String> {
    recorded
        .iter()
        .filter_map(|event| event["EventType"].as_str().map(str::to_string))
        .collect()
}

/// Look at the execution `arn` addresses until `wanted` is the `Status` it reports.
async fn wait_for_status(router: &MultiServiceRouter, arn: &str, wanted: &str, case: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = get_execution(router, arn).await;
        if read.string("Status").as_deref() == Some(wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never reported {wanted}: {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the history of `arn` until it carries an event of type `wanted`.
async fn wait_for_event(router: &MultiServiceRouter, arn: &str, wanted: &str, case: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let recorded = events(router, arn).await;
        if first_event_id(&recorded, wanted).is_some() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the history never carried {wanted}, got {:?}",
            event_types(&recorded)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the operation the handler takes after the wait it is paused in, and the event that
/// operation's start is recorded as.
struct WithheldRow {
    case: &'static str,
    /// What the event names for the handler to do after the wait.
    after: &'static str,
    /// The `EventType` that operation's START is recorded as.
    event: &'static str,
    /// The result the execution must come to once the handler is let on.
    result: &'static str,
}

/// The rows: the two operations of the model the handler can take next.
fn withheld_rows() -> Vec<WithheldRow> {
    vec![
        WithheldRow {
            case: "a step taken after the wait the execution was paused in",
            after: "step",
            event: "StepStarted",
            result: r#"{"after": {"settled": "t-1"}}"#,
        },
        WithheldRow {
            case: "another wait taken after the wait the execution was paused in",
            after: "wait",
            event: EVENT_WAIT_STARTED,
            result: r#"{"after": "t-1"}"#,
        },
    ]
}

/// RULE: a paused execution takes no further operation of its handler — whatever the handler does
/// after the wait it was paused in is recorded after the resume that let it on.
#[tokio::test]
async fn a_paused_execution_takes_no_operation_until_it_is_resumed() {
    for (index, row) in withheld_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-withheld-work";
        let created = create_function(
            &router,
            &json!({
                "FunctionName": function,
                "Role": ROLE,
                "Runtime": "python3.13",
                "Handler": HANDLER,
                "Timeout": FUNCTION_TIMEOUT,
                "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
                "Code": { "ZipFile": zip_file(&package(WAITS_THEN_WORKS)) },
            }),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: CreateFunction must answer 201, got {} {}",
            row.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        make_activation_due(&engine);

        // The execution is started by an invocation NOBODY waits for, which is how a client that
        // pauses one drives it.
        let started = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({
                "wait_seconds": WAIT_SECONDS,
                "after": row.after,
                "ticket": "t-1",
            }))
            .expect("the event serializes"),
            &[
                (INVOCATION_TYPE_HEADER, "Event".to_string()),
                (NAME_HEADER, format!("withheld-{index}")),
            ],
        )
        .await;
        assert_eq!(
            started.status,
            202,
            "case {:?}: an asynchronous Invoke must be accepted, got {} {}",
            row.case,
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let arn = started
            .header(ARN_HEADER)
            .expect("the invocation of a durable function answers its execution's ARN");
        wait_for_status(&router, &arn, RUNNING, row.case).await;
        // The handler has reached the wait, so the pause below meets a run that is really in one.
        wait_for_event(&router, &arn, EVENT_WAIT_STARTED, row.case).await;

        let paused = lifecycle_call(&router, &arn, "pause").await;
        assert_eq!(
            paused.status,
            202,
            "case {:?}: the pause must be accepted, got {} {}",
            row.case,
            paused.status,
            String::from_utf8_lossy(&paused.body)
        );
        wait_for_status(&router, &arn, PAUSED, row.case).await;

        // …and the resume is what lets the handler on, so it runs to its own answer.
        let resumed = lifecycle_call(&router, &arn, "resume").await;
        assert_eq!(
            resumed.status,
            202,
            "case {:?}: the resume must be accepted, got {} {}",
            row.case,
            resumed.status,
            String::from_utf8_lossy(&resumed.body)
        );
        wait_for_status(&router, &arn, SUCCEEDED, row.case).await;
        let settled = get_execution(&router, &arn).await;
        assert_eq!(
            settled.string("Result").as_deref(),
            Some(row.result),
            "case {:?}: expected the handler's own value, got {}",
            row.case,
            String::from_utf8_lossy(&settled.body)
        );

        // The ORDER is the rule: the work after the wait was withheld while the execution was
        // paused, so its start is recorded after the resume rather than before it.
        let recorded = events(&router, &arn).await;
        let resumed_at = first_event_id(&recorded, EVENT_EXECUTION_RESUMED);
        let worked_at = recorded
            .iter()
            .filter(|event| event["EventType"].as_str() == Some(row.event))
            .filter_map(|event| event["EventId"].as_i64())
            // The operation the handler took AFTER the wait is the last of that type it took:
            // the wait it was paused in is the first `WaitStarted` of the row that waits twice.
            .next_back();
        assert!(
            resumed_at.is_some()
                && worked_at.is_some_and(|worked| worked > resumed_at.unwrap_or_default()),
            "case {:?}: expected {} to be recorded after {EVENT_EXECUTION_RESUMED}, got {:?}",
            row.case,
            row.event,
            event_types(&recorded)
        );
    }
}
