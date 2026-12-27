// SPDX-License-Identifier: CC0-1.0

//! The refusals `UpdatePlanExecutionStep` makes because of the state the execution or the
//! step it addresses is IN, and the error shape each of them carries.
//!
//! THE RULE UNDER TEST: a request this service refuses because the LIFECYCLE of the
//! resource it addresses has moved past the operation — the step has already ended, or the
//! whole execution has — is answered with the service's own modelled `IllegalStateException`
//! (HTTP 400), the shape the model documents for exactly that, and never with the synthetic
//! `smithy.framework` shape, which this service's model does not declare. Neither which
//! ended status refuses (`completed`, `skipped`) nor which ended execution state, nor which
//! `UpdatePlanExecutionStepAction` asks, changes the shape; each refusal carries its own
//! sentence. A step the clock has not reached YET is the other bucket — the request names a
//! step the action is not valid for — and lives in `skip_of_a_not_started_step`.
//!
//! The table spans what the rule generalises over: the status the step is refused from
//! (`completed`, `skipped`), the execution state it is refused from, and both actions the
//! `UpdatePlanExecutionStepAction` enum declares.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, decide, error_code, error_message, get_execution, plan_with_steps,
    poll_until_state, start_execution, step_statuses, update_step, Emulator, DELIVERY_DEADLINE,
    POLL_INTERVAL,
};

/// The Region the executions below are started in, beside the one their plan is created
/// in.
const TARGET_REGION: &str = "us-west-2";

/// Every action the model declares for this operation
/// (`smithy_query(query="shape", shape="UpdatePlanExecutionStepAction",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `switchToUngraceful | skip`).
const ACTIONS: [&str; 2] = ["skip", "switchToUngraceful"];

/// What the shape the service models for a state refusal is called on the wire.
const STATE_REFUSAL: &str = "IllegalStateException";

/// Poll `GetPlanExecution` until the execution's steps report `expected`, or the generous
/// [`DELIVERY_DEADLINE`] passes; answers the execution as last read.
///
/// Waits for the CONDITION rather than for a duration, so nothing here depends on how fast
/// the host runs.
async fn poll_until_steps(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    expected: &[&str],
) -> Value {
    let deadline = std::time::Instant::now() + DELIVERY_DEADLINE;
    loop {
        let execution = get_execution(emulator, case, plan_arn, execution_id).await;
        if step_statuses(&execution) == expected {
            return execution;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the steps to report {expected:?}, they report {}",
            execution["stepStates"]
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert ONE state refusal: HTTP 400, the modelled shape, the sentence it carries, and
/// that the refused call left the execution exactly as it found it.
async fn refused_by_state(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    step_name: &str,
    action: &str,
    expected_message: &str,
) {
    let before = get_execution(emulator, case, plan_arn, execution_id).await;
    let (status, body) = update_step(emulator, plan_arn, execution_id, step_name, action).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, STATE_REFUSAL),
        "case {case:?}: expected 400 {STATE_REFUSAL}, got {status} with {body}"
    );
    // The synthetic shape names the framework's own namespace; a shape the SERVICE models
    // never does, so this is what tells the two apart on the wire.
    let rendered = body["__type"].as_str().unwrap_or_default().to_string();
    assert!(
        !rendered.contains("smithy.framework"),
        "case {case:?}: expected a shape this service models, got {rendered:?}"
    );
    assert_eq!(
        error_message(&body),
        expected_message,
        "case {case:?}: expected the service's own sentence, got {body}"
    );

    let after = get_execution(emulator, case, plan_arn, execution_id).await;
    assert_eq!(
        step_statuses(&after),
        step_statuses(&before),
        "case {case:?}: the refused update changed the steps: expected {}, got {}",
        before["stepStates"],
        after["stepStates"]
    );
    assert_eq!(
        after["executionState"], before["executionState"],
        "case {case:?}: the refused update changed the execution state: expected {}, got {}",
        before["executionState"], after["executionState"]
    );
}

/// The message a step that has already ended is refused with, for the status it ended as
/// and what the update would have done to it.
fn step_ended_message(step_name: &str, execution_id: &str, status: &str, effect: &str) -> String {
    format!(
        "The step {step_name} of execution {execution_id} is {status} and can no longer be \
         {effect}"
    )
}

/// What each action would have done to the step, as the refusal words it.
fn effect_of(action: &str) -> &'static str {
    match action {
        "skip" => "skipped",
        _ => "switched to ungraceful mode",
    }
}

/// A step that has already ended is refused the MODELLED state error, for every status it
/// can have ended as and every action that could have been asked of it.
#[tokio::test]
async fn a_step_that_has_already_ended_is_refused_the_modelled_state_error() {
    let case = "an execution past its first gate";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "ended-step",
        vec![
            approval_step("First"),
            approval_step("Second"),
            approval_step("Third"),
        ],
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
    poll_until_steps(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingApproval", "notStarted", "notStarted"],
    )
    .await;

    // The first gate is decided, so it ends as `completed` and the clock reaches the next.
    let (status, body) = decide(&emulator, &plan_arn, &execution_id, "First", "approve").await;
    assert_eq!(
        status, 200,
        "case {case:?}: approving First expected 200, got {status} with {body}"
    );
    poll_until_steps(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["completed", "pendingApproval", "notStarted"],
    )
    .await;

    // The second gate is taken out of the way, so it ends as `skipped` and the clock
    // reaches the third — leaving one step ended each way the operator path produces.
    let (status, body) = update_step(&emulator, &plan_arn, &execution_id, "Second", "skip").await;
    assert_eq!(
        status, 200,
        "case {case:?}: skipping Second expected 200, got {status} with {body}"
    );
    poll_until_steps(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["completed", "skipped", "pendingApproval"],
    )
    .await;

    // One row per (ended status, action) pair: the status a step can be refused from, and
    // each action the model declares.
    for (step_name, ended_as) in [("First", "completed"), ("Second", "skipped")] {
        for action in ACTIONS {
            refused_by_state(
                &emulator,
                &format!("{case}, {action} on the {ended_as} {step_name}"),
                &plan_arn,
                &execution_id,
                step_name,
                action,
                &step_ended_message(step_name, &execution_id, ended_as, effect_of(action)),
            )
            .await;
        }
    }
}

/// An execution that has reached a state it never leaves has no step left to update: every
/// step and every action is refused the MODELLED state error, naming that state.
#[tokio::test]
async fn an_execution_that_has_ended_refuses_every_step_update() {
    let case = "a canceled execution";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "ended-execution",
        vec![approval_step("First"), approval_step("Second")],
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
    poll_until_steps(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingApproval", "notStarted"],
    )
    .await;

    let (status, body) = emulator
        .call(
            "CancelPlanExecution",
            &json!({"planArn": plan_arn, "executionId": execution_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CancelPlanExecution expected 200, got {status} with {body}"
    );
    poll_until_state(&emulator, case, &plan_arn, &execution_id, &["canceled"]).await;

    // The step the execution stood on and the one queued behind it alike, for both
    // actions: the execution's own state is what refuses them.
    let expected = format!(
        "The execution {execution_id} of plan {plan_arn} is canceled and its steps can no \
         longer be updated"
    );
    for step_name in ["First", "Second"] {
        for action in ACTIONS {
            refused_by_state(
                &emulator,
                &format!("{case}, {action} on {step_name}"),
                &plan_arn,
                &execution_id,
                step_name,
                action,
                &expected,
            )
            .await;
        }
    }
}
