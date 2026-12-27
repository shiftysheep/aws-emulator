// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH invocations a durable execution belongs to, and what a durable
//! handle addresses when the function it names is not a durable function.
//!
//! The rules asserted here, each over a table spanning its class:
//!
//! 1. **A durable execution is a resource of a DURABLE function** — one whose resolved
//!    configuration carries a `DurableConfig`, "configuration settings for durable functions".
//!    A `DurableExecutionName` names the execution such an invocation starts and makes no
//!    invocation durable, so a function that is not durable RUNS every invocation it is sent,
//!    however often one name is reused, and answers no `DurableExecutionArn` for any of them.
//! 2. **A `DurableExecutionArn` addresses no execution of a function that never started one**,
//!    and WHICH resource is missing follows from whether the handle's function part names a
//!    function this account holds: a function nobody created is the missing FUNCTION, while one
//!    this account holds that is not durable has simply started no such execution, so the
//!    missing resource is the EXECUTION.
//! 3. **Response streaming is not a way a durable function is invoked**, so an
//!    `InvokeWithResponseStream` against one is refused before the function is reached.
//! 4. **A synchronous invocation reports what the execution it started came to**, so one whose
//!    execution its own `ExecutionTimeout` ended answers `200`, the `Unhandled` function-error
//!    signal and that timeout's own error document — "this timeout applies to the entire durable
//!    execution, not individual function invocations".
//!
//! Every row drives real HTTP requests through the router, so what is asserted is the wire
//! behaviour: the status, the headers and the body each call answers, and what a read of the
//! function's executions reports afterwards.

use std::io::Write as _;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ACCOUNT,
    REGION, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `InvokeWithResponseStream` is bound
/// (`/2021-11-15/functions/{FunctionName}/response-streaming-invocations`).
const STREAMING_URI: &str = "/2021-11-15/functions";
/// See [`STREAMING_URI`].
const STREAMING_URI_SUFFIX: &str = "response-streaming-invocations";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";
/// The header `Invoke$FunctionError` is bound to.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// The module every package below holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The function `Timeout`, in seconds: generous against every row's own work.
const FUNCTION_TIMEOUT: u64 = 60;

/// The modelled errors the rows draw.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
/// See [`INVALID_PARAMETER`].
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The WHOLE sentence the durable-execution API date answers for a function it cannot resolve.
const FUNCTION_NOT_FOUND: &str = "Function not found";

/// The WHOLE sentence it answers for a handle whose function it DOES hold but which has started
/// no such execution.
const EXECUTION_NOT_FOUND: &str = "Durable Execution does not exist";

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

/// Create the function `name` running `source`, with `durable` as its `DurableConfig` when the
/// row gives one, and bring it to the state an invocation needs.
async fn create_runnable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
    durable: Option<Value>,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "Timeout": FUNCTION_TIMEOUT,
        "Code": { "ZipFile": zip_file(&package(source)) },
    });
    if let Some(config) = durable {
        body["DurableConfig"] = config;
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// One `Invoke` of `function`, naming `execution` when the row names one.
async fn invoke(
    router: &MultiServiceRouter,
    function: &str,
    execution: Option<&str>,
    payload: &Value,
) -> Answer {
    let headers: Vec<(&str, String)> = execution
        .map(|name| vec![(NAME_HEADER, name.to_string())])
        .unwrap_or_default();
    send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(payload).expect("the payload serializes"),
        &headers,
    )
    .await
}

/// `ListDurableExecutionsByFunction` on `function`.
async fn list_executions(router: &MultiServiceRouter, function: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2025-12-01/functions/{function}/durable-executions"),
        &Value::Null,
    )
    .await
}

/// A durable handle naming `function` at the unpublished version, with the execution name and
/// id a row carries — composed exactly as the member's own `@pattern` lays it out.
fn durable_handle(function: &str, execution: &str, id: &str) -> String {
    format!(
        "arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}:$LATEST\
         /durable-execution/{execution}/{id}"
    )
}

/// A handler that reports a value of its own and counts nothing: what it answers is how a row
/// tells one run from another.
const PLAIN_HANDLER: &str = r#"
def lambda_handler(event, context):
    return {"ran": event.get("run")}
"#;

/// A durable handler that waits past the `ExecutionTimeout` its function is configured with, so
/// the execution's own timeout falls due while the run is still going.
const SLOW_DURABLE_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]))
    return {"finished": True}
"#;

#[tokio::test]
async fn a_function_that_is_not_durable_runs_every_invocation_and_starts_no_execution() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "plain-named-execution";
    create_runnable_function(&router, &engine, function, PLAIN_HANDLER, None).await;

    // The rows differ along what the rule generalises over: whether the invocation names an
    // execution at all, and whether the name it names is one an earlier invocation already
    // used — which on a DURABLE function would de-duplicate or be refused.
    let rows: &[(&str, Option<&str>, i64)] = &[
        ("no execution named", None, 1),
        ("a name nothing used before", Some("reused-name"), 2),
        ("the same name again, with the same payload", Some("reused-name"), 3),
        ("the same name again, with another payload", Some("reused-name"), 4),
    ];

    for (case, execution, run) in rows {
        let answered = invoke(&router, function, *execution, &json!({ "run": run })).await;
        assert_eq!(
            (answered.status, answered.header(FUNCTION_ERROR_HEADER)),
            (200, None),
            "case {case:?}: the invocation must run the function, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        // Every invocation RAN: the answer is this run's own value rather than an earlier
        // run's result answered again.
        assert_eq!(
            answered.json(),
            json!({ "ran": run }),
            "case {case:?}: expected this run's own answer, got {}",
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            answered.header(ARN_HEADER),
            None,
            "case {case:?}: a function that is not durable answers no execution handle, got {:?}",
            answered.headers
        );
    }

    // …and nothing was registered: the function holds no durable execution to list.
    let listed = list_executions(&router, function).await;
    assert_eq!(
        (
            listed.status,
            listed.json()["DurableExecutions"].as_array().map(Vec::len)
        ),
        (200, Some(0)),
        "case \"after four invocations\": expected no execution at all, got {} {}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
}

#[tokio::test]
async fn a_handle_naming_a_function_that_started_no_execution_names_the_missing_resource() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let plain = "plain-read-under";
    let absent = "no-such-function-at-all";
    create_runnable_function(&router, &engine, plain, PLAIN_HANDLER, None).await;

    // The rows differ along the function the handle names, and so along WHICH resource the
    // handle fails to address: one this account HOLDS that is not a durable function, which has
    // started no such execution, and one nobody created, which is the missing function itself.
    let rows: &[(&str, &str, &str)] = &[
        (
            "a function this account holds that is not durable",
            plain,
            EXECUTION_NOT_FOUND,
        ),
        ("a function nobody created", absent, FUNCTION_NOT_FOUND),
    ];
    // …and along which operation is driven: every read and lifecycle move addressed by a
    // handle that models the not-found.
    let operations: &[(&str, &str, &str, Value)] = &[
        ("GetDurableExecution", "GET", "", Value::Null),
        ("GetDurableExecutionHistory", "GET", "/history", Value::Null),
        // The stop carries the `Error` it ends the execution with as its own payload, so it is
        // sent one.
        ("StopDurableExecution", "POST", "/stop", json!({})),
    ];

    for (case, function, missing) in rows {
        let handle = durable_handle(function, "an-execution", "0123456789abcdef0123456789abcdef");
        for (operation, method, suffix, body) in operations {
            let answered = json_call(
                &router,
                method,
                &format!(
                    "/2025-12-01/durable-executions/{}{suffix}",
                    handle.replace('/', "%2F")
                ),
                body,
            )
            .await;
            assert_eq!(
                answered.status,
                404,
                "case {operation} on {case:?}: expected 404, got {} {}",
                answered.status,
                String::from_utf8_lossy(&answered.body)
            );
            assert!(
                answered.error_code().contains(RESOURCE_NOT_FOUND),
                "case {operation} on {case:?}: expected {RESOURCE_NOT_FOUND}, got {:?}",
                answered.error_code()
            );
            let reported = answered.json();
            assert_eq!(
                reported
                    .get("Message")
                    .or_else(|| reported.get("message"))
                    .and_then(Value::as_str),
                Some(*missing),
                "case {operation} on {case:?}: expected {missing:?}, got \
                 {}",
                String::from_utf8_lossy(&answered.body)
            );
        }
    }
}

#[tokio::test]
async fn a_durable_function_serves_no_response_streaming_invocation() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let durable = "streaming-durable";
    let plain = "streaming-plain";
    create_runnable_function(
        &router,
        &engine,
        durable,
        PLAIN_HANDLER,
        Some(json!({ "ExecutionTimeout": 3_600 })),
    )
    .await;
    create_runnable_function(&router, &engine, plain, PLAIN_HANDLER, None).await;

    // The rows differ along what the rule generalises over: how the durable function is
    // configured (a configuration naming a timeout, and one naming no member of its own) and
    // the function that is not durable, which the same call serves.
    let bare = "streaming-durable-bare";
    create_runnable_function(&router, &engine, bare, PLAIN_HANDLER, Some(json!({}))).await;
    for (case, function) in [
        ("a durable configuration naming a timeout", durable),
        ("a durable configuration naming no member of its own", bare),
    ] {
        let answered = send(
            &router,
            "POST",
            &format!("{STREAMING_URI}/{function}/{STREAMING_URI_SUFFIX}"),
            "application/json",
            b"{}".to_vec(),
            &[],
        )
        .await;
        assert_eq!(
            answered.status,
            400,
            "case {case:?}: expected 400 from InvokeWithResponseStream, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        assert!(
            answered.error_code().contains(INVALID_PARAMETER),
            "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
            answered.error_code()
        );
    }

    // …while the same call against a function that is NOT durable is served, so what is refused
    // above is the durable configuration and not the entry point.
    let served = send(
        &router,
        "POST",
        &format!("{STREAMING_URI}/{plain}/{STREAMING_URI_SUFFIX}"),
        "application/json",
        b"{}".to_vec(),
        &[],
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case \"a function that is not durable\": expected 200, got {} {}",
        served.status,
        String::from_utf8_lossy(&served.body)
    );
}

#[tokio::test]
async fn a_synchronous_invocation_past_the_execution_timeout_reports_that_timeout() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // The rows differ along the `ExecutionTimeout` the execution runs under — the limit this
    // case tests, so it is the one span that is tight — while the handler's own wait and the
    // function's `Timeout` leave generous room past it.
    for (case, timeout_seconds) in [("a one-second timeout", 1), ("a two-second timeout", 2)] {
        let function = format!("durable-sync-timeout-{timeout_seconds}");
        create_runnable_function(
            &router,
            &engine,
            &function,
            SLOW_DURABLE_HANDLER,
            Some(json!({ "ExecutionTimeout": timeout_seconds })),
        )
        .await;
        let answered = invoke(
            &router,
            &function,
            Some("past-its-timeout"),
            &json!({ "wait_seconds": timeout_seconds + 2 }),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                answered.header(FUNCTION_ERROR_HEADER).as_deref()
            ),
            (200, Some("Unhandled")),
            "case {case:?}: an execution its own timeout ended is the unhandled failure of the \
             invocation, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            answered.json(),
            json!({
                "errorMessage": format!("Execution timed out after {timeout_seconds} seconds."),
            }),
            "case {case:?}: expected the timeout's own error document, got {}",
            String::from_utf8_lossy(&answered.body)
        );
        // …and the execution reports the same ending, so the answer is what the execution came
        // to rather than anything the invocation invented.
        let arn = answered.header(ARN_HEADER).unwrap_or_else(|| {
            panic!("case {case:?}: the invocation answers its execution's handle")
        });
        let read = json_call(
            &router,
            "GET",
            &format!(
                "/2025-12-01/durable-executions/{}",
                arn.replace('/', "%2F")
            ),
            &Value::Null,
        )
        .await;
        assert_eq!(
            (
                read.status,
                read.json()["Status"].as_str(),
                read.json()
                    .pointer("/Error/ErrorMessage")
                    .and_then(Value::as_str)
            ),
            (
                200,
                Some("TIMED_OUT"),
                Some(
                    format!("Execution timed out after {timeout_seconds} seconds.").as_str()
                )
            ),
            "case {case:?}: expected the execution to report the timeout it ended on, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}
