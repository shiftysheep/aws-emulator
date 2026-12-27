// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a step that reaches a negative outcome of its own records an
//! event of its OWN on the execution's timeline — `stepFailed`, naming that step and
//! carrying what it failed with — before the event that says what the failure did to the
//! execution around it.
//!
//! The rule is about the step status, not about one kind of block and not about what moved
//! the step: whichever way a step reaches `failed` (an execution block nothing here
//! performs, whatever type it is and wherever in the workflow it sits, an approval window
//! that closed with nobody deciding it, or an operator's decline of the approval a step was
//! waiting on), `GetPlanExecution` reporting that step `failed` and
//! `ListPlanExecutionEvents` are two readings of the same thing, so a timeline filtered
//! by the step's name answers with that step's failure rather than with nothing.
//!
//! A `CustomActionLambda` step whose invocation fails is the same rule reached through
//! the one block type this emulator performs; it is asserted where that block is driven
//! end to end, in [`crate::custom_action_lambda_step`].
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::{
    APPROVAL_DECLINED_REASON, APPROVAL_TIMEOUT_REASON, UNSUPPORTED_EXECUTION_REASON,
};

use crate::route53_health_checks::health_check_step;
use crate::switch_support::{
    approval_step_with_window, decide, events_of, get_execution, plan_with_steps,
    poll_until_state, start_execution, step_statuses, unperformable_step, Emulator,
    PAST_THE_WINDOW,
};

/// The Region an `activate` execution of every plan here targets.
const ACTIVATING: &str = "us-west-2";

/// One step carrying a parallel execution block: it configures no work of its own, only
/// the steps it nests, each of which is a step of the execution in its own right.
fn parallel_step(name: &str, nested: Vec<Value>) -> Value {
    json!({
        "name": name,
        "executionBlockType": "Parallel",
        "executionBlockConfiguration": {
            "parallelConfig": {"steps": nested}
        }
    })
}

/// One row of the step-failure table: a workflow, the step of it that fails, and what the
/// timeline carries once it has.
struct Failure {
    case: &'static str,
    /// The `activate` workflow's steps.
    steps: fn() -> Vec<Value>,
    /// The name of the step that fails, and its position in the flattened step list
    /// `GetPlanExecution` reports.
    step: &'static str,
    index: usize,
    /// The `StepStatus` of every step once the failure is recorded.
    step_statuses: &'static [&'static str],
    /// The `ExecutionState` the execution reports then — a failure that ENDS the execution
    /// and one it leaves standing on the step are both failures of the step.
    state: &'static str,
    /// What the step failed with, as its own event carries it.
    reason: &'static str,
    /// The whole timeline, oldest first.
    events: &'static [&'static str],
    /// The `Approval` value an operator decides the failing step with, for a row whose
    /// step fails by a DECISION rather than by the clock; every gate before it is approved,
    /// so the failing step is reached the way a real run reaches it. `None` leaves the
    /// clock to fail the step on its own.
    decision: Option<&'static str>,
    /// How far past now the case settles the store, so nothing waits out a window measured
    /// in minutes.
    settle_ahead: Duration,
}

/// The window the approval row's gate gives the decision, in minutes:
/// `ExecutionApprovalConfiguration$timeoutMinutes`, whose published range starts at 1.
const GATE_MINUTES: u32 = 1;

/// The window a gate a row DECIDES gives that decision, in minutes: wide enough that the
/// instant a row settles ahead to in order to reach the gate is nowhere near its close, so
/// what fails the step is the decision rather than the window.
const GATE_WINDOW_MINUTES: u32 = 60;

/// The rows differ along what the rule generalises over: the kind of execution block the
/// failing step configures, where in the workflow it sits (first, behind a completed step,
/// nested inside a parallel block), the way it reached `failed` (the clock, or an
/// operator's decline), and what that failure did to the execution.
const ROWS: &[Failure] = &[
    Failure {
        case: "an ARC routing control block, the only step of the workflow",
        steps: || vec![unperformable_step("Flip")],
        step: "Flip",
        index: 0,
        step_statuses: &["failed"],
        state: "failed",
        reason: UNSUPPORTED_EXECUTION_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepFailed",
            "executionFailed",
        ],
        settle_ahead: PAST_THE_WINDOW,
        decision: None,
    },
    Failure {
        case: "a Route 53 health check block, a second unperformable block type",
        steps: || {
            vec![health_check_step(
                "Shift",
                "Z0123456789ABCDEFGHIJ",
                "www.example.com",
                json!([]),
            )]
        },
        step: "Shift",
        index: 0,
        step_statuses: &["failed"],
        state: "failed",
        reason: UNSUPPORTED_EXECUTION_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepFailed",
            "executionFailed",
        ],
        settle_ahead: PAST_THE_WINDOW,
        decision: None,
    },
    Failure {
        case: "an unperformable block nested in a parallel block",
        steps: || vec![parallel_step("Both", vec![unperformable_step("Flip")])],
        step: "Flip",
        index: 1,
        step_statuses: &["completed", "failed"],
        state: "failed",
        reason: UNSUPPORTED_EXECUTION_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepSucceeded",
            "stepFailed",
            "executionFailed",
        ],
        settle_ahead: PAST_THE_WINDOW,
        decision: None,
    },
    Failure {
        case: "an unperformable block with a step behind it the clock never reaches",
        steps: || {
            vec![
                unperformable_step("Flip"),
                approval_step_with_window("Approve", 60),
            ]
        },
        step: "Flip",
        index: 0,
        step_statuses: &["failed", "notStarted"],
        state: "failed",
        reason: UNSUPPORTED_EXECUTION_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepFailed",
            "executionFailed",
        ],
        settle_ahead: PAST_THE_WINDOW,
        decision: None,
    },
    Failure {
        case: "an approval window that closed with nobody deciding it",
        steps: || vec![approval_step_with_window("Approve", GATE_MINUTES)],
        step: "Approve",
        index: 0,
        step_statuses: &["failed"],
        state: "pausedByFailedStep",
        reason: APPROVAL_TIMEOUT_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepPendingApproval",
            "stepFailed",
            "stepPausedByError",
        ],
        settle_ahead: Duration::from_secs(GATE_MINUTES as u64 * 60 + PAST_THE_WINDOW.as_secs()),
        decision: None,
    },
    Failure {
        case: "a manual approval an operator declined, the only step of the workflow",
        steps: || vec![approval_step_with_window("Approve", GATE_WINDOW_MINUTES)],
        step: "Approve",
        index: 0,
        step_statuses: &["failed"],
        state: "canceled",
        reason: APPROVAL_DECLINED_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepPendingApproval",
            "stepFailed",
            "executionCanceled",
        ],
        settle_ahead: PAST_THE_WINDOW,
        decision: Some("decline"),
    },
    Failure {
        case: "a declined approval behind an approved one, with a step behind it unreached",
        steps: || {
            vec![
                approval_step_with_window("First", GATE_WINDOW_MINUTES),
                approval_step_with_window("Approve", GATE_WINDOW_MINUTES),
                approval_step_with_window("Confirm", GATE_WINDOW_MINUTES),
            ]
        },
        step: "Approve",
        index: 1,
        step_statuses: &["completed", "failed", "notStarted"],
        state: "canceled",
        reason: APPROVAL_DECLINED_REASON,
        events: &[
            "executionPending",
            "executionStarted",
            "stepPendingApproval",
            "stepSucceeded",
            "stepPendingApproval",
            "stepFailed",
            "executionCanceled",
        ],
        settle_ahead: PAST_THE_WINDOW,
        decision: Some("decline"),
    },
];

/// The name of the step of `execution` that is waiting for an approval decision, if one
/// is.
fn step_awaiting_approval(execution: &Value) -> Option<String> {
    execution["stepStates"]
        .as_array()?
        .iter()
        .find(|step| step["status"].as_str() == Some("pendingApproval"))
        .and_then(|step| step["name"].as_str())
        .map(str::to_string)
}

/// The `type` of every event of a timeline, oldest first.
fn types(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .map(|event| event["type"].as_str().unwrap_or_default())
        .collect()
}

/// The events `ListPlanExecutionEvents` reports for ONE step of one execution.
async fn events_of_step(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    step_name: &str,
) -> Vec<Value> {
    let (status, page) = emulator
        .call(
            "ListPlanExecutionEvents",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "name": step_name,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlanExecutionEvents for step {step_name:?} expected 200, got \
         {status} with {page}"
    );
    page["items"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_failed_step_records_its_own_failure_event_naming_it_and_why() {
    for Failure {
        case,
        steps,
        step,
        index,
        step_statuses: expected_statuses,
        state,
        reason,
        events,
        settle_ahead,
        decision,
    } in ROWS
    {
        let emulator = Emulator::new();
        let plan_arn = plan_with_steps(&emulator, case, "failures", steps()).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, ACTIVATING).await;

        // The transition is the clock's, applied at the instant it comes due rather than
        // waited for.
        emulator.settle_ahead(*settle_ahead);
        if let Some(approval) = decision {
            // The row's step fails by an operator's decision: every gate before it is
            // approved so the failing step is reached the way a real run reaches it, and
            // the row's decision is what lands on the step itself.
            loop {
                let waiting = poll_until_state(
                    &emulator,
                    case,
                    &plan_arn,
                    &execution_id,
                    &["pendingManualApproval"],
                )
                .await;
                let gate = step_awaiting_approval(&waiting).unwrap_or_default();
                assert!(
                    !gate.is_empty(),
                    "case {case:?}: expected a gate waiting for a decision, got {}",
                    waiting["stepStates"]
                );
                let deciding_the_row = gate == *step;
                let value = if deciding_the_row { *approval } else { "approve" };
                let (status, body) =
                    decide(&emulator, &plan_arn, &execution_id, &gate, value).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: {value} of {gate:?} expected 200, got {status} with {body}"
                );
                if deciding_the_row {
                    break;
                }
                emulator.settle_ahead(*settle_ahead);
            }
        }
        let settled = poll_until_state(&emulator, case, &plan_arn, &execution_id, &[state]).await;

        let got_statuses = step_statuses(&settled);
        assert_eq!(
            got_statuses, *expected_statuses,
            "case {case:?}: expected step statuses {expected_statuses:?}, got {got_statuses:?}"
        );

        // The whole timeline: the step's own failure precedes what the failure did to the
        // execution.
        let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let got_types = types(&timeline);
        assert_eq!(
            got_types, *events,
            "case {case:?}: expected the timeline {events:?}, got {got_types:?}"
        );

        // The failure event names the step the execution died on and says what it failed
        // with, so nothing is left to guess.
        let failure = timeline
            .iter()
            .find(|event| event["type"] == json!("stepFailed"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            failure["stepName"],
            json!(step),
            "case {case:?}: expected the stepFailed event to name {step:?}, got {failure}"
        );
        assert_eq!(
            failure["error"],
            json!(reason),
            "case {case:?}: expected the failure reason on the stepFailed event, got {failure}"
        );

        // And the two readings agree: the step `GetPlanExecution` reports failed has that
        // failure on its OWN filtered timeline.
        assert_eq!(
            settled["stepStates"][*index]["status"],
            json!("failed"),
            "case {case:?}: expected step {step:?} failed, got {}",
            settled["stepStates"][*index]
        );
        let filtered = events_of_step(&emulator, case, &plan_arn, &execution_id, step).await;
        let filtered_types = types(&filtered);
        assert!(
            filtered_types.contains(&"stepFailed"),
            "case {case:?}: expected the failed step's own event on its filtered timeline, \
             got {filtered_types:?}"
        );
        assert!(
            filtered
                .iter()
                .all(|event| event["stepName"] == json!(step)),
            "case {case:?}: a filtered timeline carried another step's event: {filtered:?}"
        );
    }
}

/// The step the execution never reached has no event of its own: the rule writes a failure
/// event for the step that FAILED, not for every step of the workflow.
#[tokio::test]
async fn a_step_the_clock_never_reached_has_no_event_of_its_own() {
    let case = "a step behind one that failed";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "unreached",
        vec![
            unperformable_step("Flip"),
            approval_step_with_window("Approve", 60),
        ],
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, ACTIVATING).await;
    emulator.settle_ahead(PAST_THE_WINDOW);
    let settled = poll_until_state(&emulator, case, &plan_arn, &execution_id, &["failed"]).await;
    assert_eq!(
        settled["stepStates"][1]["status"],
        json!("notStarted"),
        "case {case:?}: expected the step behind the failure unreached, got {}",
        settled["stepStates"][1]
    );

    let filtered = events_of_step(&emulator, case, &plan_arn, &execution_id, "Approve").await;
    assert!(
        filtered.is_empty(),
        "case {case:?}: expected no events for a step the clock never reached, got {filtered:?}"
    );

    // A read of the execution did not change what the next caller sees.
    let again = get_execution(&emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        types(&events_of(&emulator, case, &plan_arn, &execution_id).await),
        vec!["executionPending", "executionStarted", "stepFailed", "executionFailed"],
        "case {case:?}: reading the execution changed its timeline, now {again}"
    );
}
