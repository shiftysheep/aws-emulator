// SPDX-License-Identifier: CC0-1.0

//! What `UpdatePlanExecution`'s `resume` does to an execution stopped on a step that
//! FAILED.
//!
//! THE RULE UNDER TEST: a resume puts a paused execution back into what the pause
//! interrupted, and an execution stopped by a step's own failure stands ON that step — so
//! the resume puts it back to performing that step. The step goes back into the execution's
//! way as a step the clock has not reached, timestamped with neither a start nor an end,
//! the clock owes the execution that same step a step-span later, and the step is performed
//! again with the full window its execution block configures. The resume never carries the
//! execution PAST the failed step: taking a step nothing performed out of the way is what
//! `UpdatePlanExecutionStep`'s `skip` does, and that reports the step `skipped` and records
//! a `stepSkipped` event, neither of which a resume writes.
//!
//! The rows differ along what the rule generalises over: how many gates the workflow runs,
//! where the gate that failed sits in that list, the window that closed and the window the
//! next attempt gets (across `ExecutionApprovalConfiguration$timeoutMinutes`' published
//! range — its minimum, its documented default and a day), whether a step follows the
//! failed one, whether a pause was asked for while the execution stood on the failure, and
//! whether the failed gate's name stands for one position of the execution or for several.
//!
//! Every call is driven through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket, so what this suite observes is what an SDK observes: `awsJson1_0`, `POST /`,
//! `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::EXECUTION_START_SPAN;

use crate::switch_support::{
    decide, events_of, get_execution, paused_on_an_undecided_gate, poll_until_state, step_statuses,
    Emulator, PAST_THE_WINDOW,
};

/// The Region every plan below covers beside the one it is executed in.
const TARGET_REGION: &str = "us-west-2";

/// How far the clock is run to let the one transition a resume owes come due: well past the
/// span the clock owes an execution between steps ([`EXECUTION_START_SPAN`]), and far short
/// of the shortest approval window any row configures (one minute, the low bound of the
/// member's published range), so what the run reaches is the step and not the end of its
/// window. Nothing sleeps for it — `Emulator::settle_ahead` applies what the clock WOULD owe
/// at a later instant.
const PROBE: Duration = Duration::from_secs(5);

/// One row of the resume table: the gates the workflow runs, in order, with the window each
/// one's execution block configures, which of them nobody decides, and whether an operator's
/// own pause is holding on top of that failure when the resume arrives.
struct Row {
    case: &'static str,
    /// `(step name, timeoutMinutes)`, from `ExecutionApprovalConfiguration$timeoutMinutes`
    /// (`@range(min: 1)`, `@default: 60`).
    gates: &'static [(&'static str, u32)],
    /// The position of the gate nobody decides, which fails and stops the execution.
    failed: usize,
    /// Whether the case asks for a pause as well while the execution stands on the failed
    /// step: one that is already stopped has no progress left to stop, so the pause is
    /// admitted and changes nothing, and the resume that follows it still goes back to the
    /// step.
    paused_by_the_operator: bool,
}

impl Row {
    /// The name of the gate that failed.
    fn failed_name(&self) -> &'static str {
        self.gates[self.failed].0
    }

    /// The window the failed gate's execution block configures, which its next attempt gets
    /// in full.
    fn window(&self) -> Duration {
        Duration::from_secs(u64::from(self.gates[self.failed].1) * 60)
    }

    /// The statuses the execution reports while it stands on the failed gate: the gates
    /// before it did what they were there for, that one failed, and the rest are steps the
    /// clock has not reached.
    fn failed_statuses(&self) -> Vec<String> {
        self.statuses("failed")
    }

    /// The statuses it reports once the resume has put the gate back in its way and the
    /// clock has reached it again: the same, with that gate waiting for a decision once
    /// more.
    fn retried_statuses(&self) -> Vec<String> {
        self.statuses("pendingApproval")
    }

    fn statuses(&self, on_the_failed_gate: &str) -> Vec<String> {
        self.gates
            .iter()
            .enumerate()
            .map(|(position, _)| {
                if position < self.failed {
                    "completed"
                } else if position == self.failed {
                    on_the_failed_gate
                } else {
                    "notStarted"
                }
                .to_string()
            })
            .collect()
    }
}

/// The rows the retry is asserted on: the failed gate as the only step, as the first of
/// two, in the middle of three behind an approved one, with a redundant pause asked for on
/// top of it, and with its name repeated further down the workflow.
const ROWS: &[Row] = &[
    Row {
        case: "the only step, at the shortest window the member allows",
        gates: &[("OnlyGate", 1)],
        failed: 0,
        paused_by_the_operator: false,
    },
    Row {
        case: "the first of two gates, with the one behind it never reached",
        gates: &[("First", 1), ("Second", 60)],
        failed: 0,
        paused_by_the_operator: false,
    },
    Row {
        case: "the middle of three gates, behind an approved one, with a day-long window \
               behind it",
        gates: &[("Approved", 60), ("Undecided", 1), ("Trailing", 1_440)],
        failed: 1,
        paused_by_the_operator: false,
    },
    Row {
        case: "a pause asked for while the execution already stands on the failed step",
        gates: &[("First", 1), ("Second", 60)],
        failed: 0,
        paused_by_the_operator: true,
    },
    Row {
        case: "two namesakes, the failed one the first of them",
        gates: &[("Gate", 1), ("Gate", 60)],
        failed: 0,
        paused_by_the_operator: false,
    },
];

/// Ask `UpdatePlanExecution` for one action on one execution.
async fn update_execution(
    emulator: &Emulator,
    plan_arn: &str,
    execution_id: &str,
    action: &str,
) -> (u16, Value) {
    emulator
        .call(
            "UpdatePlanExecution",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "action": action,
                "comment": "the operator resumed the switch",
            }),
        )
        .await
}

/// How many events of `kind` naming `step_name` the execution's timeline carries.
fn count_of_event(timeline: &[Value], kind: &str, step_name: &str) -> usize {
    timeline
        .iter()
        .filter(|event| event["type"] == json!(kind) && event["stepName"] == json!(step_name))
        .count()
}

/// Drive `row` to the instant the resume is called from: the gate at `row.failed` has failed
/// with nobody deciding it, and — when the row says so — a pause has been asked for while
/// the execution stands there. Answers the plan ARN and the execution id.
async fn standing_on_the_failed_gate(
    emulator: &Emulator,
    row: &Row,
    plan_name: &str,
) -> (String, String) {
    let case = row.case;
    let (plan_arn, execution_id, paused) = paused_on_an_undecided_gate(
        emulator,
        case,
        plan_name,
        row.gates,
        row.failed,
        TARGET_REGION,
    )
    .await;
    assert_eq!(
        step_statuses(&paused),
        row.failed_statuses(),
        "case {case:?}: expected the execution stopped on the gate that failed, got {}",
        paused["stepStates"]
    );

    if row.paused_by_the_operator {
        let (status, body) = update_execution(emulator, &plan_arn, &execution_id, "pause").await;
        assert_eq!(
            status, 200,
            "case {case:?}: pausing the stopped execution expected 200, got {status} with {body}"
        );
        // There is no progress left to stop: the execution is already stopped on the step
        // that failed, and the pause leaves it standing exactly there.
        let held = get_execution(emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                held["executionState"].clone(),
                json!(step_statuses(&held))
            ),
            (
                json!("pausedByFailedStep"),
                json!(row.failed_statuses())
            ),
            "case {case:?}: expected the pause to change nothing, got {} with {}",
            held["executionState"],
            held["stepStates"]
        );
    }
    (plan_arn, execution_id)
}

/// A resume puts the execution back onto the step that failed — the step is in its way
/// again, the clock reaches that step and not the one behind it, and the decision it was
/// waiting for can be made.
#[tokio::test]
async fn a_resume_puts_the_execution_back_onto_the_step_that_failed() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            standing_on_the_failed_gate(&emulator, row, &format!("retried-{index}")).await;

        let (status, body) = update_execution(&emulator, &plan_arn, &execution_id, "resume").await;
        assert_eq!(
            status, 200,
            "case {case:?}: resuming the stopped execution expected 200, got {status} with {body}"
        );

        // The step is back in the execution's way: whatever the clock has had time to do
        // with it since, it no longer reports the outcome the resume went back to, and
        // nothing claims it was taken out of the way.
        let resumed = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        let retried = step_statuses(&resumed)
            .get(row.failed)
            .cloned()
            .unwrap_or_default();
        assert!(
            retried == "notStarted" || retried == "pendingApproval",
            "case {case:?}: expected the failed gate back in the execution's way, got \
             {retried:?} in {}",
            resumed["stepStates"]
        );
        if retried == "notStarted" {
            // A step the clock has not reached was never performed, so the attempt that
            // failed leaves it timestamped with neither a start nor an end.
            let step = &resumed["stepStates"][row.failed];
            assert!(
                step.get("startTime").is_none_or(Value::is_null)
                    && step.get("endTime").is_none_or(Value::is_null),
                "case {case:?}: expected the retried gate timestamped with neither a start nor \
                 an end, got {step}"
            );
        }

        // A step-span later the clock has reached that same gate again — not the one behind
        // it, which the workflow never got to.
        emulator.settle_ahead(EXECUTION_START_SPAN + PROBE);
        let standing = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        let reported = step_statuses(&standing);
        assert_eq!(
            reported,
            row.retried_statuses(),
            "case {case:?}: expected the execution standing on the gate that failed, got \
             {reported:?}"
        );

        // The timeline says the same: the step was reached a second time, and nothing
        // records it as skipped — the one way a step nothing performed is taken out of the
        // execution's way.
        let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let skipped = count_of_event(&timeline, "stepSkipped", row.failed_name());
        assert_eq!(
            skipped, 0,
            "case {case:?}: a resume takes no step out of the way, so no stepSkipped event, got \
             {skipped}"
        );
        let reached = count_of_event(&timeline, "stepPendingApproval", row.failed_name());
        assert_eq!(
            reached, 2,
            "case {case:?}: expected the gate reached a second time, got {reached} \
             stepPendingApproval events for it in {timeline:?}"
        );

        // And the decision the step was waiting for is there to make again: the retried gate
        // is approved and reports what it reached, read back through GetPlanExecution.
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            row.failed_name(),
            "approve",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving the retried {} expected 200, got {status} with {body}",
            row.failed_name()
        );
        let decided = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            step_statuses(&decided).get(row.failed).map(String::as_str),
            Some("completed"),
            "case {case:?}: expected the retried gate completed, got {}",
            decided["stepStates"]
        );
    }
}

/// The attempt the resume goes back to is a real one: the step gets the full window its
/// execution block configures, and a window that closes undecided again stops the execution
/// on that same step — never on the step behind it.
#[tokio::test]
async fn the_step_a_resume_goes_back_to_gets_its_window_again() {
    for (index, row) in ROWS.iter().take(3).enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            standing_on_the_failed_gate(&emulator, row, &format!("rewindow-{index}")).await;

        let (status, body) = update_execution(&emulator, &plan_arn, &execution_id, "resume").await;
        assert_eq!(
            status, 200,
            "case {case:?}: resuming the stopped execution expected 200, got {status} with {body}"
        );
        emulator.settle_ahead(EXECUTION_START_SPAN + PROBE);
        let standing = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        assert_eq!(
            step_statuses(&standing),
            row.retried_statuses(),
            "case {case:?}: expected the execution standing on the gate that failed, got {}",
            standing["stepStates"]
        );

        // Nobody decides it this time either, and the window it was given closes: the step
        // failed again and the execution is stopped on it again, with the step behind it
        // still one the clock has never reached.
        emulator.settle_ahead(row.window() + PAST_THE_WINDOW);
        let stopped = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pausedByFailedStep"],
        )
        .await;
        assert_eq!(
            step_statuses(&stopped),
            row.failed_statuses(),
            "case {case:?}: expected the execution stopped on the same gate, got {}",
            stopped["stepStates"]
        );
        let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let failures = count_of_event(&timeline, "stepFailed", row.failed_name());
        assert_eq!(
            failures, 2,
            "case {case:?}: expected the second attempt's failure on the timeline, got \
             {failures} stepFailed events for the gate in {timeline:?}"
        );
    }
}
