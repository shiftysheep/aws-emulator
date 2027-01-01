// SPDX-License-Identifier: CC0-1.0

//! What a STOP does to the operations a durable execution still had open, and what its history
//! does afterwards.
//!
//! RULE: "Stops a running durable execution. The execution transitions to STOPPED status and
//! cannot be resumed. Any in-progress operations are terminated" — so an operation the run had
//! started and nothing had closed is CUT OFF by the stop, at the instant of the stop, and the
//! history records the cut-off for every operation whose own event family has one: a wait takes
//! its `WaitCancelled` and a chained invocation its `ChainedInvokeStopped`, carrying the reason
//! the caller gave. A chained invocation of a durable function IS an execution of that function,
//! so the child it started is terminated too — stopped with the same reason — rather than left
//! waiting for something nothing can hand it any more. Once the execution is terminal its
//! history is complete and FROZEN: repeated reads answer the same events, in the same order,
//! with the same identity on each, and a paginated read walks exactly those events once.
//!
//! Why it matters: a caller stops an execution to free whatever it was holding. An operation
//! left open stays open for ever — nothing can close it once the execution has ended — so the
//! audit trail of a terminal execution never says what became of the work, and a child left
//! running keeps waiting for a parent that can no longer take its answer.
//!
//! The rows differ along what the rule generalises over: WHICH operation the run had open when
//! the stop reached it (a wait, a chained invocation whose child is itself parked on a callback)
//! and an execution with nothing open at all.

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

/// Where the operations addressed by a `DurableExecutionArn` are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where the three callback operations are bound.
const CALLBACKS_URI: &str = "/2025-12-01/durable-execution-callbacks";

/// The request headers `Invoke$DurableExecutionName` and `Invoke$InvocationType` are bound to,
/// and the response header `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The module the handler lives in, and the handler itself.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long this suite keeps looking for a condition the emulator owes before reporting that it
/// never held. Generous: it bounds a loop that polls.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long between two looks of such a loop.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How many times the settled history is read back, to show it does not move.
const SETTLED_READS: usize = 5;

/// The `ExecutionStatus` values this suite reads.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The reason the caller's stop carries, which the cut-off operations report.
const STOP_TYPE: &str = "OperatorStop";
/// See [`STOP_TYPE`].
const STOP_MESSAGE: &str = "the operator stopped this execution";

/// A handler that parks in a WAIT long enough for the stop to reach it while it is open.
const WAITING_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution, durable_step


@durable_step
def stage_order(context):
    return {"staged": True}


@durable_execution
def lambda_handler(event, context):
    context.step(stage_order(), name="stage_order")
    context.wait(Duration.from_seconds(event["wait_seconds"]), name="cooling-off")
    return {"done": True}
"#;

/// A handler that parks in a CHAINED INVOCATION of the child the event names.
const CHAINING_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {"child": context.invoke(event["child"], payload={}, name="hand-off")}
"#;

/// The child of that chained invocation: it parks on a callback nothing ever signals, so the
/// chained leg is still open when the stop reaches its caller.
const PARKED_CHILD_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {"answered": context.create_callback(name="approval").result()}
"#;

/// A handler that ends on its own, so its execution has nothing open to cut off.
const SETTLING_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step
def stage_order(context):
    return {"staged": True}


@durable_execution
def lambda_handler(event, context):
    return {"staged": context.step(stage_order(), name="stage_order")}
"#;

/// One row: the handler the execution runs, what it is parked in when the stop reaches it, and
/// the events the stop must add.
struct Row {
    case: &'static str,
    handler: &'static str,
    /// The event the run must have appended before the stop is sent, so the stop reaches an
    /// execution with that operation open; `None` for a row that ends on its own.
    open_event: Option<&'static str>,
    /// The events the stop appends after that, in order.
    cut_off: &'static [&'static str],
}

/// The class the rule covers.
const ROWS: &[Row] = &[
    Row {
        case: "a run parked in a wait",
        handler: WAITING_HANDLER,
        open_event: Some("WaitStarted"),
        cut_off: &["WaitCancelled", "ExecutionStopped"],
    },
    Row {
        case: "a run parked in a chained invocation whose child is parked on a callback",
        handler: CHAINING_HANDLER,
        open_event: Some("ChainedInvokeStarted"),
        cut_off: &["ChainedInvokeStopped", "ExecutionStopped"],
    },
    Row {
        case: "an execution that ended on its own, with nothing open",
        handler: SETTLING_HANDLER,
        open_event: None,
        cut_off: &[],
    },
];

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

/// A durable function running `source`, brought to the state an invocation needs.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    source: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": HANDLER,
            "Timeout": 300,
            "DurableConfig": { "ExecutionTimeout": 1_800 },
            "Code": { "ZipFile": zip_file(&package(source)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// Start one durable execution OFF the response path and answer the handle it was registered
/// under.
async fn start_execution(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    execution: &str,
    event: &Value,
) -> String {
    let invoked = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        &[
            (NAME_HEADER, execution.to_string()),
            (INVOCATION_TYPE_HEADER, "Event".to_string()),
        ],
    )
    .await;
    assert_eq!(
        invoked.status,
        202,
        "case {case:?}: an asynchronous invocation must be accepted, got {} {}",
        invoked.status,
        String::from_utf8_lossy(&invoked.body)
    );
    invoked
        .header(ARN_HEADER)
        .unwrap_or_else(|| panic!("case {case:?}: the invocation must answer an execution ARN"))
}

/// `GetDurableExecutionHistory` on `arn`, with `query` appended.
async fn read_history(router: &MultiServiceRouter, case: &str, arn: &str, query: &str) -> Value {
    let read = json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history{query}",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: GetDurableExecutionHistory must answer 200, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()
}

/// Every event of `arn`, as one page reports them.
async fn events_of(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Value> {
    read_history(router, case, arn, "").await["Events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `(EventType, Id, Name)` shape of `events`, which is what a consumer reads an audit trail
/// by.
fn shape_of(events: &[Value]) -> Vec<(String, String, String)> {
    events
        .iter()
        .map(|event| {
            (
                event["EventType"].as_str().unwrap_or_default().to_string(),
                event["Id"].as_str().unwrap_or_default().to_string(),
                event["Name"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The execution `arn` as it reads right now.
async fn read_execution(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let read = json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", arn.replace('/', "%2F")),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: GetDurableExecution must answer 200, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()
}

/// Look again until `arn`'s history carries an event of type `wanted`, or [`PATIENCE`] runs out.
async fn until_recorded(router: &MultiServiceRouter, case: &str, arn: &str, wanted: &str) {
    let deadline = Instant::now() + PATIENCE;
    let mut last = Vec::new();
    while Instant::now() < deadline {
        last = events_of(router, case, arn).await;
        if last
            .iter()
            .any(|event| event["EventType"].as_str() == Some(wanted))
        {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: expected the run to record {wanted}, got {last:?}");
}

/// Look again until `arn` is no longer `RUNNING`, or [`PATIENCE`] runs out.
/// Look again until the chained invocation of `arn` NAMES the child execution it started, or
/// [`PATIENCE`] runs out: the handle is written onto the start event when that child registers
/// (`ChainedInvokeStartedDetails$DurableExecutionArn`).
async fn until_named_child(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let deadline = Instant::now() + PATIENCE;
    let mut last = Vec::new();
    while Instant::now() < deadline {
        last = events_of(router, case, arn).await;
        let named = last
            .iter()
            .find(|event| event["EventType"].as_str() == Some("ChainedInvokeStarted"))
            .and_then(|event| event["ChainedInvokeStartedDetails"]["DurableExecutionArn"].as_str())
            .unwrap_or_default()
            .to_string();
        if !named.is_empty() {
            return named;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: expected the leg to name the child it started, got {last:?}");
}

async fn until_settled(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let deadline = Instant::now() + PATIENCE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        last = read_execution(router, case, arn).await;
        if last["Status"].as_str() != Some(RUNNING) {
            return last;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: expected the execution to settle, got {last}");
}

/// `StopDurableExecution` on `arn`, carrying the caller's reason. `Error` is the operation's
/// `@httpPayload`, so the error object IS the body.
async fn stop(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!(
            "{DURABLE_EXECUTIONS_URI}/{}/stop",
            arn.replace('/', "%2F")
        ),
        &json!({ "ErrorType": STOP_TYPE, "ErrorMessage": STOP_MESSAGE }),
    )
    .await
}

/// RULE: a stop cuts off the operations the run had open, recording the caller's reason on the
/// cut-off events, and the terminal history is then frozen.
#[tokio::test]
async fn a_stop_terminates_the_operations_its_execution_had_open() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("durable-stop-open-{index}");
        given_function(&router, &engine, case, &function, row.handler).await;
        let child = format!("durable-stop-child-{index}");
        if row.handler == CHAINING_HANDLER {
            given_function(&router, &engine, case, &child, PARKED_CHILD_HANDLER).await;
        }
        let arn = start_execution(
            &router,
            case,
            &function,
            "hold",
            &json!({ "wait_seconds": 600, "child": child }),
        )
        .await;

        // The stop reaches the execution with that operation OPEN, or after it ended on its own.
        let mut child_handle = String::new();
        let before = match row.open_event {
            Some(wanted) => {
                until_recorded(&router, case, &arn, wanted).await;
                if row.handler == CHAINING_HANDLER {
                    // …and the leg NAMES the child it started, which the child's own
                    // registration writes onto the start event, and that child is itself PARKED
                    // on the callback it minted: the stop is sent once the whole chain is on the
                    // record, so what it cuts off is a chained invocation really in flight.
                    child_handle = until_named_child(&router, case, &arn).await;
                    until_recorded(&router, case, &child_handle, "CallbackStarted").await;
                }
                shape_of(&events_of(&router, case, &arn).await)
            }
            None => {
                until_settled(&router, case, &arn).await;
                shape_of(&events_of(&router, case, &arn).await)
            }
        };

        let stopped = stop(&router, &arn).await;
        assert_eq!(
            stopped.status,
            200,
            "case {case:?}: StopDurableExecution must answer 200, got {} {}",
            stopped.status,
            String::from_utf8_lossy(&stopped.body)
        );

        // The history took exactly the cut-off events the stop owed, after the ones the run had
        // already recorded and in that order.
        let after = events_of(&router, case, &arn).await;
        let appended: Vec<String> = shape_of(&after)
            .into_iter()
            .skip(before.len())
            .map(|(kind, _, _)| kind)
            .collect();
        assert_eq!(
            appended,
            row.cut_off
                .iter()
                .map(|kind| (*kind).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the stop to append {:?}, got {after:?}",
            row.cut_off
        );
        // Each cut-off operation keeps the identity its own start event carried, and the one
        // whose event family carries a reason reports the caller's.
        for kind in row.cut_off.iter().filter(|kind| **kind != "ExecutionStopped") {
            let event = after
                .iter()
                .find(|event| event["EventType"].as_str() == Some(*kind))
                .cloned()
                .unwrap_or(Value::Null);
            let started = after
                .iter()
                .find(|held| {
                    held["Id"] == event["Id"]
                        && held["EventType"]
                            .as_str()
                            .is_some_and(|held| held.ends_with("Started"))
                })
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                (event["Id"].clone(), event["Name"].clone()),
                (started["Id"].clone(), started["Name"].clone()),
                "case {case:?}: the cut-off keeps the operation's own identity, got {event}"
            );
            if *kind == "ChainedInvokeStopped" {
                assert_eq!(
                    event["ChainedInvokeStoppedDetails"]["Error"]["Payload"],
                    json!({ "ErrorType": STOP_TYPE, "ErrorMessage": STOP_MESSAGE }),
                    "case {case:?}: the cut-off leg reports the caller's reason, got {event}"
                );
            }
        }
        // …and the execution reports the caller's reason as what it ended with, whatever it had
        // open.
        let reported = read_execution(&router, case, &arn).await;
        if row.open_event.is_some() {
            assert_eq!(
                (reported["Status"].clone(), reported["Error"].clone()),
                (
                    json!(STOPPED),
                    json!({ "ErrorType": STOP_TYPE, "ErrorMessage": STOP_MESSAGE })
                ),
                "case {case:?}: expected the stop this call made, got {reported}"
            );
        }

        // The terminal history is FROZEN: read again and again, it answers the same events in
        // the same order with the same identity on each — and a paginated walk of it reports
        // exactly those events, once each.
        let settled = shape_of(&after);
        for read in 0..SETTLED_READS {
            let again = shape_of(&events_of(&router, case, &arn).await);
            assert_eq!(
                again, settled,
                "case {case:?}: read {read} of the terminal history must answer what the first \
                 read answered, got {again:?}"
            );
        }
        let mut walked: Vec<(String, String, String)> = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let query = match marker.as_deref() {
                Some(marker) => format!("?MaxItems=1&Marker={marker}"),
                None => "?MaxItems=1".to_string(),
            };
            let page = read_history(&router, case, &arn, &query).await;
            walked.extend(shape_of(
                page["Events"].as_array().unwrap_or(&Vec::new()).as_slice(),
            ));
            match page["NextMarker"].as_str() {
                Some(next) => marker = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, settled,
            "case {case:?}: a paginated walk reports the same events once each, got {walked:?}"
        );

        // The CHILD the cut-off chained invocation had started is terminated too: it reaches a
        // terminal status of its own rather than waiting for a parent that can take nothing, and
        // its callback takes no further signal.
        if row.handler == CHAINING_HANDLER {
            let handle = child_handle.clone();
            assert!(
                !handle.is_empty(),
                "case {case:?}: the started leg names the child it invoked"
            );
            let child_read = read_execution(&router, case, &handle).await;
            assert_eq!(
                (child_read["Status"].clone(), child_read["Error"].clone()),
                (
                    json!(STOPPED),
                    json!({ "ErrorType": STOP_TYPE, "ErrorMessage": STOP_MESSAGE })
                ),
                "case {case:?}: the child of the cut-off leg is stopped with it, got {child_read}"
            );
            let callback = events_of(&router, case, &handle)
                .await
                .iter()
                .find(|event| event["EventType"].as_str() == Some("CallbackStarted"))
                .and_then(|event| event["CallbackStartedDetails"]["CallbackId"].as_str())
                .unwrap_or_default()
                .to_string();
            assert!(
                !callback.is_empty(),
                "case {case:?}: the child minted the callback it parked on"
            );
            let late = send(
                &router,
                "POST",
                &format!("{CALLBACKS_URI}/{callback}/succeed"),
                "application/octet-stream",
                b"{}".to_vec(),
                &[],
            )
            .await;
            assert_eq!(
                late.status,
                400,
                "case {case:?}: a callback of a stopped execution takes no signal, got {} {}",
                late.status,
                String::from_utf8_lossy(&late.body)
            );
        }
    }
}
