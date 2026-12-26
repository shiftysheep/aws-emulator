// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the IDENTITY of a durable execution's handle: which parts of a start
//! the `DurableExecutionArn` an `Invoke` answers is determined by.
//!
//! The RULE under test: the handle is determined by the REQUEST — the function, the version it
//! is qualified by and the `DurableExecutionName` the start carried — and by nothing of the
//! particular start, so two starts naming the same execution of the same function version
//! answer one handle, byte for byte, including a start that re-uses a name the function no
//! longer holds because the execution under it was deleted. That is what lets a client address
//! an execution purely from (function, qualifier, name): the handle it computed for a name
//! keeps addressing whatever execution that name holds, which is also what makes the name a
//! de-duplication key. Starts differing in any of those parts answer different handles.
//!
//! The rows differ along what the rule generalises over: the version the execution runs under
//! (the unpublished one and a published one), the FORM of the execution name (a plain name, one
//! carrying the hyphen and the underscore its pattern admits, and one at the member's own
//! 64-character maximum), and the payload each start carries — the re-used name is started with
//! a payload of its own, so nothing here could pass by answering the deleted execution.
//!
//! Nothing here sleeps: the asynchronous run that would settle an execution is held off by
//! moving the instant its delivery attempt falls due out, and the removal a deletion owes is
//! observed by moving its due instant into the past — the same thing
//! `durable_execution_pause_resume_delete.rs` does.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

// The modelled facts this suite shares with the start suite — the bound headers, the ARN infix,
// the spelling of a durable execution's function part and `DurableExecutionName`'s published
// maximum — are read from there rather than spelled a second time here.
use crate::durable_execution_start::{
    durable_function_arn, is_execution_name, ARN_INFIX, DURABLE_EXECUTION_ARN_HEADER,
    DURABLE_EXECUTION_NAME_HEADER, NAME_MAX, STATUS_RUNNING, VERSION_LATEST,
};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the durable-execution operations are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The `ExecutionStatus` a stopped execution reaches
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const STATUS_STOPPED: &str = "STOPPED";

/// The model's `EventType` for the event a start itself writes
/// (`smithy_query(query="shape",shape="EventType")`).
const EVENT_EXECUTION_STARTED: &str = "ExecutionStarted";

/// The path form of a `DurableExecutionArn`: the label is not greedy, so the slashes the ARN
/// carries are percent-encoded, exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// Create the durable function `name`, publishing version 1 so both qualifier rows resolve, and
/// bring it to `Active`.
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
            "Handler": "index.handler",
            "Publish": true,
            "DurableConfig": { "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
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

/// Start one durable execution of `function` at `qualifier` under the name `execution`, carrying
/// `payload`, and answer what the invocation was answered.
async fn start(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    qualifier: &str,
    execution: &str,
    payload: &Value,
) -> Answer {
    let started = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations?Qualifier={qualifier}"),
        "application/octet-stream",
        serde_json::to_vec(payload).expect("the payload serializes"),
        &[
            ("x-amz-invocation-type", "Event".to_string()),
            (DURABLE_EXECUTION_NAME_HEADER, execution.to_string()),
        ],
    )
    .await;
    // The run happens on a task of its own, so the instant its delivery attempt falls due is
    // moved out: the execution stays RUNNING for the rest of the row without anything here
    // waiting on a span.
    hold_async_delivery(engine);
    started
}

/// The handle a start answered, asserted to be one.
fn handle(case: &str, started: &Answer) -> String {
    assert_eq!(
        started.status,
        202,
        "case {case:?}: an asynchronous start must be accepted, got {} {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let arn = started
        .header(DURABLE_EXECUTION_ARN_HEADER)
        .unwrap_or_default();
    assert!(
        !arn.is_empty(),
        "case {case:?}: a durable start must answer the execution's own handle, got {}",
        String::from_utf8_lossy(&started.body)
    );
    arn
}

/// `StopDurableExecution`, `DeleteDurableExecution`, `GetDurableExecution` and
/// `GetDurableExecutionHistory` on one handle.
async fn stop(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/stop", in_path(arn)),
        &json!({ "ErrorType": "OperatorStop" }),
    )
    .await
}

/// See [`stop`].
async fn delete(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "DELETE",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// See [`stop`].
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// See [`stop`].
async fn get_history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/history", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// Move the instant every queued asynchronous invocation's delivery attempt falls due far out,
/// so no RUN settles an execution while a row drives its lifecycle.
fn hold_async_delivery(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let far_out = SystemTime::now() + Duration::from_secs(3_600);
    for function in store.functions.values_mut() {
        for invocation in &mut function.async_invocations {
            invocation.attempt_due = far_out;
        }
    }
}

/// Move every accepted deletion's removal into the past, so the next read materialises the
/// removal the clock owes. This is what waiting the deletion out would do, without waiting.
fn make_delete_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.deleted_due.is_some() {
                execution.lifecycle.deleted_due = Some(past);
            }
        }
    }
}

/// One row: the version the execution runs under and the name it is started with, twice.
struct Row {
    case: &'static str,
    /// The `Qualifier` the start names, which the handle's function part carries.
    qualifier: &'static str,
    /// The `DurableExecutionName`, in the form this row is about.
    execution: String,
}

/// The rows: the unpublished version and a published one, and the name forms the member's own
/// pattern and length admit — a plain name, one carrying both of the punctuation characters
/// `^[a-zA-Z0-9-_]+$` admits, and one exactly as long as `@length(max: 64)` allows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain name at the unpublished version",
            qualifier: VERSION_LATEST,
            execution: "order-c9".to_string(),
        },
        Row {
            case: "a name carrying the hyphen and the underscore, at a published version",
            qualifier: "1",
            execution: "order_c-9_retry".to_string(),
        },
        Row {
            case: "a name at the member's own 64-character maximum",
            qualifier: VERSION_LATEST,
            execution: "n".repeat(NAME_MAX),
        },
    ]
}

/// RULE: the handle a durable start answers is determined by the function, the version and the
/// execution name the start named — so a name re-used after its execution was deleted mints the
/// handle it had, and the new execution is a run of its own carrying its own input.
#[tokio::test]
async fn a_re_used_execution_name_answers_the_handle_that_name_has() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-handle-identity";
    create_durable_function(&router, &engine, function).await;

    let mut answered: Vec<(String, String)> = Vec::new();
    for row in rows() {
        let case = row.case;
        let execution = row.execution.as_str();
        // Every row's name is one the member itself admits, so no row turns on a name the
        // request boundary would refuse.
        assert!(
            is_execution_name(execution),
            "case {case:?}: {execution:?} must satisfy DurableExecutionName's own bounds"
        );
        let first = json!({ "order": "C-9" });
        let arn = handle(
            case,
            &start(&router, &engine, function, row.qualifier, execution, &first).await,
        );

        // The handle is the one form the model's pattern admits: the function ARN at the
        // version the start named, then the infix, the execution's name and the execution's own
        // id.
        let expected_prefix = format!(
            "{}{ARN_INFIX}{execution}/",
            durable_function_arn(function, row.qualifier)
        );
        assert!(
            arn.starts_with(&expected_prefix),
            "case {case:?}: expected a handle under {expected_prefix:?}, got {arn:?}"
        );

        // The execution is live under that handle, so the deletion the row needs is refused
        // until the execution has ended: it is stopped first.
        let running = get_execution(&router, &arn).await;
        assert_eq!(
            running.string("Status"),
            Some(STATUS_RUNNING.to_string()),
            "case {case:?}: expected the started execution to read {STATUS_RUNNING}, got {}",
            String::from_utf8_lossy(&running.body)
        );
        let stopped = stop(&router, &arn).await;
        assert_eq!(
            stopped.status,
            200,
            "case {case:?}: the stop must answer 200, got {} {}",
            stopped.status,
            String::from_utf8_lossy(&stopped.body)
        );
        let terminal = get_execution(&router, &arn).await;
        assert_eq!(
            terminal.string("Status"),
            Some(STATUS_STOPPED.to_string()),
            "case {case:?}: expected the stopped execution to read {STATUS_STOPPED}, got {}",
            String::from_utf8_lossy(&terminal.body)
        );
        let accepted = delete(&router, &arn).await;
        assert_eq!(
            accepted.status,
            202,
            "case {case:?}: the delete of a terminal execution must be accepted, got {} {}",
            accepted.status,
            String::from_utf8_lossy(&accepted.body)
        );
        make_delete_due(&engine);
        let gone = get_execution(&router, &arn).await;
        assert_eq!(
            gone.status,
            404,
            "case {case:?}: expected the deleted execution to be gone, got {} {}",
            gone.status,
            String::from_utf8_lossy(&gone.body)
        );

        // The name is free again, and a start that re-uses it answers the SAME handle — the
        // one the client already holds for that name.
        let second = json!({ "order": "C-9", "attempt": 2 });
        let reused = handle(
            case,
            &start(&router, &engine, function, row.qualifier, execution, &second).await,
        );
        assert_eq!(
            reused, arn,
            "case {case:?}: expected the re-used name to answer the handle it had ({arn:?}), got \
             {reused:?}"
        );

        // ... and it addresses the NEW run: one `ExecutionStarted` event carrying this start's
        // own input, not the deleted execution's.
        let history = get_history(&router, &reused).await;
        assert_eq!(
            history.status,
            200,
            "case {case:?}: the history of the re-used name must be readable, got {} {}",
            history.status,
            String::from_utf8_lossy(&history.body)
        );
        let events = history.json()["Events"].clone();
        let starts: Vec<&Value> = events
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .filter(|event| event["EventType"] == json!(EVENT_EXECUTION_STARTED))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            starts.len(),
            1,
            "case {case:?}: expected exactly one {EVENT_EXECUTION_STARTED} event, got {events}"
        );
        assert_eq!(
            starts[0]["ExecutionStartedDetails"]["Input"]["Payload"].as_str(),
            Some(second.to_string().as_str()),
            "case {case:?}: expected the new run's own input, got {events}"
        );
        answered.push((execution.to_string(), reused));
    }

    // Nothing of the start beyond those parts enters the handle, and neither do two different
    // names share one: every row's name answered a handle of its own.
    for (index, (execution, arn)) in answered.iter().enumerate() {
        for (other_execution, other_arn) in answered.iter().skip(index + 1) {
            assert_ne!(
                arn, other_arn,
                "case {execution:?} against {other_execution:?}: expected two names to answer two \
                 handles, got {arn:?} twice"
            );
        }
    }
}

/// RULE, the other half: the parts the handle is determined by include the FUNCTION, so one
/// execution name started under two different functions answers two handles.
#[tokio::test]
async fn one_name_under_two_functions_answers_two_handles() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let execution = "shared-name";
    let mut answered: Vec<String> = Vec::new();
    for function in ["durable-handle-one", "durable-handle-two"] {
        create_durable_function(&router, &engine, function).await;
        answered.push(handle(
            function,
            &start(
                &router,
                &engine,
                function,
                VERSION_LATEST,
                execution,
                &json!({ "order": "C-9" }),
            )
            .await,
        ));
    }
    assert_ne!(
        answered[0], answered[1],
        "case two functions: expected one name under two functions to answer two handles, got {:?} \
         twice",
        answered[0]
    );
}
