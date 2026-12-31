// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a chained invocation of a DURABLE function is recorded as.
//!
//! The rule asserted here, over a table spanning the class: **a chained invocation of a durable
//! function is one durable execution of its own, so what the operation came to is that CHILD
//! EXECUTION's own outcome** — a child its `ExecutionTimeout` ended did not answer the
//! operation, whatever the invocation itself reported, and the parent records
//! `ChainedInvokeTimedOut` carrying the error the OPERATION failed with, which for a timeout is
//! the chained invocation's own (the operation type and the span the child was bounded to); a
//! child that returned is
//! `ChainedInvokeSucceeded` and one whose handler raised is `ChainedInvokeFailed`, carrying that
//! run's own error. The outcome is READ back from the child, so nothing is classified from the
//! shape of the error text its run produced.
//!
//! The rows differ along what the rule generalises over: what the child execution came to (it
//! returned, its handler raised, its own timeout ended it), which is what the operation's
//! recorded event and the error the parent's handler catches both follow.
//!
//! Every row drives real HTTP requests through the router, so what is asserted is the wire
//! behaviour: what the parent's invocation answered and what a read of its history reports.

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
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The module every package below holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The function `Timeout`, in seconds: generous against the child's own wait, so no run is cut
/// off by it.
const FUNCTION_TIMEOUT: u64 = 60;

/// The `DurableConfig$ExecutionTimeout` the PARENT runs under, in seconds: far longer than
/// anything a row waits for, so the parent's own execution never times out, and inside the span
/// one invocation of a function may run — a version whose execution may outlast that span takes
/// asynchronous invocations only, and the parent here is invoked synchronously.
const PARENT_EXECUTION_TIMEOUT: u64 = 900;

/// The `ExecutionTimeout` the child of the timing-out row runs under, in seconds — the limit
/// that row tests, so it is the one span that is tight; every other span here leaves generous
/// room past it.
const CHILD_EXECUTION_TIMEOUT: u64 = 1;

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

/// A durable function running `source` under `execution_timeout`, brought to the state an
/// invocation needs.
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
    execution_timeout: u64,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "DurableConfig": { "ExecutionTimeout": execution_timeout },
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

/// `GetDurableExecutionHistory` on `arn`.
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

/// The events a history answer reports.
fn events(answer: &Answer) -> Vec<Value> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The PARENT's handler: it invokes the function its event names as one chained invocation and
/// reports what came back, or the error the operation raised.
const PARENT_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution
from aws_durable_execution_sdk_python.exceptions import CallableRuntimeError


@durable_execution
def lambda_handler(event, context):
    try:
        return {
            "answered": context.invoke(
                event["target"], {"wait_seconds": event["wait_seconds"]}, name="the-leg"
            )
        }
    except CallableRuntimeError as error:
        return {"raised": str(error)}
"#;

/// The CHILD's handler: it waits the span its event names and then returns, or raises when its
/// event asks it to.
const CHILD_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    if event["wait_seconds"] < 0:
        raise RuntimeError("the child refused the work")
    context.wait(Duration.from_seconds(event["wait_seconds"]))
    return {"finished": event["wait_seconds"]}
"#;

/// One row: how the child is configured and what it is asked to do, and what the parent must
/// record and answer for the chained invocation of it.
struct ChildOutcomeCase {
    case: &'static str,
    /// The `ExecutionTimeout` the child runs under, in seconds.
    child_timeout: u64,
    /// The span the child is asked to wait, in seconds, and a negative value for the child that
    /// raises instead.
    wait_seconds: i64,
    /// The `EventType` of the event the chained invocation must be recorded as.
    recorded: &'static str,
    /// What the parent's handler must answer.
    answered: fn() -> Value,
}

/// The rows: a child that returns, a child whose handler raises, and a child its own
/// `ExecutionTimeout` ends.
fn child_outcome_cases() -> Vec<ChildOutcomeCase> {
    vec![
        ChildOutcomeCase {
            case: "a child that returns",
            child_timeout: PARENT_EXECUTION_TIMEOUT,
            wait_seconds: 0,
            recorded: "ChainedInvokeSucceeded",
            answered: || json!({ "answered": { "finished": 0 } }),
        },
        ChildOutcomeCase {
            case: "a child whose handler raises",
            child_timeout: PARENT_EXECUTION_TIMEOUT,
            wait_seconds: -1,
            recorded: "ChainedInvokeFailed",
            answered: || json!({ "raised": "the child refused the work" }),
        },
        ChildOutcomeCase {
            case: "a child its own ExecutionTimeout ends",
            child_timeout: CHILD_EXECUTION_TIMEOUT,
            wait_seconds: i64::try_from(CHILD_EXECUTION_TIMEOUT).unwrap_or(1) + 2,
            recorded: "ChainedInvokeTimedOut",
            // What the OPERATION failed with: a child its own timeout ended failed no work of
            // its own, so the chained invocation failed on its own timeout, named for the
            // operation type and the span the child was bounded to
            // (`crate::state::durable_steps`'s `chained_invoke_timed_out_error`). The sentence
            // the child itself ended with is what a READ of that child reports.
            answered: || {
                json!({
                    "raised": format!(
                        "CHAINED_INVOKE timed out after {CHILD_EXECUTION_TIMEOUT} seconds."
                    ),
                })
            },
        },
    ]
}

#[tokio::test]
async fn a_chained_invocation_records_what_the_child_execution_came_to() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let parent = "chained-outcome-parent";
    create_durable_function(
        &router,
        &engine,
        parent,
        PARENT_HANDLER,
        PARENT_EXECUTION_TIMEOUT,
    )
    .await;

    for (index, row) in child_outcome_cases().iter().enumerate() {
        let child = format!("chained-outcome-child-{index}");
        create_durable_function(&router, &engine, &child, CHILD_HANDLER, row.child_timeout).await;
        let invoked = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{parent}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({
                "target": child,
                "wait_seconds": row.wait_seconds,
            }))
            .expect("the event serializes"),
            &[(NAME_HEADER, format!("chained-outcome-{index}"))],
        )
        .await;
        assert_eq!(
            (invoked.status, invoked.header("x-amz-function-error")),
            (200, None),
            "case {:?}: the parent must run and return, got {} {}",
            row.case,
            invoked.status,
            String::from_utf8_lossy(&invoked.body)
        );
        assert_eq!(
            invoked.json(),
            (row.answered)(),
            "case {:?}: expected what the chained invocation answered the handler, got {}",
            row.case,
            String::from_utf8_lossy(&invoked.body)
        );

        // The PARENT's history records the operation under the event its child's own outcome
        // names, and nothing else about the chain.
        let arn = invoked
            .header(ARN_HEADER)
            .unwrap_or_else(|| panic!("case {:?}: the parent answers its own handle", row.case));
        let recorded = events(&history(&router, &arn).await);
        let chained: Vec<&str> = recorded
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .filter(|kind| kind.starts_with("ChainedInvoke"))
            .collect();
        assert_eq!(
            chained,
            vec!["ChainedInvokeStarted", row.recorded],
            "case {:?}: expected the chain's own events, got {recorded:?}",
            row.case
        );
        // …and the event the operation ended on carries the error the CHILD holds, for the
        // outcomes that are the child execution's own.
        if row.recorded != "ChainedInvokeSucceeded" {
            let ended = recorded
                .iter()
                .find(|event| event["EventType"].as_str() == Some(row.recorded))
                .cloned()
                .unwrap_or(Value::Null);
            let message = ended
                .pointer(&format!("/{}Details/Error/Payload/ErrorMessage", row.recorded))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                (row.answered)()["raised"].as_str() == Some(message.as_str()),
                "case {:?}: the recorded error must be the one the handler was raised, got \
                 {message:?} in {ended}",
                row.case
            );
        }
    }
}
