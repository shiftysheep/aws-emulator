// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the INVOCATION CONTEXT a durable Python handler reaches through the
//! durable one.
//!
//! The rule under test: `@durable_execution` hands the handler the DURABLE context in place of
//! the invocation's own, so the durable context exposes the context object it wraps under the
//! name the durable programming model gives it — `context.lambda_context` — beside the members
//! it passes through one at a time (`aws_request_id`, `invoked_function_arn`,
//! `get_remaining_time_in_millis()`). Before this held, every handler written against that
//! contract failed on its first access with `AttributeError`, so the execution ended `FAILED`
//! and no durable step of it completed.
//!
//! The rows differ along what the rule generalises over: WHERE in the execution the context is
//! read (the handler itself, a STEP's own work, a CHILD CONTEXT's work — each of which is handed
//! a durable context of its own), and WHICH member of the invocation context is read through it.

use std::io::Write as _;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The header the request id of an invocation is reported on, which the handler reads off the
/// context it was handed.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The `ExecutionStatus` a run that returned leaves the execution in.
const SUCCEEDED: &str = "SUCCEEDED";

/// The module every package here holds its handler in, and the `Handler` naming it.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` every function here runs under, in seconds: inside the
/// span one invocation of a function may run, so these invocations are served synchronously.
const EXECUTION_TIMEOUT: u64 = 900;

/// The function `Timeout`, in seconds: generous against a handler that only reads its context.
const FUNCTION_TIMEOUT: u64 = 30;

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
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package(source)) },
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

/// `GetDurableExecution` on `arn`. The label is not greedy, so the ARN's slashes are
/// percent-encoded in the path exactly as an SDK encodes them.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2025-12-01/durable-executions/{}", arn.replace('/', "%2F")),
        &Value::Null,
    )
    .await
}

/// A handler that reads the invocation context through `context.lambda_context`.
const HANDLER_READS_IT: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


def _reading(lambda_context, function):
    return {
        "request_id": lambda_context.aws_request_id,
        "function_name": lambda_context.function_name,
        "arn_names_the_function": lambda_context.invoked_function_arn.endswith(function),
        "remaining_is_positive": lambda_context.get_remaining_time_in_millis() > 0,
    }


@durable_execution
def lambda_handler(event, context):
    return _reading(context.lambda_context, event["function"])
"#;

/// A handler whose STEP's own work reads it, through the durable context that work is called
/// with.
const A_STEP_READS_IT: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step
def read_the_context(context, function):
    lambda_context = context.lambda_context
    return {
        "request_id": lambda_context.aws_request_id,
        "function_name": lambda_context.function_name,
        "arn_names_the_function": lambda_context.invoked_function_arn.endswith(function),
        "remaining_is_positive": lambda_context.get_remaining_time_in_millis() > 0,
    }


@durable_execution
def lambda_handler(event, context):
    return context.step(read_the_context, event["function"])
"#;

/// A handler whose CHILD CONTEXT's work reads it: a child wraps the same invocation, so it
/// reaches the same context object.
const A_CHILD_CONTEXT_READS_IT: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


def read_the_context(context, function):
    lambda_context = context.lambda_context
    return {
        "request_id": lambda_context.aws_request_id,
        "function_name": lambda_context.function_name,
        "arn_names_the_function": lambda_context.invoked_function_arn.endswith(function),
        "remaining_is_positive": lambda_context.get_remaining_time_in_millis() > 0,
    }


@durable_execution
def lambda_handler(event, context):
    return context.run_in_child_context(read_the_context, event["function"])
"#;

/// RULE: the durable context exposes the invocation context as `lambda_context`, wherever in
/// the execution it is read, and the execution runs to `SUCCEEDED`.
#[tokio::test]
async fn a_durable_handler_reaches_the_invocation_context_as_lambda_context() {
    let rows: &[(&str, &str)] = &[
        ("the handler itself", HANDLER_READS_IT),
        ("a step's own work", A_STEP_READS_IT),
        ("a child context's work", A_CHILD_CONTEXT_READS_IT),
    ];

    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, (case, source)) in rows.iter().enumerate() {
        let function = format!("lambda-context-{index}");
        create_durable_function(&router, &engine, &function, source).await;
        let invoked = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({ "function": function.clone() }))
                .expect("the event serializes"),
            &[(NAME_HEADER, format!("exec-{index}"))],
        )
        .await;
        assert_eq!(
            invoked.status,
            200,
            "case {case:?}: expected 200 from Invoke, got {} {}",
            invoked.status,
            String::from_utf8_lossy(&invoked.body)
        );
        assert_eq!(
            invoked.header("x-amz-function-error"),
            None,
            "case {case:?}: the handler must not fault, got {}",
            String::from_utf8_lossy(&invoked.body)
        );
        let request_id = invoked.header(REQUEST_ID_HEADER).unwrap_or_default();
        assert_eq!(
            invoked.json(),
            json!({
                "request_id": request_id,
                "function_name": function.clone(),
                "arn_names_the_function": true,
                "remaining_is_positive": true,
            }),
            "case {case:?}: expected the invocation's own context members, got {}",
            String::from_utf8_lossy(&invoked.body)
        );

        // ... and the execution the invocation started ran to its successful terminal status,
        // which a handler that raised on its first access never reaches.
        let arn = invoked.header(ARN_HEADER).unwrap_or_else(|| {
            panic!("case {case:?}: an invocation of a durable function answers an execution ARN")
        });
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            read.json()["Status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: expected the execution to reach {SUCCEEDED}, got {}",
            String::from_utf8_lossy(&read.body)
        );
    }
}
