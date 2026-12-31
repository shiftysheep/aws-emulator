// SPDX-License-Identifier: CC0-1.0

//! What a CHAINED INVOCATION of a DURABLE function comes to, and the history event that
//! outcome is recorded as.
//!
//! RULE: a chained invocation of a durable function IS the durable execution it started, so the
//! terminal status of that execution is the outcome of the invocation: `SUCCEEDED` answers the
//! invoking handler the result the invoked run produced, and `FAILED`, `TIMED_OUT` and
//! `STOPPED` each FAIL the chained invocation in the invoking handler and are recorded in its
//! history as that status's own event — `ChainedInvokeFailed`, `ChainedInvokeTimedOut` and
//! `ChainedInvokeStopped`, three distinct `EventType`s over three distinct details shapes —
//! each carrying the error object the invoked execution ended with, which is an empty object
//! for one that ended carrying none.
//!
//! The rows differ along what the rule generalises over: the terminal status the invoked
//! execution reached (it returned, its handler raised, its own `ExecutionTimeout` ended it, a
//! caller stopped it) and whether the stop that ended it carried an error payload.
//!
//! Every row drives real HTTP requests through the router and RUNS handlers: the invoked
//! function's own run is what reaches each terminal status, so no status asserted here was
//! written by the test.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer,
};

/// Where `Invoke` is bound (`POST /2015-03-31/functions/{FunctionName}/invocations`).
const INVOCATIONS_URI: &str = "/2015-03-31/functions";

/// The response header `Invoke$DurableExecutionArn` is bound to.
const DURABLE_EXECUTION_ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The runtime these functions run, and the entry the package writes their source at.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The model's `EventType` values this suite asserts on, from `smithy_query(query="shape",
/// shape="EventType")`.
const EVENT_CHAINED_INVOKE_SUCCEEDED: &str = "ChainedInvokeSucceeded";
const EVENT_CHAINED_INVOKE_FAILED: &str = "ChainedInvokeFailed";
const EVENT_CHAINED_INVOKE_TIMED_OUT: &str = "ChainedInvokeTimedOut";
const EVENT_CHAINED_INVOKE_STOPPED: &str = "ChainedInvokeStopped";

/// The `ExecutionTimeout` the TARGET of the timed-out row runs under, in seconds: the model's
/// own minimum (`DurableConfig$ExecutionTimeout`, `@range(min: 1, max: 31622400)`), so the
/// shortest wait a handler can take already outruns it.
const BRIEF_EXECUTION_TIMEOUT: i64 = 1;

/// The `ExecutionTimeout` every other execution here runs under, in seconds: far above what a
/// run of these handlers takes, so no row's outcome is decided by how fast this host happens to
/// be running, and inside the span one invocation of a function may run — a version whose
/// execution may outlast that span takes asynchronous invocations only, and the rows here are
/// invoked synchronously.
const AMPLE_EXECUTION_TIMEOUT: i64 = 900;

/// How long the target of the timed-out row waits, in seconds: longer than the
/// `ExecutionTimeout` its function bounds it to, so the execution's own timeout is what ends
/// it.
const OUTRUNNING_WAIT: i64 = BRIEF_EXECUTION_TIMEOUT + 2;

/// The error a STOP carries in the row that stops its own execution with one.
const STOP_ERROR_TYPE: &str = "StoppedByOperator";
/// See [`STOP_ERROR_TYPE`].
const STOP_ERROR_MESSAGE: &str = "stopped while it was running";

/// The TARGET: a durable function that, as the event asks, returns a value, raises, waits past
/// its own `ExecutionTimeout`, or STOPS its own execution — through the very
/// `StopDurableExecution` a client calls, addressed at the execution handle the durable event
/// carries.
const TARGET_SOURCE: &str = r#"
import boto3

from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    mode = event.get("mode")
    if mode == "raise":
        raise RuntimeError("the invoked handler raised")
    if mode == "wait":
        context.wait(event["seconds"])
    if mode in ("stop", "stop-bare"):
        asked = {"DurableExecutionArn": event["DurableExecutionArn"], "Error": {}}
        if mode == "stop":
            asked["Error"] = {
                "ErrorType": event["errorType"],
                "ErrorMessage": event["errorMessage"],
            }
        boto3.client("lambda").stop_durable_execution(**asked)
    return {"target": mode or "returned"}
"#;

/// The CALLER: a durable function that takes ONE chained invocation of the target the event
/// names and reports what that invocation came to — the value it answered, or the class of the
/// error it raised. Nothing here is composed: the report is read off the operation itself.
const CALLER_SOURCE: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    try:
        answered = context.invoke(
            function_name=event["target"],
            payload=event["event"],
            name="chained",
        )
    except Exception as error:
        return {"chained": type(error).__name__}
    return {"chained": "returned", "answer": answered}
"#;

/// The body of one answer as text, for a failure message.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// `GetDurableExecutionHistory` on the execution `arn` addresses. The label is not greedy, so
/// the slashes the ARN carries are percent-encoded in the path, exactly as an SDK encodes them.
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

/// One synchronous `Invoke` of `name` carrying `event`.
async fn invoke(router: &MultiServiceRouter, name: &str, event: &Value) -> Answer {
    send(
        router,
        "POST",
        &format!("{INVOCATIONS_URI}/{name}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the test event must serialize"),
        &[],
    )
    .await
}

/// Create the durable function `name` running `source`, bounded by `timeout` seconds.
async fn given_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
    timeout: i64,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": crate::function_lifecycle::ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            // Far above what one of these runs takes, so no row's outcome is decided by how
            // fast this host happens to be running.
            "Timeout": 120,
            "MemorySize": 512,
            "Code": { "ZipFile": zip_file(&crate::synchronous_invoke_run::package(source)) },
            "DurableConfig": { "ExecutionTimeout": timeout },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        text(&created)
    );
    make_activation_due(engine);
}

/// The events of one execution's history, by `EventType`, in the order they were recorded.
fn event_types(answer: &Answer) -> Vec<String> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| {
            event
                .get("EventType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The details member `member` of the one event of `event_type` the history carries.
fn details_of(answer: &Answer, event_type: &str, member: &str) -> Option<Value> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|event| event.get("EventType").and_then(Value::as_str) == Some(event_type))
        .and_then(|event| event.get(member).cloned())
}

/// One row: what the invoked execution does, and therefore what the invocation came to.
struct Chained {
    case: &'static str,
    /// The event the caller hands the chained invocation, beyond the mode itself.
    mode: &'static str,
    /// Whether the target of this row is the one bounded by the brief `ExecutionTimeout`.
    brief: bool,
    /// What the caller must report for the invocation: the value the target answered, or the
    /// class of the error the operation raised.
    chained: &'static str,
    /// The event the caller's history must carry for the invocation.
    event: &'static str,
    /// The error payload that event's details must carry, as JSON.
    payload: fn() -> Value,
}

/// The rows, differing along the terminal status the invoked execution reached and whether the
/// stop that ended it carried an error payload.
const ROWS: &[Chained] = &[
    Chained {
        case: "an execution that returned",
        mode: "value",
        brief: false,
        chained: "returned",
        event: EVENT_CHAINED_INVOKE_SUCCEEDED,
        payload: no_payload,
    },
    Chained {
        case: "an execution whose handler raised",
        mode: "raise",
        brief: false,
        chained: "CallableRuntimeError",
        event: EVENT_CHAINED_INVOKE_FAILED,
        payload: raised_payload,
    },
    Chained {
        case: "an execution its own ExecutionTimeout ended",
        mode: "wait",
        brief: true,
        chained: "CallableRuntimeError",
        event: EVENT_CHAINED_INVOKE_TIMED_OUT,
        payload: timed_out_payload,
    },
    Chained {
        case: "an execution a caller stopped with an error payload",
        mode: "stop",
        brief: false,
        chained: "CallableRuntimeError",
        event: EVENT_CHAINED_INVOKE_STOPPED,
        payload: stopped_payload,
    },
    Chained {
        case: "an execution a caller stopped naming no error payload",
        mode: "stop-bare",
        brief: false,
        chained: "CallableRuntimeError",
        event: EVENT_CHAINED_INVOKE_STOPPED,
        payload: bare_payload,
    },
];

/// The row that asserts no payload at all: the invocation ANSWERED, so its event carries the
/// result rather than an error.
fn no_payload() -> Value {
    Value::Null
}

/// The error payload the event of an execution stopped with no error object carries: the
/// envelope with none inside it.
fn bare_payload() -> Value {
    json!({})
}

/// The error payload the event of a raised handler carries: the error document that run's own
/// runtime produced, which is the error the execution ended with.
fn raised_payload() -> Value {
    json!({
        "ErrorType": "RuntimeError",
        "ErrorMessage": "the invoked handler raised",
    })
}

/// The error payload the event of a timed-out execution carries: the error of the OPERATION
/// that timed out — the chained invocation — naming the operation's own type and the span the
/// invoked execution was bounded to, rather than the sentence that execution itself ended with.
fn timed_out_payload() -> Value {
    json!({
        "ErrorType": "ChainedInvoke.Timeout",
        "ErrorMessage":
            format!("CHAINED_INVOKE timed out after {BRIEF_EXECUTION_TIMEOUT} seconds."),
    })
}

/// The error payload the event of a stopped execution carries: the object the stop named.
fn stopped_payload() -> Value {
    json!({
        "ErrorType": STOP_ERROR_TYPE,
        "ErrorMessage": STOP_ERROR_MESSAGE,
    })
}

/// RULE: see the module header — the terminal status of the durable execution a chained
/// invocation started is that invocation's outcome, in the invoking handler and in its history
/// alike.
#[tokio::test]
async fn a_chained_invocation_comes_to_what_the_invoked_execution_came_to() {
    const CALLER: &str = "chain-caller";
    const TARGET: &str = "chain-target";
    const BRIEF_TARGET: &str = "chain-target-brief";

    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_durable_function(
        &router,
        &engine,
        CALLER,
        CALLER_SOURCE,
        AMPLE_EXECUTION_TIMEOUT,
    )
    .await;
    given_durable_function(
        &router,
        &engine,
        TARGET,
        TARGET_SOURCE,
        AMPLE_EXECUTION_TIMEOUT,
    )
    .await;
    given_durable_function(
        &router,
        &engine,
        BRIEF_TARGET,
        TARGET_SOURCE,
        BRIEF_EXECUTION_TIMEOUT,
    )
    .await;

    for row in ROWS {
        let case = row.case;
        let target = if row.brief { BRIEF_TARGET } else { TARGET };
        let answered = invoke(
            &router,
            CALLER,
            &json!({
                "target": target,
                "event": {
                    "mode": row.mode,
                    "seconds": OUTRUNNING_WAIT,
                    "errorType": STOP_ERROR_TYPE,
                    "errorMessage": STOP_ERROR_MESSAGE,
                },
            }),
        )
        .await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the caller's own invocation must be served, got {} {}",
            answered.status,
            text(&answered)
        );

        // What the chained invocation came to IN THE CALLER: the value the invoked execution
        // answered, or the error class the operation raised for one that did not answer.
        assert_eq!(
            answered.json().get("chained").and_then(Value::as_str),
            Some(row.chained),
            "case {case:?}: expected the caller to report {:?} for the chained invocation, got \
             {}",
            row.chained,
            text(&answered)
        );

        // ... and the event its HISTORY recorded for it, exactly one, carrying the error the
        // invoked execution ended with.
        let arn = answered
            .header(DURABLE_EXECUTION_ARN_HEADER)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the caller's invocation must answer its execution handle, \
                     got {}",
                    text(&answered)
                )
            });
        let recorded = history(&router, &arn).await;
        assert_eq!(
            recorded.status,
            200,
            "case {case:?}: the caller's history must be served, got {} {}",
            recorded.status,
            text(&recorded)
        );
        let types = event_types(&recorded);
        let terminal: Vec<&String> = types
            .iter()
            .filter(|held| held.starts_with("ChainedInvoke") && *held != "ChainedInvokeStarted")
            .collect();
        assert_eq!(
            terminal,
            vec![row.event],
            "case {case:?}: expected exactly one {:?} for the chained invocation, history was \
             {types:?}",
            row.event
        );

        let carried = (row.payload)();
        if carried.is_null() {
            continue;
        }
        let details = details_of(&recorded, row.event, &format!("{}Details", row.event))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the {:?} event must carry its own details, got {}",
                    row.event,
                    text(&recorded)
                )
            });
        assert_eq!(
            details.get("Error").and_then(|error| error.get("Payload")),
            Some(&carried),
            "case {case:?}: expected the error the invoked execution ended with, got {details}"
        );
        assert_eq!(
            details
                .get("Error")
                .and_then(|error| error.get("Truncated")),
            Some(&json!(false)),
            "case {case:?}: an error nothing cut is reported as untruncated, got {details}"
        );
    }
}
