// SPDX-License-Identifier: CC0-1.0

//! What a `Parallel` execution block contributes to a plan execution.
//!
//! The rule under test, asserted over a SET of workflow shapes rather than one recorded
//! case: a `Parallel` block configures no work of its own — only the steps it nests
//! (`ParallelExecutionBlockConfiguration` is "Configuration for steps that should be
//! executed in parallel during a Region switch", `smithy_query(query="shape",
//! shape="ParallelExecutionBlockConfiguration",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`)
//! — so each of those nested steps is a step of the workflow the execution runs, recorded
//! in `stepStates` and performed by the kind of execution block IT configures, while the
//! block that groups them has nothing to perform and nothing to wait for.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, decide, event_types, get_execution, plan_with_steps, poll_until_state,
    start_execution, step_statuses, unperformable_step, Emulator,
};

/// The Region every case targets: the second of the two Regions `plan_with_steps` covers.
const TARGET_REGION: &str = "us-west-2";

/// One step carrying a `Parallel` execution block that nests `steps`.
///
/// Members from `smithy_query(query="shape",
/// shape="ParallelExecutionBlockConfiguration",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `steps` is the block's one member, and it is required.
fn parallel_step(name: &str, steps: Vec<Value>) -> Value {
    json!({
        "name": name,
        "executionBlockType": "Parallel",
        "executionBlockConfiguration": {
            "parallelConfig": {"steps": steps}
        }
    })
}

/// The `name` of every step of an execution, in the order `GetPlanExecution` reports them.
fn step_names(execution: &Value) -> Vec<String> {
    execution["stepStates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| step["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// One row of the nesting table.
struct Nesting {
    case: &'static str,
    /// The `activate` workflow's top-level steps.
    steps: fn() -> Vec<Value>,
    /// Every step of the execution, in order: the nested ones among them.
    step_names: &'static [&'static str],
    /// The `ExecutionState` the clock drives the execution to.
    state: &'static str,
    /// The `StepStatus` of each step by then.
    step_statuses: &'static [&'static str],
    /// The `ExecutionEventType`s recorded by then, oldest first.
    events: &'static [&'static str],
}

/// The steps a `Parallel` block nests are steps of the execution: they are recorded in
/// `stepStates` and each is performed by the block IT configures, while the block that
/// groups them performs nothing of its own.
#[tokio::test]
async fn the_steps_a_parallel_block_nests_are_steps_of_the_execution() {
    // The rows differ along what the rule generalises over: how deeply the blocks nest,
    // how many steps one block nests, which kind of block is nested, and where the
    // grouping block sits among the workflow's top-level steps.
    let cases = [
        Nesting {
            case: "a parallel block nesting one manual approval",
            steps: || vec![parallel_step("Both", vec![approval_step("Approve")])],
            step_names: &["Both", "Approve"],
            state: "pendingManualApproval",
            step_statuses: &["completed", "pendingApproval"],
            events: &[
                "executionPending",
                "executionStarted",
                "stepSucceeded",
                "stepPendingApproval",
            ],
        },
        Nesting {
            case: "a parallel block nesting two approvals: the first is reached",
            steps: || {
                vec![parallel_step(
                    "Both",
                    vec![approval_step("Approve"), approval_step("Confirm")],
                )]
            },
            step_names: &["Both", "Approve", "Confirm"],
            state: "pendingManualApproval",
            step_statuses: &["completed", "pendingApproval", "notStarted"],
            events: &[
                "executionPending",
                "executionStarted",
                "stepSucceeded",
                "stepPendingApproval",
            ],
        },
        Nesting {
            case: "a parallel block nested inside a parallel block",
            steps: || {
                vec![parallel_step(
                    "Outer",
                    vec![parallel_step("Inner", vec![approval_step("Approve")])],
                )]
            },
            step_names: &["Outer", "Inner", "Approve"],
            state: "pendingManualApproval",
            step_statuses: &["completed", "completed", "pendingApproval"],
            events: &[
                "executionPending",
                "executionStarted",
                "stepSucceeded",
                "stepSucceeded",
                "stepPendingApproval",
            ],
        },
        Nesting {
            case: "a parallel block between two top-level steps",
            steps: || {
                vec![
                    approval_step("First"),
                    parallel_step("Both", vec![approval_step("Approve")]),
                    approval_step("Last"),
                ]
            },
            step_names: &["First", "Both", "Approve", "Last"],
            state: "pendingManualApproval",
            step_statuses: &["pendingApproval", "notStarted", "notStarted", "notStarted"],
            events: &["executionPending", "executionStarted", "stepPendingApproval"],
        },
        Nesting {
            case: "a parallel block nesting a block this emulator cannot perform",
            steps: || vec![parallel_step("Both", vec![unperformable_step("Flip")])],
            step_names: &["Both", "Flip"],
            state: "failed",
            step_statuses: &["completed", "failed"],
            events: &[
                "executionPending",
                "executionStarted",
                "stepSucceeded",
                "stepFailed",
                "executionFailed",
            ],
        },
        Nesting {
            case: "a parallel block nesting no step at all",
            steps: || vec![parallel_step("Alone", Vec::new())],
            step_names: &["Alone"],
            state: "completed",
            step_statuses: &["completed"],
            events: &[
                "executionPending",
                "executionStarted",
                "stepSucceeded",
                "executionSucceeded",
            ],
        },
    ];

    for Nesting {
        case,
        steps,
        step_names: expected_names,
        state,
        step_statuses: expected_statuses,
        events: expected_events,
    } in cases
    {
        let emulator = Emulator::new();
        let plan_arn = plan_with_steps(&emulator, case, "nesting", steps()).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

        // The start itself records every step of the workflow, nested ones included: the
        // names are a function of the plan, so they do not depend on what the clock has
        // reached by the time this read lands.
        let started = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        let names = step_names(&started);
        assert_eq!(
            names, expected_names,
            "case {case:?}: expected the execution's steps {expected_names:?}, got {names:?}"
        );

        let settled = poll_until_state(&emulator, case, &plan_arn, &execution_id, &[state]).await;
        let statuses = step_statuses(&settled);
        assert_eq!(
            statuses, expected_statuses,
            "case {case:?}: expected step statuses {expected_statuses:?}, got {statuses:?}"
        );
        // The grouping block's own step carries the instants it was reached and left, like
        // any other step the clock has got through.
        for (index, status) in statuses.iter().enumerate() {
            let step = &settled["stepStates"][index];
            let reached = status != "notStarted";
            assert_eq!(
                step["startTime"].is_number(),
                reached,
                "case {case:?}: expected a startTime on step {index} present {reached}, got {step}"
            );
        }

        let timeline = event_types(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            timeline, expected_events,
            "case {case:?}: expected the timeline {expected_events:?}, got {timeline:?}"
        );
    }
}

/// A manual approval a `Parallel` block nests is decided through
/// `ApprovePlanExecutionStep` like any other step, and the execution walks on past it.
#[tokio::test]
async fn an_approval_nested_in_a_parallel_block_is_decided_like_any_other_step() {
    let case = "two approvals nested in one parallel block";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "nested-approvals",
        vec![parallel_step(
            "Both",
            vec![approval_step("Approve"), approval_step("Confirm")],
        )],
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

    for (index, step_name) in ["Approve", "Confirm"].into_iter().enumerate() {
        let waiting = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        let statuses = step_statuses(&waiting);
        assert_eq!(
            statuses.get(index + 1).map(String::as_str),
            Some("pendingApproval"),
            "case {case:?}: expected the nested step {step_name} to be waiting, got {statuses:?}"
        );

        let (status, decided) = decide(&emulator, &plan_arn, &execution_id, step_name, "approve").await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving the nested step {step_name} expected 200, got {status} with \
             {decided}"
        );
    }

    // Read the whole execution back: every step of it, the grouping block included, is
    // done, and the execution ran to its end.
    let done = poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["completed", "completedWithExceptions", "failed", "canceled"],
    )
    .await;
    assert_eq!(
        done["executionState"],
        json!("completed"),
        "case {case:?}: expected completed once both nested approvals were approved, got {}",
        done["executionState"]
    );
    let statuses = step_statuses(&done);
    assert_eq!(
        statuses,
        vec!["completed", "completed", "completed"],
        "case {case:?}: expected every step completed, got {statuses:?}"
    );

    // A completed execution releases its plan, so the plan is deletable again.
    let (status, deleted) = emulator.call("DeletePlan", &json!({"arn": plan_arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeletePlan after completion expected 200, got {status} with {deleted}"
    );
}
