// SPDX-License-Identifier: CC0-1.0

//! What a `CancelSteps` request answers when it names ONE step id more than once, and what a
//! second identical request answers.
//!
//! THE RULE: every `CancelStepsInfo` entry is decided from the state the step its id names is in
//! NOW — "a list of CancelStepsInfo, which shows the status of specified cancel requests for each
//! StepID specified" (`CancelStepsOutput$CancelStepsInfoList` doc) — so an entry depends on
//! nothing but that step: not on the other ids the request names, not on where the id sits in the
//! request, and not on how often it appears. "CancelSteps is idempotent but asynchronous"
//! (`CancelSteps` doc), so a step the cancel may act on — "you can cancel steps that are in a
//! `PENDING` or `RUNNING` state" (`CancelSteps` doc) — answers the same `SUBMITTED` for every
//! occurrence of its id, and a step that has reached a state it never leaves answers the same
//! `FAILED` with the service's own refusal sentence for every occurrence, whose single variable
//! part is that state. A refusal is not a move: asking again answers exactly the same thing.
//!
//! The rows span what the rule generalises over: how often one id appears in a request (once,
//! twice, three times), where its occurrences sit relative to the other ids (first, interleaved,
//! last), the state the named step is in (one the cancel may still act on, the two terminal states
//! this service's step lifecycle reaches on its own, and an id the cluster carries no step for),
//! and how often the whole request is made (twice).
//!
//! Every case drives the real HTTP path through the `Emr` harness `tests/all/job_flow_lifecycle.rs`
//! owns; the fixture helpers come from `tests/all/step_state_change_reason.rs`, and
//! `tests/all/cancel_steps_per_step_outcomes.rs` owns the complementary one-entry-per-state rows.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr};
use crate::step_state_change_reason::{
    await_step_state, launch_request, step, submitted_step_ids, SETTLED_STATES,
};

/// A well-shaped step id the service has minted for no step: the `s-` prefix and the body width
/// every minted id carries, with a body past any sequence this fixture reaches.
const UNMINTED_STEP_ID: &str = "s-YYYYYYYYYYYYY";

/// The refusal sentence a per-step `FAILED` entry carries for a step that is past cancelling.
///
/// Spelled out here rather than imported from the crate, so the case asserts the wording a client
/// reads rather than agreeing with whatever the service happens to hold.
fn past_cancelling(state: &str) -> String {
    format!("Cannot cancel the step. It is already {state}.")
}

/// The `CancelStepsInfoList` of one `CancelSteps` call over `step_ids`, in request order.
async fn cancel_steps(emr: &Emr, cluster_id: &str, step_ids: &[String]) -> Vec<Value> {
    let answered = emr
        .ok(
            "CancelSteps",
            json!({ "ClusterId": cluster_id, "StepIds": step_ids }),
        )
        .await;
    at(&answered, &["CancelStepsInfoList"])
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("CancelSteps answers a CancelStepsInfoList, got {answered}"))
}

/// THE RULE for a request that names one id repeatedly: every occurrence of an id the cancel may
/// still act on is accepted, and repeating the id does not turn a later occurrence into a refusal.
#[tokio::test]
async fn every_occurrence_of_a_cancellable_step_id_is_accepted() {
    let case = "one cancellable id named three times";
    let emr = Emr::new();
    // The sleeping step is LAST in the queue, so the cluster's one concurrency slot reaches it
    // only after the two before it, and it is still waiting its turn when the cancel below
    // arrives — and if a slow host did let it start, `sleep` holds it RUNNING, which the cancel
    // may act on just the same.
    let cluster_id = emr
        .run_job_flow(launch_request(
            case,
            vec![
                step("completes", "true"),
                step("fails", "false"),
                step("is cancelled before its turn", "sleep 30; true"),
            ],
        ))
        .await;
    let ids = submitted_step_ids(&emr, &cluster_id, 3).await;

    let before = emr
        .ok(
            "DescribeStep",
            json!({ "ClusterId": &cluster_id, "StepId": &ids[2] }),
        )
        .await;
    let state = at(&before, &["Step", "Status", "State"])
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        ["PENDING", "RUNNING"].contains(&state.as_str()),
        "case {case:?}: the fixture's last step must still be one a cancel may act on, got \
         {state:?} in {before}"
    );

    // The repeated id sits first, in the middle and last, so an entry copied from its neighbour
    // cannot pass for one decided on its own.
    let requested = vec![
        ids[2].clone(),
        UNMINTED_STEP_ID.to_string(),
        ids[2].clone(),
        ids[0].clone(),
        ids[2].clone(),
    ];
    let entries = cancel_steps(&emr, &cluster_id, &requested).await;
    assert_eq!(
        entries.len(),
        requested.len(),
        "case {case:?}: one entry per requested id however often an id repeats, got {entries:?}"
    );
    for (position, entry) in entries.iter().enumerate() {
        assert_eq!(
            entry["StepId"].as_str(),
            Some(requested[position].as_str()),
            "case {case:?}: entry {position} answers for the id at that position, got {entry}"
        );
    }
    for position in [0usize, 2, 4] {
        let entry = &entries[position];
        assert_eq!(
            entry["Status"].as_str(),
            Some("SUBMITTED"),
            "case {case:?}: occurrence {position} of a cancellable id is accepted, got {entry}"
        );
        assert!(
            entry["Reason"].is_null(),
            "case {case:?}: an accepted cancel explains nothing, got {entry}"
        );
    }

    // The step the request accepted a cancel for is MOVED by it, once, and lands cancelled.
    let reached = await_step_state(case, &emr, &cluster_id, &ids[2], &["CANCELLED"]).await;
    assert_eq!(
        reached, "CANCELLED",
        "case {case:?}: an accepted cancel settles its step CANCELLED"
    );
}

/// THE SAME RULE for ids the cancel is PAST: every occurrence of one carries the same refusal
/// naming that step's own state, and the whole request — every entry of which failed — still
/// succeeds and leaves every step where it was, so an identical second request answers
/// identically.
#[tokio::test]
async fn a_refused_cancel_answers_the_same_for_every_occurrence_and_every_repeat() {
    let case = "a request of nothing but refusals";
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request(
            case,
            vec![step("completes", "true"), step("fails", "false")],
        ))
        .await;
    let ids = submitted_step_ids(&emr, &cluster_id, 2).await;

    // One row per terminal state this service's own step lifecycle reaches without a cancel.
    let settled = [
        ("already completed", ids[0].clone(), "COMPLETED"),
        ("already failed", ids[1].clone(), "FAILED"),
    ];
    for (row, step_id, expected) in &settled {
        let reached = await_step_state(row, &emr, &cluster_id, step_id, SETTLED_STATES).await;
        assert_eq!(
            reached, *expected,
            "case {row:?}: the fixture's step must settle {expected}"
        );
    }

    // Each terminal id twice and the unminted one twice, interleaved so no occurrence neighbours
    // its twin.
    let requested = vec![
        ids[0].clone(),
        ids[1].clone(),
        UNMINTED_STEP_ID.to_string(),
        ids[0].clone(),
        ids[1].clone(),
        UNMINTED_STEP_ID.to_string(),
    ];
    let entries = cancel_steps(&emr, &cluster_id, &requested).await;
    assert_eq!(
        entries.len(),
        requested.len(),
        "case {case:?}: one entry per requested id however often an id repeats, got {entries:?}"
    );
    for (position, entry) in entries.iter().enumerate() {
        let step_id = &requested[position];
        assert_eq!(
            entry["StepId"].as_str(),
            Some(step_id.as_str()),
            "case {case:?}: entry {position} answers for the id at that position, got {entry}"
        );
        assert_eq!(
            entry["Status"].as_str(),
            Some("FAILED"),
            "case {case:?}: entry {position} refuses a cancel it is past, got {entry}"
        );
        let reason = entry["Reason"].as_str().unwrap_or_default();
        match settled.iter().find(|(_, id, _)| id == step_id) {
            Some((row, _, state)) => assert_eq!(
                reason,
                past_cancelling(state),
                "case {row:?}: entry {position} carries the refusal sentence for its own state, \
                 got {entry}"
            ),
            None => assert!(
                !reason.is_empty() && !reason.starts_with("Cannot cancel the step."),
                "case {case:?}: entry {position} must explain that no such step exists, got \
                 {entry}"
            ),
        }
    }

    // A refusal moves nothing, so the very same request answers the very same list, and every
    // step is still in the state it was read in.
    let repeated = cancel_steps(&emr, &cluster_id, &requested).await;
    assert_eq!(
        repeated, entries,
        "case {case:?}: a repeated request of refusals answers identically, got {repeated:?}"
    );
    for (row, step_id, expected) in &settled {
        let read_back = emr
            .ok(
                "DescribeStep",
                json!({ "ClusterId": &cluster_id, "StepId": step_id }),
            )
            .await;
        assert_eq!(
            at(&read_back, &["Step", "Status", "State"]).as_str(),
            Some(*expected),
            "case {row:?}: a refused cancel changes nothing about the step, got {read_back}"
        );
    }
}
