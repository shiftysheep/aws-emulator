// SPDX-License-Identifier: CC0-1.0

//! How `UpdatePlanExecutionStep` classifies a `skip` aimed at a step the execution has not
//! reached.
//!
//! THE RULE UNDER TEST: a `skip` naming a step whose status is still `notStarted` is
//! refused as a REQUEST-level refusal — HTTP 400 under the error code
//! `ValidationException`, the code this service answers a request its validation will not
//! act on with, carrying the service's fixed sentence — because the caller asked
//! for an action that is not valid for the step it named, not for one the addressed
//! resource's lifecycle has moved past. Where the execution stands (running on an earlier
//! gate, paused by a failed step, paused by the operator), how many steps sit behind the
//! one named and which of them is named change neither the code nor the sentence, the
//! message interpolates nothing, and the refusal leaves the execution exactly as it found
//! it. The refusals that ARE lifecycle refusals — a step that has already ended, an
//! execution that has ended — keep the service's own modelled `IllegalStateException`;
//! `step_update_state_refusals` is their table, and the last test here pins the two
//! classifications apart on one execution.
//!
//! The rows differ along what the rule generalises over: the execution state the refusal is
//! made from, how many gates the workflow runs, which not-started step the request names
//! and the window each gate configures.
//!
//! Every call is driven through the same `MultiServiceRouter::dispatch` the router serves
//! on a socket, so what this suite observes is what an SDK observes: `awsJson1_0`,
//! `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step_with_window, decide, error_code, error_message, get_execution,
    paused_on_an_undecided_gate, plan_with_steps, poll_until_state, start_execution, step_statuses,
    update_step, Emulator,
};

/// The Region an `activate` execution of the plans here targets, beside the one their plan
/// is created in.
const TARGET_REGION: &str = "us-west-2";

/// What a request refused as invalid for the step it names is called on the wire — the code
/// this service answers a request its validation will not act on with. This operation's own
/// model declares no shape for an invalid argument.
const VALIDATION_REFUSAL: &str = "ValidationException";

/// What a request the addressed resource's lifecycle has moved past is called on the wire —
/// the shape THIS service models for that, which the not-started refusal is not.
const STATE_REFUSAL: &str = "IllegalStateException";

/// The sentence the refusal carries: fixed text, interpolating neither the step the caller
/// named nor the execution or plan it belongs to.
const STEP_NOT_STARTED_REFUSAL: &str = "Wait for the step to start before skipping";

/// Where the execution stands when the refused `skip` reaches it.
#[derive(Clone, Copy, Debug)]
enum Standing {
    /// Running normally, waiting for a decision on its first gate.
    Running,
    /// Paused because its first gate's approval window closed with nobody deciding it.
    PausedByFailedStep,
    /// Held by an operator's `pause` on the gate it was waiting on.
    PausedByOperator,
}

/// One row of the table: the gates the workflow runs with the window each configures, where
/// the execution stands, and which positions in that list the clock has not reached there.
struct Row {
    case: &'static str,
    /// `(step name, timeoutMinutes)`, from `ExecutionApprovalConfiguration$timeoutMinutes`
    /// (`@range(min: 1)`, `@default: 60`).
    gates: &'static [(&'static str, u32)],
    standing: Standing,
    /// The positions of the steps that read `notStarted` where the execution stands.
    unreached: &'static [usize],
}

/// The rows the rule is asserted on: each execution state a still-open execution can be
/// refused from, with one and with two unreached steps behind the one it stands on, and
/// windows across `timeoutMinutes`' published range.
const ROWS: &[Row] = &[
    Row {
        case: "running on the first of two gates",
        gates: &[("FirstGate", 60), ("SecondGate", 60)],
        standing: Standing::Running,
        unreached: &[1],
    },
    Row {
        case: "running on the first of three gates",
        gates: &[("First", 1), ("Second", 60), ("Third", 1_440)],
        standing: Standing::Running,
        unreached: &[1, 2],
    },
    Row {
        case: "paused by the failed first of two gates",
        gates: &[("FirstGate", 1), ("SecondGate", 60)],
        standing: Standing::PausedByFailedStep,
        unreached: &[1],
    },
    Row {
        case: "paused by the failed first of three gates",
        gates: &[("First", 1), ("Second", 1_440), ("Third", 60)],
        standing: Standing::PausedByFailedStep,
        unreached: &[1, 2],
    },
    Row {
        case: "held by an operator's pause on the first of two gates",
        gates: &[("FirstGate", 1_440), ("SecondGate", 1)],
        standing: Standing::PausedByOperator,
        unreached: &[1],
    },
];

/// Drive a fresh plan whose `activate` workflow runs `row.gates` to where `row.standing`
/// says the refusal is made from, and answer the plan ARN and the execution id.
async fn standing_execution(emulator: &Emulator, row: &Row, plan_name: &str) -> (String, String) {
    let case = row.case;
    let (plan_arn, execution_id) = match row.standing {
        Standing::PausedByFailedStep => {
            let (plan_arn, execution_id, _) =
                paused_on_an_undecided_gate(emulator, case, plan_name, row.gates, 0, TARGET_REGION)
                    .await;
            (plan_arn, execution_id)
        }
        Standing::Running | Standing::PausedByOperator => {
            let steps = row
                .gates
                .iter()
                .map(|(name, minutes)| approval_step_with_window(name, *minutes))
                .collect();
            let plan_arn = plan_with_steps(emulator, case, plan_name, steps).await;
            let execution_id = start_execution(emulator, case, &plan_arn, TARGET_REGION).await;
            poll_until_state(
                emulator,
                case,
                &plan_arn,
                &execution_id,
                &["pendingManualApproval"],
            )
            .await;
            if matches!(row.standing, Standing::PausedByOperator) {
                let (status, body) = emulator
                    .call(
                        "UpdatePlanExecution",
                        &json!({
                            "planArn": plan_arn,
                            "executionId": execution_id,
                            "action": "pause",
                        }),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: pausing the execution expected 200, got {status} with {body}"
                );
                poll_until_state(
                    emulator,
                    case,
                    &plan_arn,
                    &execution_id,
                    &["pausedByOperator"],
                )
                .await;
            }
            (plan_arn, execution_id)
        }
    };

    // The premise of every row: the steps it names really are ones the clock has not
    // reached, so the refusal under test is about an unreached step and nothing else.
    let standing = get_execution(emulator, case, &plan_arn, &execution_id).await;
    let statuses = step_statuses(&standing);
    for &position in row.unreached {
        assert_eq!(
            statuses.get(position).map(String::as_str),
            Some("notStarted"),
            "case {case:?}: expected the step at {position} unreached, got {statuses:?}"
        );
    }
    (plan_arn, execution_id)
}

/// RULE: a `skip` of a step the execution has not reached is refused as invalid for the
/// step it names — `ValidationException`, HTTP 400, the service's fixed sentence — and
/// changes nothing, wherever the execution stands and whichever unreached step is named.
#[tokio::test]
async fn a_skip_of_an_unreached_step_is_refused_as_invalid_for_that_step() {
    for (index, row) in ROWS.iter().enumerate() {
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            standing_execution(&emulator, row, &format!("unreached-{index}")).await;
        let before = get_execution(&emulator, row.case, &plan_arn, &execution_id).await;

        for &position in row.unreached {
            let step_name = row.gates[position].0;
            let case = format!("{}, skipping the not-started {step_name}", row.case);
            let (status, body) =
                update_step(&emulator, &plan_arn, &execution_id, step_name, "skip").await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, VALIDATION_REFUSAL),
                "case {case:?}: expected 400 {VALIDATION_REFUSAL}, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                STEP_NOT_STARTED_REFUSAL,
                "case {case:?}: expected the service's fixed sentence, got {body}"
            );

            let after = get_execution(&emulator, &case, &plan_arn, &execution_id).await;
            assert_eq!(
                (
                    after["executionState"].clone(),
                    json!(step_statuses(&after))
                ),
                (
                    before["executionState"].clone(),
                    json!(step_statuses(&before))
                ),
                "case {case:?}: the refused skip changed the execution: expected {} with {}, got \
                 {} with {}",
                before["executionState"],
                before["stepStates"],
                after["executionState"],
                after["stepStates"]
            );
        }
    }
}

/// The contrast that pins the refusal to the ACTION asked of an unreached step: the same
/// step admits `switchToUngraceful`, which only re-points it, so 400 is not this
/// operation's answer to every call about a step the clock has not reached.
#[tokio::test]
async fn an_unreached_step_still_admits_the_action_that_only_re_points_it() {
    for (index, row) in ROWS.iter().enumerate() {
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            standing_execution(&emulator, row, &format!("re-pointed-{index}")).await;

        for &position in row.unreached {
            let step_name = row.gates[position].0;
            let case = format!("{}, re-pointing the not-started {step_name}", row.case);
            let (status, body) = update_step(
                &emulator,
                &plan_arn,
                &execution_id,
                step_name,
                "switchToUngraceful",
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body}"
            );
        }
    }
}

/// RULE, from the other side: the two refusals this operation makes are classified
/// differently on ONE execution — the step the clock has not reached is invalid for the
/// request, while the step whose lifecycle has ended answers the modelled state shape.
#[tokio::test]
async fn the_unreached_and_the_ended_step_carry_different_classifications() {
    let case = "one execution holding an ended step and an unreached one";
    let emulator = Emulator::new();
    let gates = [("First", 60), ("Second", 60), ("Third", 60)];
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "both-buckets",
        gates
            .iter()
            .map(|(name, minutes)| approval_step_with_window(name, *minutes))
            .collect(),
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;

    // The first gate is decided, so it ends as `completed` and the clock reaches the
    // second — leaving the third one it has not reached.
    let (status, body) = decide(&emulator, &plan_arn, &execution_id, "First", "approve").await;
    assert_eq!(
        status, 200,
        "case {case:?}: approving First expected 200, got {status} with {body}"
    );
    let reached = poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    assert_eq!(
        step_statuses(&reached),
        ["completed", "pendingApproval", "notStarted"],
        "case {case:?}: expected the second gate reached and the third not, got {}",
        reached["stepStates"]
    );

    // One row per bucket: the step the request is not valid for, and the step the
    // lifecycle has moved past.
    for (step_name, expected) in [("Third", VALIDATION_REFUSAL), ("First", STATE_REFUSAL)] {
        let (status, body) =
            update_step(&emulator, &plan_arn, &execution_id, step_name, "skip").await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, expected),
            "case {case:?}: skipping {step_name} expected 400 {expected}, got {status} with {body}"
        );
    }

    let after: Value = get_execution(&emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        step_statuses(&after),
        step_statuses(&reached),
        "case {case:?}: the refused skips changed the steps: expected {}, got {}",
        reached["stepStates"],
        after["stepStates"]
    );
}
