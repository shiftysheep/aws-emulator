// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a DURABLE function's handler answers, over real HTTP requests
//! through the router: `CreateFunction`, `Invoke`, `GetDurableExecution` and
//! `GetDurableExecutionHistory`.
//!
//! The RULE asserted over the table below: **a durable function's handler does not answer the
//! caller of `Invoke` — it answers the durable RUNTIME, with an envelope naming the outcome of the
//! EXECUTION (`Status`) and the result that outcome carries (`Result`), the two members every read
//! of the execution reports them under. So the service settles the execution on the outcome the
//! envelope names and answers the invoker the RESULT it carries, never the envelope: a
//! `SUCCEEDED` envelope answers its result as the payload and leaves the execution `SUCCEEDED`
//! carrying it, a `FAILED` one answers that failure's error document under the `FunctionError`
//! signal and leaves the execution `FAILED` carrying the error, and an answer that is NOT such an
//! envelope is the handler's own value and is answered exactly as it is.**
//!
//! Sources: `smithy_query(query="operation", operation="GetDurableExecution")` for the two members
//! (`Status`, one of `ExecutionStatus`, and `Result`, "the JSON result returned by the durable
//! execution if it completed successfully") and `smithy_query(query="shape",
//! shape="ExecutionStatus")` for the statuses a run can settle an execution on.
//!
//! The rows differ along what the rule generalises over: the outcome the envelope names, the form
//! of the result it carries (a JSON document, text that is no document at all, none at all), an
//! envelope that names an error, and — the other side of the rule — an answer that only LOOKS like
//! one (a document carrying a member no envelope has) and the same envelope-shaped answer from a
//! function that is not durable at all, each of which is answered verbatim.
//!
//! Every row runs ONE handler, which answers the document its own event names, so the whole table
//! costs the two execution environments its two functions need rather than one per row.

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

/// The `ExecutionStatus` values this suite asserts on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";
/// See [`SUCCEEDED`].
const FAILED: &str = "FAILED";

/// The `EventType` values a terminal transition is recorded as
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_EXECUTION_SUCCEEDED: &str = "ExecutionSucceeded";
/// See [`EVENT_EXECUTION_SUCCEEDED`].
const EVENT_EXECUTION_FAILED: &str = "ExecutionFailed";

/// The module every package here holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` the durable function runs under, in seconds: far longer
/// than anything a row takes, so no row's execution times out, and inside the span one
/// invocation of a function may run — a version whose execution may outlast that span takes
/// asynchronous invocations only, and every row here invokes synchronously.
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

/// A function running [`ANSWERS_THE_EVENTS_DOCUMENT`], durable when `durable`, brought to the
/// state an invocation needs.
async fn create_handler_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    durable: bool,
) {
    let mut request = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "Timeout": FUNCTION_TIMEOUT,
        "Code": { "ZipFile": zip_file(&package(ANSWERS_THE_EVENTS_DOCUMENT)) },
    });
    if durable {
        request["DurableConfig"] = json!({ "ExecutionTimeout": EXECUTION_TIMEOUT });
    }
    let created = create_function(router, &request).await;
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

/// One row: the document the handler answers, and what the invoker and a read of the execution
/// must then report.
struct EnvelopeRow {
    case: &'static str,
    /// The document the handler answers the durable runtime with.
    answer: fn() -> Value,
    /// The payload bytes the invocation must answer.
    payload: &'static str,
    /// The `FunctionError` the answer must carry, if any.
    function_error: Option<&'static str>,
    /// The `Status` a read of the execution must report.
    status: &'static str,
    /// The `Result` it must report.
    result: Option<&'static str>,
    /// The `ErrorMessage` of the error it must report, if any.
    error_message: Option<&'static str>,
    /// The `EventType` its history must end with.
    last_event: &'static str,
}

/// The rows: one per form of the answer the rule covers.
fn envelope_rows() -> Vec<EnvelopeRow> {
    vec![
        EnvelopeRow {
            case: "an envelope naming SUCCEEDED with a JSON document as its result",
            answer: || json!({ "Status": SUCCEEDED, "Result": r#"{"ticket":"t-1","paid":true}"# }),
            payload: r#"{"ticket":"t-1","paid":true}"#,
            function_error: None,
            status: SUCCEEDED,
            result: Some(r#"{"ticket":"t-1","paid":true}"#),
            error_message: None,
            last_event: EVENT_EXECUTION_SUCCEEDED,
        },
        EnvelopeRow {
            case: "an envelope whose result is text that is no document at all",
            answer: || json!({ "Status": SUCCEEDED, "Result": "all done" }),
            payload: "all done",
            function_error: None,
            status: SUCCEEDED,
            result: Some("all done"),
            error_message: None,
            last_event: EVENT_EXECUTION_SUCCEEDED,
        },
        EnvelopeRow {
            case: "an envelope naming SUCCEEDED and carrying no result at all",
            answer: || json!({ "Status": SUCCEEDED }),
            payload: "",
            function_error: None,
            status: SUCCEEDED,
            result: None,
            error_message: None,
            last_event: EVENT_EXECUTION_SUCCEEDED,
        },
        EnvelopeRow {
            case: "an envelope naming FAILED with the error the execution failed with",
            answer: || {
                json!({
                    "Status": FAILED,
                    "Error": { "errorType": "ValueError", "errorMessage": "the card was declined" },
                })
            },
            payload: r#"{"errorMessage":"the card was declined","errorType":"ValueError"}"#,
            function_error: Some(UNHANDLED),
            status: FAILED,
            result: None,
            error_message: Some("the card was declined"),
            last_event: EVENT_EXECUTION_FAILED,
        },
        EnvelopeRow {
            case: "an answer that only looks like an envelope, carrying a member no envelope has",
            answer: || json!({ "Status": SUCCEEDED, "ticket": "t-2" }),
            // The python runtime answers the handler's own document as that runtime renders it.
            payload: r#"{"Status": "SUCCEEDED", "ticket": "t-2"}"#,
            function_error: None,
            status: SUCCEEDED,
            result: Some(r#"{"Status": "SUCCEEDED", "ticket": "t-2"}"#),
            error_message: None,
            last_event: EVENT_EXECUTION_SUCCEEDED,
        },
    ]
}

/// RULE: the invoker of a durable function reads the RESULT the execution came to, which its
/// handler reported in the envelope naming that outcome — and the execution itself reaches the
/// status that envelope names, carrying that result or that error.
#[tokio::test]
async fn a_durable_handlers_envelope_settles_its_execution_and_answers_its_result() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-envelope";
    create_handler_function(&router, &engine, function, true).await;

    for (index, row) in envelope_rows().iter().enumerate() {
        let execution = format!("envelope-{index}");
        let answered = invoke(
            &router,
            function,
            &execution,
            &json!({ "answer": (row.answer)() }),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                answered.header(FUNCTION_ERROR_HEADER).as_deref()
            ),
            (200, row.function_error),
            "case {:?}: expected 200 and {:?} as the function error, got {} {:?} {}",
            row.case,
            row.function_error,
            answered.status,
            answered.header(FUNCTION_ERROR_HEADER),
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            String::from_utf8_lossy(&answered.body),
            row.payload,
            "case {:?}: expected the result the execution came to as the payload, got {}",
            row.case,
            String::from_utf8_lossy(&answered.body)
        );
        let arn = answered.header(ARN_HEADER).unwrap_or_else(|| {
            panic!(
                "case {:?}: an invocation of a durable function answers its execution's ARN",
                row.case
            )
        });

        // …and the EXECUTION reached the outcome that same envelope named.
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            (
                read.status,
                read.string("Status"),
                read.string("Result"),
                read.json()
                    .pointer("/Error/ErrorMessage")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            ),
            (
                200,
                Some(row.status.to_string()),
                row.result.map(str::to_string),
                row.error_message.map(str::to_string),
            ),
            "case {:?}: expected the outcome the envelope named, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        // …and its history ends with the transition that outcome is.
        let recorded = events(&router, &arn).await;
        let types: Vec<&str> = recorded
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            types.last().copied(),
            Some(row.last_event),
            "case {:?}: expected the history to end with {}, got {types:?}",
            row.case,
            row.last_event
        );
    }

    // The other side of the rule: the envelope is the DURABLE runtime's protocol, so the same
    // answer from a function that is not durable is one function's own value and is answered
    // exactly as it is.
    let case = "an envelope-shaped answer from a function that is not durable";
    let plain = "plain-envelope-shaped";
    create_handler_function(&router, &engine, plain, false).await;
    let envelope = json!({ "Status": SUCCEEDED, "Result": r#"{"ticket":"t-3"}"# });
    let answered = invoke(&router, plain, "unused", &json!({ "answer": envelope.clone() })).await;
    assert_eq!(
        (answered.status, answered.header(ARN_HEADER)),
        (200, None),
        "case {case:?}: an invocation of a function that is not durable starts no execution, got \
         {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    assert_eq!(
        answered.json(),
        envelope,
        "case {case:?}: expected the handler's own value as the answer, got {}",
        String::from_utf8_lossy(&answered.body)
    );
}
