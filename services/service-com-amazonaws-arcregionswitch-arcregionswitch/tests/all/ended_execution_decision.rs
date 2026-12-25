// SPDX-License-Identifier: CC0-1.0

//! A manual-approval decision addressed at an execution the plan DID issue and that has
//! ended.
//!
//! THE RULE UNDER TEST: an operator call addressed at an execution by its `(planArn,
//! executionId)` pair is answered about THAT execution — resolved from the executions the
//! plan holds, never from whichever execution the plan happens to be running — so only a
//! pair this emulator holds no execution under is the not-found about the execution, and
//! an execution it does hold that has reached a state it never leaves is refused the one
//! way for having ended, whatever OTHER execution of the same plan is ongoing at the time.
//!
//! For `ApprovePlanExecutionStep` that refusal is the modelled `ResourceNotFoundException`
//! (HTTP 404) whose sentence names the plan the request named
//! ([`state::no_ongoing_execution_message`]): a decision needs an execution still running
//! to apply to. The id of an execution the plan never issued keeps its own sentence
//! ([`state::execution_not_found_message`]), so the two misses stay distinguishable.
//!
//! The rows span what the rule generalises over: how the addressed execution ended, and
//! whether a NEWER execution of the same plan is ongoing while the decision is made.
//! `approve_plan_execution_step.rs` pins the refusal where the plan is ongoing nothing;
//! this suite pins that the answer does not depend on that.

use serde_json::json;
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;

use crate::switch_support::{
    approval_step, decide, error_code, error_message, get_execution, plan_with_steps,
    poll_until_state, start_execution, unperformable_step, Emulator,
};

/// A well-formed `ExecutionId` — `<region>/<16 hex digits>`, the form
/// `RecoveryExecutionId` spells — that no plan of these cases ever issued.
const NEVER_ISSUED: &str = "us-west-2/0123456789abcdef";

/// How the execution the decision is addressed at reached a state it never leaves.
#[derive(Clone, Copy)]
enum Ending {
    /// Its waiting step was declined, which cancels the execution.
    Declined,
    /// Its waiting step was approved, and the clock then reached a step this emulator
    /// cannot perform, which fails the execution.
    ApprovedThenFailedAtAnUnperformableStep,
    /// `CancelPlanExecution` stopped it while it waited for the decision.
    Canceled,
}

/// Drive a fresh plan to an execution that has ENDED the row's way, and answer the plan
/// ARN and that execution's id.
async fn ended_execution(emulator: &Emulator, case: &str, ending: Ending) -> (String, String) {
    // The gate first, and behind it a step this emulator cannot perform: the same plan
    // serves every row, so what differs between them is only how the execution ended.
    let plan_arn = plan_with_steps(
        emulator,
        case,
        "ended",
        vec![approval_step("Approve"), unperformable_step("ScaleUp")],
    )
    .await;
    let execution_id = start_execution(emulator, case, &plan_arn, "us-west-2").await;
    poll_until_state(
        emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;

    match ending {
        Ending::Declined => {
            let (status, body) = decide(emulator, &plan_arn, &execution_id, "Approve", "decline")
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: declining the waiting step expected 200, got {status} with {body}"
            );
            poll_until_state(emulator, case, &plan_arn, &execution_id, &["canceled"]).await;
        }
        Ending::ApprovedThenFailedAtAnUnperformableStep => {
            let (status, body) = decide(emulator, &plan_arn, &execution_id, "Approve", "approve")
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: approving the waiting step expected 200, got {status} with {body}"
            );
            poll_until_state(emulator, case, &plan_arn, &execution_id, &["failed"]).await;
        }
        Ending::Canceled => {
            let (status, body) = emulator
                .call(
                    "CancelPlanExecution",
                    &json!({
                        "planArn": plan_arn,
                        "executionId": execution_id,
                        "comment": "stopped by the operator",
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CancelPlanExecution expected 200, got {status} with {body}"
            );
            poll_until_state(emulator, case, &plan_arn, &execution_id, &["canceled"]).await;
        }
    }
    (plan_arn, execution_id)
}

/// A decision on an execution that has ended is refused the same way whatever else the
/// plan is running, and the execution it names is plainly still held.
#[tokio::test]
async fn a_decision_on_an_ended_execution_is_refused_for_having_ended() {
    // The rows differ along what the rule generalises over: how the addressed execution
    // ended, and whether a newer execution of the same plan is ongoing meanwhile.
    let rows = [
        ("declined, the plan ongoing nothing", Ending::Declined, false),
        (
            "declined, a newer execution waiting on its gate",
            Ending::Declined,
            true,
        ),
        (
            "failed at an unperformable step, the plan ongoing nothing",
            Ending::ApprovedThenFailedAtAnUnperformableStep,
            false,
        ),
        (
            "failed at an unperformable step, a newer execution waiting on its gate",
            Ending::ApprovedThenFailedAtAnUnperformableStep,
            true,
        ),
        ("canceled, the plan ongoing nothing", Ending::Canceled, false),
        (
            "canceled, a newer execution waiting on its gate",
            Ending::Canceled,
            true,
        ),
    ];

    for (case, ending, start_another) in rows {
        let emulator = Emulator::new();
        let (plan_arn, ended_id) = ended_execution(&emulator, case, ending).await;

        // The plan plainly still holds the execution the decision addresses.
        let ended = get_execution(&emulator, case, &plan_arn, &ended_id).await;
        let reached = ended["executionState"].as_str().unwrap_or_default();
        assert!(
            ["canceled", "failed"].contains(&reached),
            "case {case:?}: expected the execution in a state it never leaves, got {reached:?}"
        );

        let ongoing_id = if start_another {
            let id = start_execution(&emulator, case, &plan_arn, "us-west-2").await;
            poll_until_state(&emulator, case, &plan_arn, &id, &["pendingManualApproval"]).await;
            assert_ne!(
                id, ended_id,
                "case {case:?}: the newer execution must be another execution"
            );
            Some(id)
        } else {
            None
        };

        // Every decision on the ended execution — either verdict, on the step it stood
        // on, on one behind it, and on one it never ran — is the ended-execution refusal.
        for approval in ["approve", "decline"] {
            for step_name in ["Approve", "ScaleUp", "NoSuchStep"] {
                let (status, body) =
                    decide(&emulator, &plan_arn, &ended_id, step_name, approval).await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: {approval} on {step_name} expected 404, got {status} with \
                     {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case:?}: {approval} on {step_name} expected \
                     ResourceNotFoundException, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    state::no_ongoing_execution_message(&plan_arn),
                    "case {case:?}: {approval} on {step_name} expected the ended-execution \
                     refusal, got {body}"
                );
            }
        }

        // An id the plan never issued keeps the other sentence: the two misses stay apart.
        assert_ne!(
            NEVER_ISSUED, ended_id,
            "case {case:?}: the unissued id must name no execution of this plan"
        );
        let (status, body) = decide(&emulator, &plan_arn, NEVER_ISSUED, "Approve", "approve").await;
        assert_eq!(
            status, 404,
            "case {case:?}: an unissued id expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            state::execution_not_found_message(NEVER_ISSUED),
            "case {case:?}: an unissued id expected the execution-not-found sentence, got {body}"
        );

        // The refusals changed nothing: the ended execution reads exactly as before, and
        // the ongoing one is still waiting on the step it can still have decided.
        let after = get_execution(&emulator, case, &plan_arn, &ended_id).await;
        assert_eq!(
            after, ended,
            "case {case:?}: a refused decision changed the ended execution: expected {ended}, got \
             {after}"
        );
        if let Some(ongoing_id) = ongoing_id {
            let waiting = get_execution(&emulator, case, &plan_arn, &ongoing_id).await;
            assert_eq!(
                waiting["executionState"],
                json!("pendingManualApproval"),
                "case {case:?}: expected the newer execution still waiting, got {}",
                waiting["executionState"]
            );
            let (status, body) =
                decide(&emulator, &plan_arn, &ongoing_id, "Approve", "approve").await;
            assert_eq!(
                status, 200,
                "case {case:?}: the ongoing execution's gate expected to stay decidable, got \
                 {status} with {body}"
            );
        }
    }
}

/// The operator calls that resolve the same `(planArn, executionId)` pair agree on which
/// resource the request addressed: an ended execution is refused for its state by all of
/// them, and only an id the plan never issued is the not-found about the execution.
#[tokio::test]
async fn the_operator_calls_agree_on_an_ended_execution() {
    let case = "an ended execution, a newer one ongoing";
    let emulator = Emulator::new();
    let (plan_arn, ended_id) = ended_execution(&emulator, case, Ending::Declined).await;
    let ongoing_id = start_execution(&emulator, case, &plan_arn, "us-west-2").await;
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &ongoing_id,
        &["pendingManualApproval"],
    )
    .await;

    // Each row is one operator call on the ended execution: its arguments and the HTTP
    // status it answers an execution that has ended with. `ApprovePlanExecutionStep`
    // answers through the modelled not-found that names the plan, its two siblings
    // through the modelled state error that names the state; what every row shares is
    // that an execution the plan HOLDS is never answered with the sentence for an id the
    // plan does not hold.
    let rows: [(&str, serde_json::Value, u16); 3] = [
        (
            "UpdatePlanExecution",
            json!({"action": "pause", "comment": "after the fact"}),
            400,
        ),
        (
            "UpdatePlanExecutionStep",
            json!({"stepName": "Approve", "actionToTake": "skip", "comment": "after the fact"}),
            400,
        ),
        (
            "ApprovePlanExecutionStep",
            json!({"stepName": "Approve", "approval": "approve"}),
            404,
        ),
    ];
    for (operation, arguments, ended_status) in rows {
        let call = |execution_id: &str| {
            let mut body = arguments.clone();
            body["planArn"] = json!(plan_arn);
            body["executionId"] = json!(execution_id);
            body
        };

        let (status, answered) = emulator.call(operation, &call(&ended_id)).await;
        assert_eq!(
            status, ended_status,
            "case {case:?}: {operation} on the ended execution expected {ended_status}, got \
             {status} with {answered}"
        );
        assert_ne!(
            error_message(&answered),
            state::execution_not_found_message(&ended_id),
            "case {case:?}: {operation} answered the ended execution with the sentence for an id \
             the plan never issued: {answered}"
        );

        let (status, answered) = emulator.call(operation, &call(NEVER_ISSUED)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: {operation} on an unissued id expected 404, got {status} with \
             {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: {operation} on an unissued id expected ResourceNotFoundException, got \
             {answered}"
        );
        assert_eq!(
            error_message(&answered),
            state::execution_not_found_message(NEVER_ISSUED),
            "case {case:?}: {operation} on an unissued id expected the execution-not-found \
             sentence, got {answered}"
        );
    }
}
