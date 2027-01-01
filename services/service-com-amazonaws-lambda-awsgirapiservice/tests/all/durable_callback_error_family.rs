// SPDX-License-Identifier: CC0-1.0

//! What a CALLBACK that ended badly hands the handler waiting on it, and which window a lapse
//! names.
//!
//! RULE: one callback can end badly in more than one way — a client FAILED it, the window it was
//! open for closed, or the external system stopped sending heartbeats — and each of them is
//! delivered to the handler waiting on the callback's `result()` as a subclass of the model's
//! ONE callback error, so a handler with a compensating path catches `CallbackError` and catches
//! every one of them; such a handler returns normally and its execution SUCCEEDS. The history
//! records WHICH window lapsed: a callback whose heartbeat window closed carries the heartbeat's
//! own error type and one whose own timeout closed carries the timeout's, each on the
//! `CallbackTimedOut` event and nowhere else, and a callback a client failed carries that
//! client's error on `CallbackFailed`. Once a callback is closed, any later signal of it is
//! refused.
//!
//! Why it matters: a workflow written to degrade gracefully when an approval never arrives is
//! killed instead when the lapse is raised as something the handler's `except` cannot name, and
//! a consumer of the history cannot tell "the external system went quiet" from "the whole
//! callback ran out of time" when both carry one error type.
//!
//! The rows differ along what the rule generalises over: which of the three endings the callback
//! reaches, and which of its two windows was the one that closed it.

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
/// never held. Generous: it bounds a loop that polls, so a loaded host is waited for rather than
/// failed.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long between two looks of such a loop.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The `ExecutionStatus` values this suite reads.
const RUNNING: &str = "RUNNING";
const SUCCEEDED: &str = "SUCCEEDED";

/// The `EventType` values a callback's own history events carry.
const CALLBACK_STARTED: &str = "CallbackStarted";
const CALLBACK_SUCCEEDED: &str = "CallbackSucceeded";
const CALLBACK_FAILED: &str = "CallbackFailed";
const CALLBACK_TIMED_OUT: &str = "CallbackTimedOut";

/// The error types the SERVICE names the two windows with, which is what the waiting handler is
/// told and what `CallbackTimedOutDetails$Error` reports.
const HEARTBEAT_LAPSED: &str = "Callback.Heartbeat";
/// See [`HEARTBEAT_LAPSED`].
const WINDOW_CLOSED: &str = "Callback.Timeout";

/// What a caller signalling a callback that is no longer open is told.
const CALLBACK_CLOSED: &str = "The callback is either timed out or already completed";
/// The modelled error that refusal carries.
const CALLBACK_TIMEOUT_EXCEPTION: &str = "CallbackTimeoutException";

/// The window every row configures as the one that must NOT close its callback.
const LONG_WINDOW: u64 = 600;
/// The window a row under test closes on: the one limit each row is about, so it is the one
/// span here that is short.
const SHORT_WINDOW: u64 = 2;

/// The handler every row runs: it MINTS a callback with the windows the event names, waits for
/// it, and catches the model's one callback error — whichever way the callback ended — so what
/// the wait came to is read back off the execution's own `Result`.
const CALLBACK_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution
from aws_durable_execution_sdk_python.config import CallbackConfig
from aws_durable_execution_sdk_python.exceptions import CallbackError


@durable_execution
def lambda_handler(event, context):
    callback = context.create_callback(
        config=CallbackConfig(
            timeout=Duration.from_seconds(event["timeout_seconds"]),
            heartbeat_timeout=Duration.from_seconds(event["heartbeat_timeout_seconds"]),
            name=event["name"],
        )
    )
    try:
        answered = callback.result()
    except CallbackError as error:
        return {"outcome": "lapsed", "class": type(error).__name__, "detail": str(error)}
    return {"outcome": "answered", "answered": answered}
"#;

/// One row: the windows the callback is configured with, whether a client fails it, and what the
/// history must then carry for it.
struct Row {
    case: &'static str,
    /// `CallbackOptions$TimeoutSeconds`.
    timeout_seconds: u64,
    /// `CallbackOptions$HeartbeatTimeoutSeconds`, and 0 for heartbeats disabled.
    heartbeat_timeout_seconds: u64,
    /// Whether a client FAILS the callback rather than letting a window close it.
    failed_by_a_client: bool,
    /// The event the callback's own ending is recorded as.
    event: &'static str,
    /// The `ErrorType` that event's error carries.
    error_type: &'static str,
}

/// The class the rule covers.
const ROWS: &[Row] = &[
    Row {
        case: "the heartbeat window closes it inside its own timeout",
        timeout_seconds: LONG_WINDOW,
        heartbeat_timeout_seconds: SHORT_WINDOW,
        failed_by_a_client: false,
        event: CALLBACK_TIMED_OUT,
        error_type: HEARTBEAT_LAPSED,
    },
    Row {
        case: "its own timeout closes it with heartbeats disabled",
        timeout_seconds: SHORT_WINDOW,
        heartbeat_timeout_seconds: 0,
        failed_by_a_client: false,
        event: CALLBACK_TIMED_OUT,
        error_type: WINDOW_CLOSED,
    },
    Row {
        case: "a client fails it while both windows are still open",
        timeout_seconds: LONG_WINDOW,
        heartbeat_timeout_seconds: LONG_WINDOW,
        failed_by_a_client: true,
        event: CALLBACK_FAILED,
        error_type: "ApprovalDeclined",
    },
];

/// The name every row's callback is given, which its events report.
const CALLBACK_NAME: &str = "await-the-approval";

/// A .zip deployment package holding [`CALLBACK_HANDLER`] as the handler's module.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(CALLBACK_HANDLER.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A durable function running [`CALLBACK_HANDLER`], brought to the state an invocation needs.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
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
            "Code": { "ZipFile": zip_file(&package()) },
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
    event: &Value,
) -> String {
    let invoked = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        &[
            (NAME_HEADER, "awaiting".to_string()),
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

/// The history of `arn`, as the document `GetDurableExecutionHistory` answers.
async fn history_of(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Value> {
    let read = json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history",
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
    read.json()["Events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The execution `arn` as it reads right now.
async fn read_execution(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let read = json_call(
        router,
        "GET",
        &format!("/2025-12-01/durable-executions/{}", arn.replace('/', "%2F")),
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

/// The id of the callback the handler minted, off the `CallbackStarted` event the history took —
/// looked for again until the event is there or [`PATIENCE`] runs out, because the RUN mints it.
async fn callback_id(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let deadline = Instant::now() + PATIENCE;
    let mut last = Vec::new();
    while Instant::now() < deadline {
        last = history_of(router, case, arn).await;
        let started = last
            .iter()
            .find(|event| event["EventType"].as_str() == Some(CALLBACK_STARTED))
            .cloned();
        if let Some(started) = started {
            let minted = started["CallbackStartedDetails"]["CallbackId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !minted.is_empty(),
                "case {case:?}: the CallbackStarted event carries the callback's own id, got \
                 {started}"
            );
            assert_eq!(
                started["Name"].as_str(),
                Some(CALLBACK_NAME),
                "case {case:?}: the event reports the name the callback was given, got {started}"
            );
            return minted;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: expected the handler to mint a callback, got {last:?}");
}

/// The execution `arn` once it has SETTLED, looked for again until it has or [`PATIENCE`] runs
/// out.
async fn settled(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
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

/// `SendDurableExecutionCallbackSuccess` on one callback, carrying an empty result.
async fn send_success(router: &MultiServiceRouter, callback_id: &str) -> Answer {
    send(
        router,
        "POST",
        &format!("{CALLBACKS_URI}/{callback_id}/succeed"),
        "application/octet-stream",
        b"{}".to_vec(),
        &[],
    )
    .await
}

/// `SendDurableExecutionCallbackFailure` on one callback, carrying the client's own error.
/// `Error` is the operation's `@httpPayload`, so the error object IS the body.
async fn send_failure(router: &MultiServiceRouter, callback_id: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{CALLBACKS_URI}/{callback_id}/fail"),
        &json!({ "ErrorType": "ApprovalDeclined", "ErrorMessage": "the approver said no" }),
    )
    .await
}

/// RULE: every way a callback ends badly reaches the waiting handler as the model's one callback
/// error, so a handler that catches it returns normally and its execution succeeds; the history
/// names the ending and, for a lapse, WHICH window closed the callback; and a closed callback
/// takes no further signal.
#[tokio::test]
async fn a_callback_that_ended_badly_reaches_the_handler_as_one_error_class() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("durable-callback-family-{index}");
        given_function(&router, &engine, case, &function).await;
        let arn = start_execution(
            &router,
            case,
            &function,
            &json!({
                "timeout_seconds": row.timeout_seconds,
                "heartbeat_timeout_seconds": row.heartbeat_timeout_seconds,
                "name": CALLBACK_NAME,
            }),
        )
        .await;

        // The handler minted its callback and is waiting on it: the history carries the id a
        // client signals it by.
        let callback = callback_id(&router, case, &arn).await;
        if row.failed_by_a_client {
            let failed = send_failure(&router, &callback).await;
            assert_eq!(
                failed.status,
                200,
                "case {case:?}: failing an open callback must be accepted, got {} {}",
                failed.status,
                String::from_utf8_lossy(&failed.body)
            );
        }

        // The handler CAUGHT what its wait came to, so the execution succeeded.
        let reported = settled(&router, case, &arn).await;
        assert_eq!(
            reported["Status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: the handler catches the model's callback error, so the execution \
             succeeds, got {reported}"
        );
        let result = reported["Result"]
            .as_str()
            .map(|text| serde_json::from_str(text).unwrap_or(Value::Null))
            .unwrap_or(Value::Null);
        assert_eq!(
            result["outcome"].as_str(),
            Some("lapsed"),
            "case {case:?}: expected the handler's own compensating path, got {result}"
        );

        // The HISTORY names the ending: the callback that started, then the one event its
        // ending is, carrying the error type that ending carries — and neither of the other two
        // closing events.
        let recorded = history_of(&router, case, &arn).await;
        let of_callback: Vec<&Value> = recorded
            .iter()
            .filter(|event| {
                event["EventType"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("Callback"))
            })
            .collect();
        let kinds: Vec<&str> = of_callback
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            kinds,
            vec![CALLBACK_STARTED, row.event],
            "case {case:?}: expected the callback to start and then end once, got {of_callback:?}"
        );
        assert!(
            !kinds.contains(&CALLBACK_SUCCEEDED),
            "case {case:?}: a callback nothing completed records no success, got {kinds:?}"
        );
        let ending = of_callback.last().cloned().cloned().unwrap_or(Value::Null);
        let details = match row.event {
            CALLBACK_TIMED_OUT => "CallbackTimedOutDetails",
            _ => "CallbackFailedDetails",
        };
        assert_eq!(
            ending[details]["Error"]["Payload"]["ErrorType"].as_str(),
            Some(row.error_type),
            "case {case:?}: expected the ending to name {:?}, got {ending}",
            row.error_type
        );
        assert_eq!(
            ending["Name"].as_str(),
            Some(CALLBACK_NAME),
            "case {case:?}: every event of one callback carries its name, got {ending}"
        );

        // …and the callback is CLOSED: a later signal of it is refused, whichever way it ended.
        let late = send_success(&router, &callback).await;
        assert_eq!(
            (
                late.status,
                late.error_code().contains(CALLBACK_TIMEOUT_EXCEPTION),
                late.string("message")
                    .or_else(|| late.string("Message"))
                    .unwrap_or_default(),
            ),
            (400, true, CALLBACK_CLOSED.to_string()),
            "case {case:?}: expected 400 {CALLBACK_TIMEOUT_EXCEPTION} / {CALLBACK_CLOSED:?}, got \
             {} {}",
            late.status,
            String::from_utf8_lossy(&late.body)
        );
    }
}
