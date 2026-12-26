// SPDX-License-Identifier: CC0-1.0

//! Which step `UpdatePlanExecutionStep`'s `skip` is about once the execution has been
//! carried PAST the step the call names.
//!
//! THE RULE UNDER TEST: the skip takes out of the execution's way the one step the
//! execution is stopped on — the step it is waiting for an outcome on, or the step whose
//! negative outcome stopped it. A step the execution has already been carried past (a gate
//! it decided, and the workflow ran on from) is behind it, so there is nothing left to take
//! out of its way: the call is the modelled state refusal, the record is left exactly as it
//! stood, and the step the execution really is standing on keeps its status, its full
//! approval window and the decision it is waiting for. A name that stands for several
//! positions resolves the same way — about the occurrence the execution can still act on,
//! never the one behind it.
//!
//! The rows differ along what the rule generalises over: how many gates the workflow runs,
//! where the gate the execution was carried past sits in that list, how long a window the
//! gate the execution was carried on to configures (across
//! `ExecutionApprovalConfiguration$timeoutMinutes`' published range — its minimum, its
//! documented default and a day), whether a step follows the one the execution now stands
//! on, and whether the name the call carries stands for one position of the execution or for
//! several.
//!
//! Every call is driven through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket, so what this suite observes is what an SDK observes: `awsJson1_0`, `POST /`,
//! `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::Duration;

use serde_json::json;

use crate::switch_support::{
    approval_step_with_window, decide, error_code, error_message, event_types, get_execution,
    plan_with_steps, poll_until_state, start_execution, step_statuses, update_step, Emulator,
};

/// The Region every plan below covers beside the one it is executed in.
const TARGET_REGION: &str = "us-west-2";

/// How far the clock is run after the refused call: well past the span the clock owes an
/// execution between steps, and far short of the shortest approval window any row configures
/// (one minute, the low bound of the member's published range). A skip that had replaced the
/// standing step's window with that span would have come due inside it. Nothing sleeps for it
/// — `Emulator::settle_ahead` applies what the clock WOULD owe at a later instant.
const PROBE: Duration = Duration::from_secs(5);

/// One row of the carried-past table: the gates the workflow runs, in order, with the window
/// each one's execution block configures, and the position the execution stands on once
/// every gate before it has been approved.
struct Row {
    case: &'static str,
    /// `(step name, timeoutMinutes)`, from `ExecutionApprovalConfiguration$timeoutMinutes`
    /// (`@range(min: 1)`, `@default: 60`).
    gates: &'static [(&'static str, u32)],
    /// The position the execution stands on; every gate in front of it is decided, so the
    /// one just before it is the gate the execution was carried past.
    standing: usize,
}

impl Row {
    /// The name of the gate the execution was carried past — the step every case below aims
    /// its skip at.
    fn carried_past_name(&self) -> &'static str {
        self.gates[self.standing - 1].0
    }

    /// The statuses the execution reports once it has been carried past that gate: the gates
    /// in front of the one it stands on did what they were there for, that one is waiting for
    /// a decision, and the rest are steps the clock has not reached.
    fn carried_past_statuses(&self) -> Vec<String> {
        self.gates
            .iter()
            .enumerate()
            .map(|(position, _)| {
                match position.cmp(&self.standing) {
                    std::cmp::Ordering::Less => "completed",
                    std::cmp::Ordering::Equal => "pendingApproval",
                    std::cmp::Ordering::Greater => "notStarted",
                }
                .to_string()
            })
            .collect()
    }
}

/// The rows the refusal is asserted on, each with a gate behind the decided one for the
/// execution to have been carried on to.
const ROWS: &[Row] = &[
    Row {
        case: "the first of two gates, the second at the member's default window",
        gates: &[("First", 1), ("Second", 60)],
        standing: 1,
    },
    Row {
        case: "the middle of three gates, behind an approved one, carried on to the low bound \
               of the window's range",
        gates: &[("Approved", 60), ("Decided", 1), ("Trailing", 1)],
        standing: 2,
    },
    Row {
        case: "the first of three gates, carried on to a day-long window with a step behind it",
        gates: &[("First", 1), ("Second", 1_440), ("Third", 60)],
        standing: 1,
    },
];

/// How many events of `kind` the execution's timeline carries.
async fn count_of_event(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    kind: &str,
) -> usize {
    event_types(emulator, case, plan_arn, execution_id)
        .await
        .iter()
        .filter(|event| *event == kind)
        .count()
}

/// Approve the gate the execution is standing on, whichever position of `gates` that is.
async fn approve_the_standing_gate(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    name: &str,
) {
    poll_until_state(
        emulator,
        case,
        plan_arn,
        execution_id,
        &["pendingManualApproval"],
    )
    .await;
    let (status, body) = decide(emulator, plan_arn, execution_id, name, "approve").await;
    assert_eq!(
        status, 200,
        "case {case:?}: approving {name} expected 200, got {status} with {body}"
    );
}

/// Drive a fresh plan whose `activate` workflow runs `gates` to the instant the execution
/// stands on the gate at `standing`, every gate in front of it having been decided and the
/// workflow carried on from them, and answer the plan ARN and the execution id.
async fn carried_past_the_decided_gate(
    emulator: &Emulator,
    case: &str,
    plan_name: &str,
    gates: &[(&str, u32)],
    standing: usize,
) -> (String, String) {
    let steps = gates
        .iter()
        .map(|(name, minutes)| approval_step_with_window(name, *minutes))
        .collect();
    let plan_arn = plan_with_steps(emulator, case, plan_name, steps).await;
    let execution_id = start_execution(emulator, case, &plan_arn, TARGET_REGION).await;

    for (name, _) in &gates[..standing] {
        approve_the_standing_gate(emulator, case, &plan_arn, &execution_id, name).await;
    }
    poll_until_state(
        emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    (plan_arn, execution_id)
}

/// A skip aimed at a step the execution was already carried past is the modelled state
/// refusal, and it leaves the step the execution really stands on — its status, its window
/// and the decision it waits for — exactly where it was.
#[tokio::test]
async fn skipping_a_step_the_execution_was_carried_past_is_refused_and_changes_nothing() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) = carried_past_the_decided_gate(
            &emulator,
            case,
            &format!("carried-{index}"),
            row.gates,
            row.standing,
        )
        .await;
        let before = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            step_statuses(&before),
            row.carried_past_statuses(),
            "case {case:?}: expected the execution carried on to the gate behind the decided one, \
             got {}",
            before["stepStates"]
        );

        let (status, body) = update_step(
            &emulator,
            &plan_arn,
            &execution_id,
            row.carried_past_name(),
            "skip",
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: skipping the carried-past {} expected 400, got {status} with {body}",
            row.carried_past_name()
        );
        assert_eq!(
            error_code(&body),
            "IllegalStateException",
            "case {case:?}: skipping the carried-past {} expected IllegalStateException, got \
             {body}",
            row.carried_past_name()
        );
        assert_eq!(
            error_message(&body),
            format!(
                "The step {} of execution {execution_id} is completed and can no longer be \
                 skipped",
                row.carried_past_name()
            ),
            "case {case:?}: expected the refusal to report the carried-past outcome, got {body}"
        );

        // Nothing moved, and nothing contradicts itself: the execution is still standing on
        // the gate it was standing on, which is still waiting for a decision.
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                after["executionState"].clone(),
                json!(step_statuses(&after))
            ),
            (
                before["executionState"].clone(),
                json!(step_statuses(&before))
            ),
            "case {case:?}: the refused skip changed the execution: expected {} with {}, got {} \
             with {}",
            before["executionState"],
            before["stepStates"],
            after["executionState"],
            after["stepStates"]
        );

        // The window the standing gate was given is still the deadline the clock holds: run
        // the clock well past the span a skip would have left it and the gate is still
        // waiting, with nothing on the timeline claiming otherwise.
        emulator.settle_ahead(PROBE);
        let later = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                later["executionState"].clone(),
                json!(step_statuses(&later))
            ),
            (
                json!("pendingManualApproval"),
                json!(row.carried_past_statuses())
            ),
            "case {case:?}: expected the standing gate's window intact, got {} with {}",
            later["executionState"],
            later["stepStates"]
        );
        let skipped = count_of_event(&emulator, case, &plan_arn, &execution_id, "stepSkipped").await;
        assert_eq!(
            skipped, 0,
            "case {case:?}: the refused skip recorded nothing, so no stepSkipped event, got \
             {skipped}"
        );

        // And the decision the execution was waiting for is still there to make.
        let standing_name = row.gates[row.standing].0;
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            standing_name,
            "approve",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving the standing {standing_name} expected 200, got {status} \
             with {body}"
        );
        let decided = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            step_statuses(&decided)
                .get(row.standing)
                .map(String::as_str),
            Some("completed"),
            "case {case:?}: expected the approved gate completed, got {}",
            decided["stepStates"]
        );
    }
}

/// One arrangement in which the name the skip carries stands for several positions, one of
/// them a gate the execution has been carried past: `(step name, timeoutMinutes)` gates, the
/// repeated name, and the position the execution stands on.
struct Repeated {
    case: &'static str,
    gates: &'static [(&'static str, u32)],
    repeated: &'static str,
    standing: usize,
}

/// The arrangements in which the OTHER occurrence of the name is the step the execution
/// stands on: adjacent to the one it was carried past, and with a differently named step
/// behind it.
const STANDING_NAMESAKES: &[Repeated] = &[
    Repeated {
        case: "two namesakes, the second the gate the workflow carried the execution on to",
        gates: &[("Gate", 1), ("Gate", 60)],
        repeated: "Gate",
        standing: 1,
    },
    Repeated {
        case: "two namesakes at a day-long window with a differently named step behind them",
        gates: &[("Gate", 1), ("Gate", 1_440), ("Tail", 60)],
        repeated: "Gate",
        standing: 1,
    },
];

/// The arrangements in which the other occurrence is a step the clock has NOT reached, the
/// execution standing on a differently named gate between them.
const UNREACHED_NAMESAKES: &[Repeated] = &[
    Repeated {
        case: "a namesake the clock has not reached, behind the gate the execution stands on",
        gates: &[("Gate", 1), ("Other", 60), ("Gate", 60)],
        repeated: "Gate",
        standing: 1,
    },
    Repeated {
        case: "a namesake two steps behind the gate the execution stands on, at a day-long window",
        gates: &[("Gate", 1), ("Other", 1), ("Mid", 60), ("Gate", 1_440)],
        repeated: "Gate",
        standing: 1,
    },
];

/// Drive the arrangement `row` describes to the instant the execution stands on the gate at
/// `row.standing`, having been carried past the namesake in front of it.
async fn carried_past_a_namesake(
    emulator: &Emulator,
    row: &Repeated,
    plan_name: &str,
) -> (String, String) {
    let case = row.case;
    let (plan_arn, execution_id) = carried_past_the_decided_gate(
        emulator,
        case,
        plan_name,
        row.gates,
        row.standing,
    )
    .await;
    let carried = get_execution(emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        step_statuses(&carried)
            .iter()
            .position(|status| status == "pendingApproval"),
        Some(row.standing),
        "case {case:?}: expected the execution standing on the gate at {}, got {}",
        row.standing,
        carried["stepStates"]
    );
    (plan_arn, execution_id)
}

/// A skip that names a repeated step is about the occurrence the execution is STANDING on,
/// not the namesake it was carried past: that one keeps the outcome it reached.
#[tokio::test]
async fn a_skip_by_a_repeated_name_is_about_the_occurrence_the_execution_stands_on() {
    for (index, row) in STANDING_NAMESAKES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            carried_past_a_namesake(&emulator, row, &format!("namesake-{index}")).await;

        let (status, body) =
            update_step(&emulator, &plan_arn, &execution_id, row.repeated, "skip").await;
        assert_eq!(
            status, 200,
            "case {case:?}: skipping the standing {} expected 200, got {status} with {body}",
            row.repeated
        );

        let behind = row.gates.len() - row.standing - 1;
        let carried_on = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            if behind == 0 {
                &["completedWithExceptions", "completed", "failed"]
            } else {
                &["pendingManualApproval", "completedWithExceptions", "failed"]
            },
        )
        .await;
        let statuses = step_statuses(&carried_on);
        assert_eq!(
            statuses.get(row.standing).map(String::as_str),
            Some("skipped"),
            "case {case:?}: expected the standing occurrence at {} skipped, got {statuses:?}",
            row.standing
        );
        assert_eq!(
            statuses.get(row.standing - 1).map(String::as_str),
            Some("completed"),
            "case {case:?}: expected the carried-past occurrence at {} to keep its outcome, got \
             {statuses:?}",
            row.standing - 1
        );
    }
}

/// A skip that names a repeated step whose only other occurrence is one the clock has NOT
/// reached is the wait-for-the-step refusal: the occurrence the execution was carried past is
/// behind it, so the call is about the one in front of it, which there is nothing to take out
/// of the way yet.
#[tokio::test]
async fn a_skip_by_a_name_whose_other_occurrence_is_unreached_is_the_wait_refusal() {
    for (index, row) in UNREACHED_NAMESAKES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            carried_past_a_namesake(&emulator, row, &format!("unreached-{index}")).await;
        let before = get_execution(&emulator, case, &plan_arn, &execution_id).await;

        let (status, body) =
            update_step(&emulator, &plan_arn, &execution_id, row.repeated, "skip").await;
        assert_eq!(
            status, 400,
            "case {case:?}: skipping the unreached {} expected 400, got {status} with {body}",
            row.repeated
        );
        assert_eq!(
            error_message(&body),
            "Wait for the step to start before skipping",
            "case {case:?}: expected the wait-for-the-step refusal, got {body}"
        );

        // The refusal moved nothing, and the gate the execution stands on keeps its window:
        // the clock run well past the span a skip would have left it finds it still waiting.
        emulator.settle_ahead(PROBE);
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                after["executionState"].clone(),
                json!(step_statuses(&after))
            ),
            (
                before["executionState"].clone(),
                json!(step_statuses(&before))
            ),
            "case {case:?}: the refused skip changed the execution: expected {} with {}, got {} \
             with {}",
            before["executionState"],
            before["stepStates"],
            after["executionState"],
            after["stepStates"]
        );
        let standing_name = row.gates[row.standing].0;
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            standing_name,
            "approve",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving the standing {standing_name} expected 200, got {status} \
             with {body}"
        );
    }
}
