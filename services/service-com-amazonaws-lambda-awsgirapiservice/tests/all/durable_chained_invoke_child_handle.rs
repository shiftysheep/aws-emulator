// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CHILD EXECUTION a chained invocation starts being named on the
//! event that started the operation.
//!
//! The rule asserted here, over a table spanning the class: **a chained invocation of a durable
//! function starts one durable execution of that function, and the operation's own
//! `ChainedInvokeStarted` event names it** — `ChainedInvokeStartedDetails$DurableExecutionArn`
//! carries the handle of that child, from the instant the invocation REGISTERS it and before
//! its handler runs, so a client reading the invoking execution's history addresses the child
//! while it is still running. An invocation that starts no durable execution of its own — a
//! target that is not a durable function — names no handle at all, because there is no child to
//! name.
//!
//! The rows differ along what the rule generalises over: whether the target starts a durable
//! execution, and how many chained invocations one run takes (so each operation's event names
//! its OWN child rather than one shared handle).
//!
//! Every row drives real HTTP requests through the router, so what is asserted is the wire
//! behaviour: what a read of the invoking execution's history reports, and what a read of the
//! handle it reports answers.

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

/// Where the durable-execution API date binds the operations addressed by `FunctionName`.
const DURABLE_FUNCTIONS_URI: &str = "/2025-12-01/functions";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The module every package below holds its handler in.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The function `Timeout`, in seconds: generous against every span a row here waits for, so no
/// run is cut off by it.
const FUNCTION_TIMEOUT: u64 = 120;

/// The `DurableConfig$ExecutionTimeout` every execution here runs under, in seconds: far longer
/// than anything a row waits for, so no execution of these tests ends on its own timeout, and
/// inside the span one invocation of a function may run — a version whose execution may outlast
/// that span takes asynchronous invocations only, and the parent here is invoked synchronously.
const EXECUTION_TIMEOUT: u64 = 900;

/// How long a test waits for a condition it polls for before giving up: generous, because what
/// it waits for is a condition and not a span — the loop looks again until the condition holds.
const PATIENCE: Duration = Duration::from_secs(60);

/// The span the WAITING child spends inside its own wait, in seconds: the window a caller has to
/// read the invoking execution's history and address the child, which is polled for in
/// milliseconds, so this leaves generous room past it.
const CHILD_WAIT_SECONDS: u64 = 15;

/// How long a poll waits between two readings.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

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

/// A function running `source`, durable when `durable` says so, brought to the state an
/// invocation needs.
async fn create_handler_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
    durable: bool,
) {
    let mut request = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "Timeout": FUNCTION_TIMEOUT,
        "Code": { "ZipFile": zip_file(&package(source)) },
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

/// `GetDurableExecutionHistory` on `arn`. The label is not greedy, so the slashes the handle
/// carries are percent-encoded in the path, exactly as an SDK encodes them.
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

/// `GetDurableExecution` on `arn`.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2025-12-01/durable-executions/{}", arn.replace('/', "%2F")),
        &Value::Null,
    )
    .await
}

/// `StopDurableExecution` on `arn`, carrying `error` as the reason it was stopped (`Error` is
/// that operation's `@httpPayload`, so it IS the request body).
async fn stop_execution(router: &MultiServiceRouter, arn: &str, error: &Value) -> Answer {
    json_call(
        router,
        "POST",
        &format!(
            "/2025-12-01/durable-executions/{}/stop",
            arn.replace('/', "%2F")
        ),
        error,
    )
    .await
}

/// The events a history answer reports, in the order it reported them.
fn events(answer: &Answer) -> Vec<Value> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `ChainedInvokeStarted` events a history reports, each as the pair of the operation's
/// name and the child handle the event names (`None` when it names none).
fn chained_starts(answer: &Answer) -> Vec<(String, Option<String>)> {
    events(answer)
        .iter()
        .filter(|event| event["EventType"].as_str() == Some("ChainedInvokeStarted"))
        .map(|event| {
            (
                event["Name"].as_str().unwrap_or_default().to_string(),
                event
                    .pointer("/ChainedInvokeStartedDetails/DurableExecutionArn")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            )
        })
        .collect()
}

/// The PARENT's handler: it invokes each function its event names as one chained invocation,
/// under that function's own operation name, and reports what came back.
const PARENT_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution
from aws_durable_execution_sdk_python.exceptions import CallableRuntimeError


@durable_execution
def lambda_handler(event, context):
    answered = []
    for leg in event["targets"]:
        carried = {"leg": leg, "wait_seconds": event.get("wait_seconds", 0)}
        try:
            answered.append(context.invoke(leg, carried, name=leg))
        except CallableRuntimeError as error:
            answered.append({"raised": str(error)})
    return {"answered": answered}
"#;

/// The CHILD's handler: it returns what it was handed, so every row's child settles at once.
const CHILD_HANDLER: &str = r#"
def lambda_handler(event, context):
    return {"ran": event["leg"]}
"#;

/// The DURABLE child's handler: the same answer, through the durable programming model.
const DURABLE_CHILD_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {"ran": event["leg"]}
"#;

/// The durable child that WAITS, so the parent's chained invocation is still in flight while a
/// client reads the parent's history and addresses the child it names.
const WAITING_CHILD_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import Duration, durable_execution


@durable_execution
def lambda_handler(event, context):
    context.wait(Duration.from_seconds(event["wait_seconds"]))
    return {"ran": event["leg"]}
"#;

/// One row: which targets the parent chains into, and which of them start a durable execution
/// the operation's event must name.
struct ChildHandleCase {
    case: &'static str,
    /// The functions the parent invokes, in order, each with whether it is a durable function.
    targets: &'static [(&'static str, bool)],
}

/// The rows: one durable child, a child that is not a durable function at all, and two durable
/// children in one run.
fn child_handle_cases() -> Vec<ChildHandleCase> {
    vec![
        ChildHandleCase {
            case: "one durable child",
            targets: &[("child-handle-durable-a", true)],
        },
        ChildHandleCase {
            case: "a target that is not a durable function",
            targets: &[("child-handle-plain", false)],
        },
        ChildHandleCase {
            case: "two durable children in one run",
            targets: &[
                ("child-handle-durable-a", true),
                ("child-handle-durable-b", true),
            ],
        },
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_chained_invocation_names_the_child_execution_it_started() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let parent = "child-handle-parent";
    create_handler_function(&router, &engine, parent, PARENT_HANDLER, true).await;
    let mut created: Vec<&str> = Vec::new();
    for (target, durable) in child_handle_cases().iter().flat_map(|row| row.targets) {
        if created.contains(target) {
            continue;
        }
        let source = if *durable {
            DURABLE_CHILD_HANDLER
        } else {
            CHILD_HANDLER
        };
        create_handler_function(&router, &engine, target, source, *durable).await;
        created.push(target);
    }

    for (index, row) in child_handle_cases().iter().enumerate() {
        let targets: Vec<&str> = row.targets.iter().map(|(name, _)| *name).collect();
        let invoked = send(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{parent}/invocations"),
            "application/json",
            serde_json::to_vec(&json!({ "targets": targets })).expect("the event serializes"),
            &[(NAME_HEADER, format!("child-handle-{index}"))],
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
        let answered: Vec<Value> = targets.iter().map(|leg| json!({ "ran": leg })).collect();
        assert_eq!(
            invoked.json(),
            json!({ "answered": answered }),
            "case {:?}: expected each chained invocation's own answer, got {}",
            row.case,
            String::from_utf8_lossy(&invoked.body)
        );

        let arn = invoked
            .header(ARN_HEADER)
            .unwrap_or_else(|| panic!("case {:?}: the parent answers its own handle", row.case));
        let started = chained_starts(&history(&router, &arn).await);
        assert_eq!(
            started.len(),
            row.targets.len(),
            "case {:?}: expected one ChainedInvokeStarted per chained invocation, got \
             {started:?}",
            row.case
        );

        let mut handles: Vec<String> = Vec::new();
        for ((name, named), (target, durable)) in started.iter().zip(row.targets) {
            assert_eq!(
                name.as_str(),
                *target,
                "case {:?}: the started events come in the order the operations ran, got \
                 {started:?}",
                row.case
            );
            let Some(handle) = named.clone() else {
                assert!(
                    !*durable,
                    "case {:?}: the chained invocation of {target:?} started a durable \
                     execution, so its ChainedInvokeStarted event must name it; got {started:?}",
                    row.case
                );
                continue;
            };
            assert!(
                *durable,
                "case {:?}: {target:?} starts no durable execution, so its event must name no \
                 handle; got {handle:?}",
                row.case
            );
            // …and the handle the event names is a child this endpoint really holds: it reads
            // back as an execution OF that target function, carrying the input the operation
            // handed it and the result it returned.
            let child = get_execution(&router, &handle).await;
            assert_eq!(
                child.status,
                200,
                "case {:?}: the handle {handle:?} the event names must read back, got {} {}",
                row.case,
                child.status,
                String::from_utf8_lossy(&child.body)
            );
            let read = child.json();
            let input: Value = read["InputPayload"]
                .as_str()
                .and_then(|payload| serde_json::from_str(payload).ok())
                .unwrap_or(Value::Null);
            assert_eq!(
                (
                    read["DurableExecutionArn"].as_str(),
                    read["Status"].as_str(),
                    input.clone(),
                ),
                (
                    Some(handle.as_str()),
                    Some("SUCCEEDED"),
                    json!({ "leg": target, "wait_seconds": 0 }),
                ),
                "case {:?}: expected the child {target:?} the operation invoked, got {read}",
                row.case
            );
            assert!(
                read["FunctionArn"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(&format!(":function:{target}")),
                "case {:?}: the named child must be an execution of {target:?}, got {read}",
                row.case
            );
            handles.push(handle);
        }
        // Each operation names its OWN child: two chained invocations of one run never report
        // one handle twice.
        let mut distinct = handles.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            handles.len(),
            "case {:?}: every chained invocation names a child of its own, got {handles:?}",
            row.case
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_child_a_running_chained_invocation_named_can_be_stopped_through_its_handle() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = Arc::new(router_on(&engine));
    let parent = "running-child-parent";
    let child = "running-child-target";
    create_handler_function(&router, &engine, parent, PARENT_HANDLER, true).await;
    create_handler_function(&router, &engine, child, WAITING_CHILD_HANDLER, true).await;

    // The parent's invocation runs while this test reads: the chained invocation is in flight
    // for as long as the child waits, which is what a caller addressing the child needs.
    let invoking = {
        let router = Arc::clone(&router);
        tokio::spawn(async move {
            send(
                &router,
                "POST",
                &format!("{FUNCTIONS_URI}/{parent}/invocations"),
                "application/json",
                serde_json::to_vec(&json!({
                    "targets": [child],
                    "wait_seconds": CHILD_WAIT_SECONDS,
                }))
                .expect("the event serializes"),
                &[(NAME_HEADER, "running-child".to_string())],
            )
            .await
        })
    };

    // The parent's own handle is the one its execution name addresses, which this test knows
    // without waiting for the invocation to answer: it is read off the listing of the parent's
    // executions, polled until the run has registered it.
    let parent_arn = poll_until(
        "the parent's execution is registered",
        || async {
            let listed = json_call(
                &router,
                "GET",
                &format!("{DURABLE_FUNCTIONS_URI}/{parent}/durable-executions"),
                &Value::Null,
            )
            .await;
            listed
                .json()
                .get("DurableExecutions")
                .and_then(Value::as_array)
                .and_then(|executions| executions.first().cloned())
                .and_then(|execution| {
                    execution["DurableExecutionArn"]
                        .as_str()
                        .map(str::to_string)
                })
        },
    )
    .await;

    // While the child is still running, the parent's history already names it.
    let child_arn = poll_until("the chained invocation names its child", || async {
        chained_starts(&history(&router, &parent_arn).await)
            .into_iter()
            .find_map(|(_, named)| named)
    })
    .await;
    let running = get_execution(&router, &child_arn).await;
    assert_eq!(
        (running.status, running.json()["Status"].as_str()),
        (200, Some("RUNNING")),
        "the named child must be the execution that is still running, got {} {}",
        running.status,
        String::from_utf8_lossy(&running.body)
    );

    // …so a caller can STOP it through that handle, and the operation is recorded on the
    // parent as the chained invocation something cut off.
    let stopped = stop_execution(
        &router,
        &child_arn,
        &json!({ "ErrorType": "Cancelled", "ErrorMessage": "the caller stopped the child" }),
    )
    .await;
    assert_eq!(
        stopped.status,
        200,
        "stopping the named child must answer 200, got {} {}",
        stopped.status,
        String::from_utf8_lossy(&stopped.body)
    );

    let answered = invoking.await.expect("the parent's invocation answers");
    assert_eq!(
        answered.status,
        200,
        "the parent must answer once its chained invocation ended, got {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    let recorded: Vec<String> = events(&history(&router, &parent_arn).await)
        .iter()
        .filter_map(|event| event["EventType"].as_str())
        .filter(|kind| kind.starts_with("ChainedInvoke"))
        .map(str::to_string)
        .collect();
    assert_eq!(
        recorded,
        vec![
            "ChainedInvokeStarted".to_string(),
            "ChainedInvokeStopped".to_string()
        ],
        "expected the chain's own events for a child a caller stopped, got {recorded:?}"
    );
}

/// Look for `what` until it is there, or until [`PATIENCE`] has passed.
///
/// A CONDITION is waited for rather than a span: the reading is taken again until it answers,
/// so nothing here depends on how fast the host runs.
async fn poll_until<T, F, Fut>(what: &str, mut reading: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(held) = reading().await {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "waited for {what} and it did not happen"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
