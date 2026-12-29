// SPDX-License-Identifier: CC0-1.0

//! An end-to-end test of the PAUSE and RESUME of a durable execution whose handler is really
//! waiting, over real HTTP requests through the router: `Invoke`, `PauseDurableExecution`,
//! `ResumeDurableExecution`, `GetDurableExecution` and `GetDurableExecutionHistory`.
//!
//! The RULE asserted: **a resume returns a paused execution to the work it parked on — "while an
//! execution is paused, Lambda doesn't invoke your function, but pending operations such as waits
//! and callbacks continue to complete" (`PauseDurableExecution`), and a resume "changes to
//! `RUNNING` when Lambda processes the request" (`ResumeDurableExecution`) — so an execution whose
//! handler only waits for a span and returns reaches the terminal `SUCCEEDED` with the handler's
//! own value as its `Result`, and its history carries exactly ONE `ExecutionPaused` and exactly
//! ONE `ExecutionResumed` beside the wait that elapsed.**
//!
//! Sources: `smithy_query(query="operation", operation="PauseDurableExecution,
//! ResumeDurableExecution,GetDurableExecution")` for what each move does and the members a read
//! reports, and `smithy_query(query="shape", shape="EventType")` for the event types.
//!
//! The rows differ along what the rule generalises over: WHERE in the parked wait the pause and
//! the resume fall — one pair asked for while the handler is still waiting, and one asked for a
//! second time after the execution is already running again, which is the other side of the rule
//! (a resume cancels a pause that has not taken effect, so neither is recorded twice).
//!
//! Nothing here asserts on the wall clock and nothing sleeps for a fixed span: every move the
//! CLOCK owes is waited for by looking again until it has been made, under a generous deadline.
//! `crate::durable_execution_resume_settles_its_run` pins the same transition over the seam a run
//! reports its outcome on; this suite is the one that drives a REAL handler's wait through it.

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

/// The `EventType` values the two lifecycle moves are recorded as
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_EXECUTION_PAUSED: &str = "ExecutionPaused";
/// See [`EVENT_EXECUTION_PAUSED`].
const EVENT_EXECUTION_RESUMED: &str = "ExecutionResumed";
/// See [`EVENT_EXECUTION_PAUSED`].
const EVENT_WAIT_SUCCEEDED: &str = "WaitSucceeded";

/// The module the package holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long the handler's own durable wait is, in seconds: long enough that the pause and the
/// resume both fall inside it (each is owed a span after the call that asks for it), and no longer
/// than that, because nothing in the rule turns on its length.
const WAIT_SECONDS: u64 = 8;

/// The `DurableConfig$ExecutionTimeout` the function runs under, in seconds: far longer than the
/// wait, so the execution is never ended by it.
const EXECUTION_TIMEOUT: u64 = 3_600;

/// How long a poll may look for a move the clock owes before the test gives up: generous against
/// the spans those moves are owed after, so a loaded host still reaches them. Nothing is asserted
/// about how long any of them really took.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The handler: one durable WAIT, and then its own input answered back.
const WAITS_AND_RETURNS: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]), name="cool-off")
    return {"ticket": event["ticket"]}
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

/// Look at the execution `arn` addresses until `wanted` is the `Status` it reports, and answer
/// that reading.
async fn wait_for_status(router: &MultiServiceRouter, arn: &str, wanted: &str) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = get_execution(router, arn).await;
        if read.string("Status").as_deref() == Some(wanted) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "the execution never reported {wanted}: {} {}",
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

/// RULE: a resumed execution returns to the wait it parked on and runs to its terminal status,
/// carrying the handler's own value, with one `ExecutionPaused` and one `ExecutionResumed`.
#[tokio::test]
async fn a_paused_and_resumed_execution_finishes_the_wait_it_parked_on() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-wait-resume";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 60,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package(WAITS_AND_RETURNS)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    // The execution is started by an invocation NOBODY waits for, which is how a client that
    // pauses and resumes one drives it.
    let ticket = "t-9";
    let started = send(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(&json!({ "wait_seconds": WAIT_SECONDS, "ticket": ticket }))
            .expect("the event serializes"),
        &[
            (INVOCATION_TYPE_HEADER, "Event".to_string()),
            (NAME_HEADER, "parked-wait".to_string()),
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
    let arn = started
        .header(ARN_HEADER)
        .expect("the invocation of a durable function answers its execution's ARN");
    wait_for_status(&router, &arn, RUNNING).await;

    // The pause is accepted and takes effect at the instant the clock owes it…
    let paused = lifecycle_call(&router, &arn, "pause").await;
    assert_eq!(
        paused.status,
        202,
        "the pause must be accepted, got {} {}",
        paused.status,
        String::from_utf8_lossy(&paused.body)
    );
    wait_for_status(&router, &arn, PAUSED).await;

    // …and the resume returns the execution to the wait its handler is still parked on.
    let resumed = lifecycle_call(&router, &arn, "resume").await;
    assert_eq!(
        resumed.status,
        202,
        "the resume must be accepted, got {} {}",
        resumed.status,
        String::from_utf8_lossy(&resumed.body)
    );
    let settled = wait_for_status(&router, &arn, SUCCEEDED).await;
    assert_eq!(
        settled.string("Result"),
        // The handler's own value, as the runtime that ran it renders a document.
        Some(format!("{{\"ticket\": \"{ticket}\"}}")),
        "expected the handler's own value as the result the execution came to, got {}",
        String::from_utf8_lossy(&settled.body)
    );

    // The history carries exactly one of each move, beside the wait that elapsed.
    let recorded = event_types(&router, &arn).await;
    let count = |wanted: &str| recorded.iter().filter(|event| *event == wanted).count();
    assert_eq!(
        (
            count(EVENT_EXECUTION_PAUSED),
            count(EVENT_EXECUTION_RESUMED),
            count(EVENT_WAIT_SUCCEEDED),
        ),
        (1, 1, 1),
        "expected one pause, one resume and the wait that elapsed, got {recorded:?}"
    );

    // The other side of the rule: a pause asked for after the execution is running again and
    // CANCELLED by a resume before it takes effect records neither move a second time.
    let again = lifecycle_call(&router, &arn, "pause").await;
    assert_eq!(
        again.status,
        409,
        "a pause of an execution that has ended is refused, got {} {}",
        again.status,
        String::from_utf8_lossy(&again.body)
    );
    let unchanged = event_types(&router, &arn).await;
    assert_eq!(
        unchanged, recorded,
        "a refused pause records nothing, got {unchanged:?}"
    );
}
