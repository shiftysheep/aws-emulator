// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OPERATIONS a `CheckpointDurableExecution` answer reports as
//! updated.
//!
//! The rule asserted here, over a table spanning the class: **`NewExecutionState$Operations` is
//! "a list of operations that have been updated since the last checkpoint", so a checkpoint
//! answers back every operation of the execution that is in a new state by the time it answers
//! — the operations its own updates moved beside the asynchronous work that completed — each
//! carrying the `OperationStatus` the service now holds for it**, which is what "allows the SDK
//! to update its internal state during replay". Nothing is echoed from the request: every
//! reported operation is read off the execution's own history, so an update the history did not
//! take is reported by nothing.
//!
//! The rows differ along what the rule generalises over: the `OperationType` the update carries
//! (a step, a wait, a child context and the execution itself), the `OperationAction` taken on
//! it (`START`, `SUCCEED`, `FAIL`, `CANCEL`), and how many updates one checkpoint carries.
//!
//! Every row drives real HTTP requests through the router, so what is asserted is the wire
//! behaviour: the members the checkpoint answer carries, and what a read of the execution's
//! own state reports beside them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{checkpoint, current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// The `DurableConfig$ExecutionTimeout` the function here runs under, in seconds: far longer
/// than anything a row needs, so nothing times out while a row runs.
const EXECUTION_TIMEOUT: u64 = 3_600;

/// The `OperationStatus` values the rows assert on
/// (`smithy_query(query="shape",shape="OperationStatus")`).
const STATUS_STARTED: &str = "STARTED";
/// See [`STATUS_STARTED`].
const STATUS_SUCCEEDED: &str = "SUCCEEDED";
/// See [`STATUS_STARTED`].
const STATUS_FAILED: &str = "FAILED";
/// See [`STATUS_STARTED`].
const STATUS_CANCELLED: &str = "CANCELLED";

/// A durable function nothing invokes: its executions are started through the state the
/// `Invoke` handler registers one in, so it needs no runnable handler.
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
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 30,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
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

/// The operations one checkpoint answer reports as updated, each as the pair of its `Id` and
/// its `Status`.
fn reported(answer: &Answer) -> Vec<(String, String)> {
    answer
        .json()
        .pointer("/NewExecutionState/Operations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|operation| {
            (
                operation["Id"].as_str().unwrap_or_default().to_string(),
                operation["Status"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// `GetDurableExecutionState` on `arn` with `token`, which is the other read of the same
/// operations.
async fn execution_state(router: &MultiServiceRouter, arn: &str, token: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/state?CheckpointToken={}",
            arn.replace('/', "%2F"),
            urlencoded(token)
        ),
        &Value::Null,
    )
    .await
}

/// `value` with the characters a checkpoint token's own alphabet (`^[A-Za-z0-9+/]+={0,2}$`)
/// shares with a query string's reserved set written as the percent escapes a client sends.
fn urlencoded(value: &str) -> String {
    value
        .chars()
        .map(|held| match held {
            '+' => "%2B".to_string(),
            '/' => "%2F".to_string(),
            '=' => "%3D".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// One row: the updates one checkpoint carries, and the operations its answer must report with
/// the status each is left in.
struct UpdatedStateCase {
    case: &'static str,
    /// The `Updates` the checkpoint carries.
    updates: Value,
    /// The `(Id, Status)` pairs the answer must report, in order.
    reported: &'static [(&'static str, &'static str)],
}

/// The rows: one per operation type and action a checkpoint applies, and one carrying several
/// updates at once.
fn updated_state_cases() -> Vec<UpdatedStateCase> {
    vec![
        UpdatedStateCase {
            case: "a step that started",
            updates: json!([{ "Id": "step-1", "Type": "STEP", "Action": "START" }]),
            reported: &[("step-1", STATUS_STARTED)],
        },
        UpdatedStateCase {
            case: "a step whose attempt failed",
            updates: json!([{
                "Id": "step-2",
                "Type": "STEP",
                "Action": "START",
            }, {
                "Id": "step-2",
                "Type": "STEP",
                "Action": "FAIL",
                "Error": { "ErrorType": "RuntimeError", "ErrorMessage": "the step raised" },
            }]),
            reported: &[("step-2", STATUS_FAILED)],
        },
        UpdatedStateCase {
            case: "a wait that started",
            updates: json!([{
                "Id": "wait-1",
                "Type": "WAIT",
                "Action": "START",
                "WaitOptions": { "WaitSeconds": 600 },
            }]),
            reported: &[("wait-1", STATUS_STARTED)],
        },
        UpdatedStateCase {
            case: "a wait something cut off",
            updates: json!([{
                "Id": "wait-2",
                "Type": "WAIT",
                "Action": "START",
                "WaitOptions": { "WaitSeconds": 600 },
            }, {
                "Id": "wait-2",
                "Type": "WAIT",
                "Action": "CANCEL",
            }]),
            reported: &[("wait-2", STATUS_CANCELLED)],
        },
        UpdatedStateCase {
            case: "a child context that returned",
            updates: json!([{
                "Id": "ctx-1",
                "Type": "CONTEXT",
                "Action": "START",
                "SubType": "RunInChildContext",
            }, {
                "Id": "ctx-1",
                "Type": "CONTEXT",
                "Action": "SUCCEED",
                "Payload": "{\"ok\":true}",
            }]),
            reported: &[("ctx-1", STATUS_SUCCEEDED)],
        },
        UpdatedStateCase {
            case: "several operations in one checkpoint",
            updates: json!([{
                "Id": "step-3",
                "Type": "STEP",
                "Action": "START",
            }, {
                "Id": "step-3",
                "Type": "STEP",
                "Action": "SUCCEED",
                "Payload": "{\"charged\":1}",
            }, {
                "Id": "wait-3",
                "Type": "WAIT",
                "Action": "START",
                "WaitOptions": { "WaitSeconds": 30 },
            }]),
            reported: &[("step-3", STATUS_SUCCEEDED), ("wait-3", STATUS_STARTED)],
        },
    ]
}

#[tokio::test]
async fn a_checkpoint_answers_the_operations_its_updates_left_in_a_new_state() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-updated-state";
    create_durable_function(&router, &engine, function).await;

    for (index, row) in updated_state_cases().iter().enumerate() {
        let name = format!("updated-state-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");
        let token = current_token(&engine, function, &name)
            .unwrap_or_else(|| panic!("case {:?}: the execution holds a token", row.case));
        let answered = checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": token, "Updates": row.updates }),
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {:?}: the checkpoint must be applied, got {} {}",
            row.case,
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        let expected: Vec<(String, String)> = row
            .reported
            .iter()
            .map(|(id, status)| ((*id).to_string(), (*status).to_string()))
            .collect();
        assert_eq!(
            reported(&answered),
            expected,
            "case {:?}: expected the operations the checkpoint left in a new state, got {}",
            row.case,
            String::from_utf8_lossy(&answered.body)
        );

        // …and what the answer reported is the state the SERVICE holds: the same operations,
        // with the same statuses, as a read of the execution's own state reports.
        let next = answered.json()["CheckpointToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let state = execution_state(&router, &arn, &next).await;
        assert_eq!(
            state.status,
            200,
            "case {:?}: the state must read back under the answered token, got {} {}",
            row.case,
            state.status,
            String::from_utf8_lossy(&state.body)
        );
        let held: Vec<(String, String)> = state
            .json()
            .get("Operations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|operation| {
                (
                    operation["Id"].as_str().unwrap_or_default().to_string(),
                    operation["Status"].as_str().unwrap_or_default().to_string(),
                )
            })
            .filter(|(id, _)| row.reported.iter().any(|(named, _)| named == id))
            .collect();
        assert_eq!(
            held,
            expected,
            "case {:?}: the answer must report the state the service holds, got {}",
            row.case,
            String::from_utf8_lossy(&state.body)
        );
    }
}

#[tokio::test]
async fn an_update_the_history_does_not_take_is_reported_by_nothing() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-untaken-update";
    create_durable_function(&router, &engine, function).await;

    // A RETRIED attempt is the one pair of type and action the model declares no event for —
    // the attempt that follows it is the event the history takes — so the update leaves the
    // operation in no new state and the answer reports nothing for it.
    let name = "untaken-update";
    let arn = start_execution(&engine, function, name, b"{}");
    let token = current_token(&engine, function, name).expect("the execution holds a token");
    let answered = checkpoint(
        &router,
        &arn,
        &json!({
            "CheckpointToken": token,
            "Updates": [{ "Id": "step-9", "Type": "STEP", "Action": "RETRY" }],
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "the checkpoint must be applied, got {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    assert_eq!(
        reported(&answered),
        Vec::<(String, String)>::new(),
        "an update the history does not take leaves no operation to report, got {}",
        String::from_utf8_lossy(&answered.body)
    );
}
