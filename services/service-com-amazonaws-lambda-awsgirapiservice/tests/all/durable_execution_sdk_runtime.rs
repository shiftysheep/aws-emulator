// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DURABLE-EXECUTION programming model a Python handler is written
//! against: the `aws_durable_execution_sdk_python` module this runtime supplies.
//!
//! The rule under test: a managed `python3.x` runtime puts the durable-execution SDK on the
//! handler's import path, so a handler written the way a durable function is written —
//! decorated `@durable_execution`, waiting with `context.wait(Duration.from_seconds(…))`,
//! running a unit of work through `context.step(…)` — IMPORTS and RUNS, its own return value
//! is what the invocation answers and what the durable execution the invocation started
//! reports as its `Result`, and that execution reaches `SUCCEEDED`. Before this held, every
//! such handler failed at module import (`Runtime.ImportModuleError`) and so every execution
//! of a durable function ended `FAILED` — no durable execution could reach a successful
//! terminal status at all, and nothing watching one (a read, or the status-change event the
//! move publishes) could ever report one.
//!
//! The rows differ along what the rule generalises over: WHICH of the model's operations the
//! handler uses (a wait named in seconds, a wait named in milliseconds, a step run from the
//! callable itself, a step named by calling its step-marked callable, a handler using none of
//! them) and
//! WHAT the handler reads off the context it is handed (the invocation's own members, which
//! the durable context carries through). Every row asserts both halves: what the invocation
//! answered, and what a read of the execution reports.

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

/// The header the request id of an invocation is reported on, which one row's handler reads
/// off the context it was handed.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The `ExecutionStatus` a run that returned leaves the execution in
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";

/// The module every package below holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` every function here runs under, in seconds: far
/// longer than any row's wait, so nothing times out, and inside the span one invocation of a
/// function may run — a version whose execution may outlast that span takes asynchronous
/// invocations only, and every row here invokes synchronously.
const EXECUTION_TIMEOUT: u64 = 900;

/// The function `Timeout`, in seconds: longer than any row's wait, so no run is cut off.
const FUNCTION_TIMEOUT: u64 = 30;

/// The wait one row asks for in SECONDS and another in MILLISECONDS — the shortest spans
/// that still prove the handler's own wait was taken, so no row's outcome turns on how fast
/// the host runs.
const WAIT_SECONDS: f64 = 0.25;
const WAIT_MILLIS: u64 = 250;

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
        &format!(
            "/2025-12-01/durable-executions/{}",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// A handler that waits the span its event names, in SECONDS, and reports it.
const WAIT_IN_SECONDS_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]))
    return {"waited_seconds": event["wait_seconds"]}
"#;

/// A handler that waits the span its event names, in MILLISECONDS.
const WAIT_IN_MILLIS_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_millis(event["wait_millis"]))
    return {"waited_millis": event["wait_millis"]}
"#;

/// A handler whose result is computed by a STEP: the unit of work really runs, and what it
/// returned is the execution's result. The work takes the durable context the model calls a
/// step's work with, then the arguments the step was given.
const STEP_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step
def total(context, values):
    return sum(values)


@durable_execution
def lambda_handler(event, context):
    return {"total": context.step(total, event["values"])}
"#;

/// A handler whose step is NAMED by calling its step-marked callable and then run through
/// the context, which is how a durable handler runs a step.
const DIRECT_STEP_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step(name="join")
def join(context, words):
    return " ".join(words)


@durable_execution
def lambda_handler(event, context):
    return {"joined": context.step(join(event["words"]))}
"#;

/// A handler that reads the INVOCATION's own context members through the durable context it
/// was handed, which it must carry through unchanged.
const CONTEXT_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {
        "request_id": context.aws_request_id,
        "function_name": context.function_name,
        "remaining_is_positive": context.get_remaining_time_in_millis() > 0,
    }
"#;

/// A durable handler that uses NO operation of the model beyond the decorator, and reports
/// what the event of a durable invocation hands it: the caller's own member, and whether the
/// execution this run is OF arrived with it — its ARN and its current checkpoint token, which
/// the handler needs to address the execution at all. The pair's VALUES are this run's own, so
/// the row states that they are text rather than what they are; the invocation's own answer
/// names the ARN, and the suite below compares the two.
const PLAIN_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {
        "echoed": {"from": event["from"]},
        "execution_arn": event["DurableExecutionArn"],
        "checkpoint_token_is_text": isinstance(event["CheckpointToken"], str)
        and len(event["CheckpointToken"]) > 0,
    }
"#;

/// A durable handler written against the names the managed runtime's SDK PUBLISHES in its own
/// modules: the configurations a handler builds for the model's operations come from
/// `aws_durable_execution_sdk_python.config`, and the errors its operations raise from
/// `aws_durable_execution_sdk_python.exceptions`. The handler imports every one of them,
/// builds the two that configure a wait and a chained invocation, and reports what it read
/// back off them — so the names are the SDK's own classes rather than stand-ins.
const PUBLISHED_NAMES_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution
from aws_durable_execution_sdk_python.config import (
    CallbackConfig,
    InvokeConfig,
    RetryStrategyConfig,
    StepConfig,
    WaitForCallbackConfig,
)
from aws_durable_execution_sdk_python.exceptions import (
    CallableRuntimeError,
    CallbackFailureError,
    CallbackTimeoutError,
)


@durable_execution
def lambda_handler(event, context):
    callback = CallbackConfig(
        timeout=Duration.from_seconds(event["timeout_seconds"]),
        heartbeat_timeout=Duration.from_seconds(event["heartbeat_seconds"]),
    )
    chained = InvokeConfig(function_name=event["target"], tenant_id=event["tenant"])
    step = StepConfig(retry_strategy=RetryStrategyConfig(max_attempts=2))
    return {
        "callback_timeout": callback.timeout.total_seconds(),
        "callback_heartbeat": callback.heartbeat_timeout.total_seconds(),
        "callback_is_the_wait_configuration": isinstance(
            callback, WaitForCallbackConfig
        ),
        "chained_function": chained.function_name,
        "chained_tenant": chained.tenant_id,
        "step_attempts": step.retry_strategy.max_attempts,
        "errors_are_exceptions": [
            issubclass(error, Exception)
            for error in (
                CallableRuntimeError,
                CallbackFailureError,
                CallbackTimeoutError,
            )
        ],
    }
"#;

/// One row: the handler, the event it is invoked with, and the result both the invocation and
/// the execution must report.
struct Case {
    case: &'static str,
    source: &'static str,
    event: fn() -> Value,
    /// The result the handler returns, as a function of the invocation's own request id —
    /// the one row that reads the context cannot state it as a literal.
    expected: fn(&str, &str) -> Value,
}

/// What a row writes where the execution ARN of THIS run belongs, which no row can state: the
/// ARN carries the execution id Lambda minted for it, so [`named_execution`] fills the value in
/// from the ARN the invocation itself answered.
const EXECUTION_ARN_OF_THIS_RUN: &str = "<the execution this invocation started>";

/// `expected` with every [`EXECUTION_ARN_OF_THIS_RUN`] placeholder replaced by `arn`.
fn named_execution(expected: Value, arn: &str) -> Value {
    match expected {
        Value::String(text) if text == EXECUTION_ARN_OF_THIS_RUN => Value::String(arn.to_string()),
        Value::Object(members) => Value::Object(
            members
                .into_iter()
                .map(|(member, value)| (member, named_execution(value, arn)))
                .collect(),
        ),
        Value::Array(values) => Value::Array(
            values
                .into_iter()
                .map(|value| named_execution(value, arn))
                .collect(),
        ),
        other => other,
    }
}

/// RULE: a handler written against the durable-execution programming model imports and runs,
/// its own value is the answer and the execution's result, and the execution reaches
/// `SUCCEEDED`.
#[tokio::test]
async fn a_durable_handler_written_against_the_sdk_runs_and_succeeds() {
    let rows = [
        Case {
            case: "a wait named in seconds",
            source: WAIT_IN_SECONDS_HANDLER,
            event: || json!({ "wait_seconds": WAIT_SECONDS }),
            expected: |_, _| json!({ "waited_seconds": WAIT_SECONDS }),
        },
        Case {
            case: "a wait named in milliseconds",
            source: WAIT_IN_MILLIS_HANDLER,
            event: || json!({ "wait_millis": WAIT_MILLIS }),
            expected: |_, _| json!({ "waited_millis": WAIT_MILLIS }),
        },
        Case {
            case: "a step that computes the result",
            source: STEP_HANDLER,
            event: || json!({ "values": [2, 3, 4] }),
            expected: |_, _| json!({ "total": 9 }),
        },
        Case {
            case: "a step named by calling its step-marked callable",
            source: DIRECT_STEP_HANDLER,
            event: || json!({ "words": ["durable", "step"] }),
            expected: |_, _| json!({ "joined": "durable step" }),
        },
        Case {
            case: "the invocation's own context, read through the durable one",
            source: CONTEXT_HANDLER,
            event: || json!({}),
            expected: |request_id, function| {
                json!({
                    "request_id": request_id,
                    "function_name": function,
                    "remaining_is_positive": true,
                })
            },
        },
        Case {
            case: "a durable handler using no operation of the model",
            source: PLAIN_HANDLER,
            event: || json!({ "from": "the event" }),
            // The execution ARN is this run's own, so the row states the shape of the answer
            // and the assertion below fills the ARN in from the invocation's own header.
            expected: |_, _| json!({
                "echoed": { "from": "the event" },
                "execution_arn": EXECUTION_ARN_OF_THIS_RUN,
                "checkpoint_token_is_text": true,
            }),
        },
        Case {
            case: "the configuration and error names the SDK publishes in its own modules",
            source: PUBLISHED_NAMES_HANDLER,
            event: || json!({
                "timeout_seconds": 60,
                "heartbeat_seconds": 15,
                "target": "another-function",
                "tenant": "tenant-7",
            }),
            expected: |_, _| json!({
                "callback_timeout": 60.0,
                "callback_heartbeat": 15.0,
                "callback_is_the_wait_configuration": true,
                "chained_function": "another-function",
                "chained_tenant": "tenant-7",
                "step_attempts": 2,
                "errors_are_exceptions": [true, true, true],
            }),
        },
    ];

    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows.iter().enumerate() {
        let function = format!("durable-sdk-{index}");
        create_durable_function(&router, &engine, &function, row.source).await;
        let execution = format!("exec-{index}");
        let invoked = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            "application/json",
            serde_json::to_vec(&(row.event)()).expect("the event serializes"),
            &[(NAME_HEADER, execution.clone())],
        )
        .await;
        assert_eq!(
            invoked.status,
            200,
            "case {:?}: expected 200 from Invoke, got {} {}",
            row.case,
            invoked.status,
            String::from_utf8_lossy(&invoked.body)
        );
        assert_eq!(
            invoked.header("x-amz-function-error"),
            None,
            "case {:?}: the handler must not fault, got {}",
            row.case,
            String::from_utf8_lossy(&invoked.body)
        );
        let request_id = invoked.header(REQUEST_ID_HEADER).unwrap_or_default();
        let arn = invoked.header(ARN_HEADER).unwrap_or_else(|| {
            panic!(
                "case {:?}: the invocation of a durable function must answer an execution ARN",
                row.case
            )
        });
        // The one value of a row's expectation that is this RUN's own: the execution the
        // invocation started, which the event handed the handler and the answer names.
        let expected = named_execution((row.expected)(&request_id, &function), &arn);
        assert_eq!(
            invoked.json(),
            expected,
            "case {:?}: expected the handler's own value as the answer, got {}",
            row.case,
            String::from_utf8_lossy(&invoked.body)
        );

        // The execution the invocation started reports the same value, and the terminal
        // status a run that returned leaves it in.
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            read.status,
            200,
            "case {:?}: GetDurableExecution must answer 200, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let reported = read.json();
        assert_eq!(
            reported["Status"].as_str(),
            Some(SUCCEEDED),
            "case {:?}: expected the execution to have reached {SUCCEEDED}, got {reported}",
            row.case
        );
        let result: Value = reported["Result"]
            .as_str()
            .map(|text| serde_json::from_str(text).unwrap_or(Value::Null))
            .unwrap_or(Value::Null);
        assert_eq!(
            result, expected,
            "case {:?}: expected the execution's result to be the handler's own value, got \
             {reported}",
            row.case
        );
    }
}
