// SPDX-License-Identifier: CC0-1.0

//! What a durable execution that ended in FAILURE reports as its ERROR, over real HTTP requests
//! through the router: `CreateFunction`, `Invoke`, `GetDurableExecution` and
//! `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **the error a durable execution ended with is the
//! failure's own statement of itself, so a read of the execution reports EVERY member of it the
//! failure stated — the type, the message, the machine-readable data and the stack — and no
//! member it did not state.** A failure stated in the members the model gives that object
//! (`smithy_query(query="shape", shape="ErrorObject")`: `ErrorMessage`, `ErrorType`, `ErrorData`
//! and `StackTrace`) and the same failure stated under the spelling the handler's own runtime
//! writes an error document in are the one error they both are.
//!
//! Sources: `smithy_query(query="operation", operation="GetDurableExecution")` — `Error`, "error
//! information if the durable execution failed. This field is only present when the execution
//! status is FAILED, TIMED_OUT, or STOPPED", beside the required `Status` of `ExecutionStatus` —
//! and `smithy_query(query="shape", shape="ErrorObject")` for its four members.
//!
//! The rows differ along what the rule generalises over: which members of the error the failure
//! states, the spelling it states them under, the form of the stated error (an object, plain
//! text, none at all) and whether it carries a stack of frames.
//!
//! Every row runs ONE handler, which answers the document its own event names, so the whole
//! table costs the one execution environment its function needs rather than one per row.

use std::io::Write as _;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the durable-execution reads are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The header a run that FAILED is signalled by, and the value Lambda signals an error the
/// handler did not handle with.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";
/// See [`FUNCTION_ERROR_HEADER`].
const UNHANDLED: &str = "Unhandled";

/// The `ExecutionStatus` a run that failed settles its execution on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const FAILED: &str = "FAILED";

/// The `EventType` the terminal transition of a failed execution is recorded as
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_EXECUTION_FAILED: &str = "ExecutionFailed";

/// The module the package here holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` the durable function runs under, in seconds: far longer
/// than anything a row takes, so no row's execution ends at that timeout instead of at the
/// failure its handler stated.
const EXECUTION_TIMEOUT: u64 = 900;

/// The function `Timeout`, in seconds: generous against a handler that only answers a document.
const FUNCTION_TIMEOUT: u64 = 60;

/// The handler every row runs: it answers the document its own event names, so what the rows
/// differ along is that document and nothing about the code that answers it.
const ANSWERS_THE_EVENTS_DOCUMENT: &str = "def lambda_handler(event, context):\n\
     \x20   return event['answer']\n";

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

/// A durable function running [`ANSWERS_THE_EVENTS_DOCUMENT`], brought to the state an
/// invocation needs.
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
            "Code": { "ZipFile": zip_file(&package(ANSWERS_THE_EVENTS_DOCUMENT)) },
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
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

/// `Invoke` `function` synchronously with the event `event`, naming the execution `execution`.
async fn invoke(
    router: &MultiServiceRouter,
    function: &str,
    execution: &str,
    event: &Value,
) -> Answer {
    send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        &[(NAME_HEADER, execution.to_string())],
    )
    .await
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

/// The events the history of `arn` reports, in order.
async fn events(router: &MultiServiceRouter, arn: &str) -> Vec<Value> {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/history", arn.replace('/', "%2F")),
        &Value::Null,
    )
    .await
    .json()
    .get("Events")
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_default()
}

/// One row: the error the handler's failed outcome states, and the `Error` a read of the
/// execution must then report.
struct FailureRow {
    case: &'static str,
    /// The error the outcome the handler answers states, if any.
    stated: fn() -> Option<Value>,
    /// The `Error` a read of the execution must report: the members the failure stated, and
    /// none for one that stated nothing of itself.
    reported: fn() -> Value,
}

/// The rows: one per form the failure's own statement of itself takes.
fn failure_rows() -> Vec<FailureRow> {
    vec![
        FailureRow {
            case: "every member of the error object, as the model names them",
            stated: || {
                Some(json!({
                    "ErrorType": "PackingHalted",
                    "ErrorMessage": "label printer offline",
                    "ErrorData": "{\"attempt\":2,\"station\":\"pack-7\"}",
                    "StackTrace": ["lambda_function.py line 4", "packing.py line 18"],
                }))
            },
            reported: || {
                json!({
                    "ErrorType": "PackingHalted",
                    "ErrorMessage": "label printer offline",
                    "ErrorData": "{\"attempt\":2,\"station\":\"pack-7\"}",
                    "StackTrace": ["lambda_function.py line 4", "packing.py line 18"],
                })
            },
        },
        FailureRow {
            case: "the type and the message alone",
            stated: || {
                Some(json!({ "ErrorType": "ValueError", "ErrorMessage": "the card was declined" }))
            },
            reported: || {
                json!({ "ErrorType": "ValueError", "ErrorMessage": "the card was declined" })
            },
        },
        FailureRow {
            case: "the machine-readable data alone",
            stated: || Some(json!({ "ErrorData": "{\"reason\":\"SHORT_STOCK\"}" })),
            reported: || json!({ "ErrorData": "{\"reason\":\"SHORT_STOCK\"}" }),
        },
        FailureRow {
            case: "the same facts under the spelling a runtime's error document writes",
            stated: || {
                Some(json!({
                    "errorType": "KeyError",
                    "errorMessage": "'order'",
                    "errorData": "{\"seen\":[]}",
                    "stackTrace": ["lambda_function.py line 2"],
                }))
            },
            reported: || {
                json!({
                    "ErrorType": "KeyError",
                    "ErrorMessage": "'order'",
                    "ErrorData": "{\"seen\":[]}",
                    "StackTrace": ["lambda_function.py line 2"],
                })
            },
        },
        FailureRow {
            case: "an error stated as plain text, which carries no members of its own",
            stated: || Some(json!("the warehouse is closed")),
            reported: || json!({ "ErrorMessage": "the warehouse is closed" }),
        },
        FailureRow {
            case: "a failed outcome that states nothing of the failure at all",
            stated: || None,
            reported: || json!({}),
        },
    ]
}

/// RULE: a durable execution that ended in failure reports the error that failure stated, every
/// member of it and nothing more — in the `Error` member of a read of the execution and in the
/// `ExecutionFailed` event its history closes with.
#[tokio::test]
async fn a_failed_execution_reports_every_member_of_the_error_it_failed_with() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-failure-error";
    create_durable_function(&router, &engine, function).await;

    for (index, row) in failure_rows().iter().enumerate() {
        let execution = format!("failure-{index}");
        // The outcome the handler answers the durable runtime with: a FAILED one, stating the
        // error this row's failure carries.
        let mut outcome = json!({ "Status": FAILED });
        if let Some(stated) = (row.stated)() {
            outcome["Error"] = stated;
        }
        let answered = invoke(&router, function, &execution, &json!({ "answer": outcome })).await;
        assert_eq!(
            (
                answered.status,
                answered.header(FUNCTION_ERROR_HEADER).as_deref()
            ),
            (200, Some(UNHANDLED)),
            "case {:?}: expected 200 and {UNHANDLED:?} as the function error, got {} {:?} {}",
            row.case,
            answered.status,
            answered.header(FUNCTION_ERROR_HEADER),
            String::from_utf8_lossy(&answered.body)
        );
        let arn = answered.header(ARN_HEADER).unwrap_or_else(|| {
            panic!(
                "case {:?}: an invocation of a durable function answers its execution's ARN",
                row.case
            )
        });

        // The execution reports the failure it ended with, whole.
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            (
                read.status,
                read.string("Status"),
                read.json().get("Error").cloned(),
            ),
            (200, Some(FAILED.to_string()), Some((row.reported)())),
            "case {:?}: expected the error the failure stated, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        // …and so does the event its history closes with, which is the only record of what
        // happened to the execution.
        let recorded = events(&router, &arn).await;
        let last = recorded.last().cloned().unwrap_or(Value::Null);
        assert_eq!(
            (
                last["EventType"].as_str(),
                last.pointer("/ExecutionFailedDetails/Error/Payload").cloned(),
            ),
            (Some(EVENT_EXECUTION_FAILED), Some((row.reported)())),
            "case {:?}: expected the history to close with {EVENT_EXECUTION_FAILED} carrying \
             that same error, got {last}",
            row.case,
        );
    }
}
