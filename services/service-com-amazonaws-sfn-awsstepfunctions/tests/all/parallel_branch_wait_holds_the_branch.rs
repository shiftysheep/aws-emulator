// SPDX-License-Identifier: CC0-1.0

//! What a `Wait` state inside a `Parallel` BRANCH does to the execution around it.
//!
//! RULE: "a `Wait` state delays the state machine from continuing for a specified time",
//! and a branch of a `Parallel` is a walk of that same state machine — so a `Wait` inside
//! one HOLDS the execution at that branch: the states after it are run when the span has
//! run out and not before, while the branches beside it run as they always did. The
//! execution is therefore `RUNNING` with its other branches already done and the waiting
//! branch still at its wait, and the states after the wait reach the history later, with
//! the ids and the timestamps that says.
//!
//! The rows span what the rule generalises over: WHERE the wait sits in the branch (first,
//! or after a state of its own) and how many branches run beside it (one, two), which is
//! what tells "the branch is held" from "the state is held".
//!
//! The spans are measured by POLLING for the condition each assertion is about — the
//! execution leaving `RUNNING`, the history holding an event — so nothing here is a
//! reading of how fast the host runs. The one span the rule itself is about is written
//! generously ([`HELD_SECONDS`]) for the same reason.
//!
//! Driven end to end over this service's own wire protocol through the production router,
//! so what is asserted is what a signed SDK request observes.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`) is
//! the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, settled_execution, start_execution, Emulator,
};

/// How long the held branch waits.
///
/// Generous on purpose: the one reading taken while the execution is still held happens in
/// the very next in-process call after the start, so a span of this length leaves a loaded
/// host room to take it and the test still asserts the CONDITION (the branch is at its
/// wait) rather than how fast the host ran. It is also short enough that the whole suite
/// settles well inside the time a test may take.
const HELD_SECONDS: u64 = 10;

/// The branch that WAITS: `Hold` for [`HELD_SECONDS`], then one `Pass` state after it.
///
/// `leading` puts a `Pass` state BEFORE the wait, so the rule is asserted both for a branch
/// whose first state is the wait and for one that has already done something when it
/// reaches it.
fn held_branch(leading: bool) -> Value {
    let mut states = serde_json::Map::new();
    let start = match leading {
        true => {
            states.insert(
                "held-before".to_string(),
                json!({ "Type": "Pass", "Next": "Hold" }),
            );
            "held-before"
        }
        false => "Hold",
    };
    states.insert(
        "Hold".to_string(),
        json!({ "Type": "Wait", "Seconds": HELD_SECONDS, "Next": "held-after" }),
    );
    states.insert(
        "held-after".to_string(),
        json!({ "Type": "Pass", "End": true }),
    );
    json!({ "StartAt": start, "States": Value::Object(states) })
}

/// A branch of one `Pass` state named `<prefix>-done`, which finishes at once.
fn prompt_branch(prefix: &str) -> Value {
    json!({
        "StartAt": format!("{prefix}-done"),
        "States": { format!("{prefix}-done"): { "Type": "Pass", "End": true } },
    })
}

/// A definition whose one `Parallel` state runs the held branch beside `prompt` others.
fn fanning(leading: bool, prompt: usize) -> String {
    let mut branches = vec![held_branch(leading)];
    for index in 0..prompt {
        branches.push(prompt_branch(&format!("prompt-{index}")));
    }
    json!({
        "StartAt": "Fan",
        "States": { "Fan": { "Type": "Parallel", "Branches": branches, "End": true } },
    })
    .to_string()
}

/// Whether `events` holds an event of `event_type` naming the state `state_name`.
fn holds(events: &[Value], event_type: &str, state_name: &str) -> bool {
    events.iter().any(|event| {
        event.get("type").and_then(Value::as_str) == Some(event_type)
            && event
                .as_object()
                .into_iter()
                .flat_map(|members| members.values())
                .filter_map(|detail| detail.get("name"))
                .any(|named| named.as_str() == Some(state_name))
    })
}

/// The id of the event of `event_type` naming `state_name`, which the history must hold
/// exactly once.
fn id_of(events: &[Value], case: &str, event_type: &str, state_name: &str) -> i64 {
    let matching: Vec<i64> = events
        .iter()
        .filter(|event| {
            event.get("type").and_then(Value::as_str) == Some(event_type)
                && event
                    .as_object()
                    .into_iter()
                    .flat_map(|members| members.values())
                    .filter_map(|detail| detail.get("name"))
                    .any(|named| named.as_str() == Some(state_name))
        })
        .filter_map(|event| event.get("id").and_then(Value::as_i64))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: expected exactly one {event_type} for {state_name}, got {events:?}"
    );
    matching[0]
}

/// RULE, one row per shape of the state.
#[tokio::test]
async fn a_wait_inside_a_parallel_branch_holds_that_branch() {
    // (case, whether the held branch does something before its wait, how many branches
    // finish at once beside it)
    let rows: &[(&str, bool, usize)] = &[
        ("the wait is the branch's own first state", false, 1),
        ("a state of the branch runs before its wait", true, 1),
        ("two branches finish while the third waits", false, 2),
    ];

    let emulator = Emulator::new();
    for (index, (case, leading, prompt)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("held-branch-{index}"),
            &fanning(*leading, *prompt),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        // The execution is RUNNING with the branch still AT its wait: the states after the
        // wait have not run, so the history holds the wait's entry and not its exit — while
        // the branches beside it have already finished.
        let described = describe_execution(&emulator, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the wait to hold the execution, got {described:?}"
        );
        let held = history(&emulator, &execution, json!({ "maxResults": 1000 })).await;
        assert!(
            holds(&held, "WaitStateEntered", "Hold"),
            "case {case:?}: expected the held branch to have entered its wait, got {held:?}"
        );
        assert!(
            !holds(&held, "WaitStateExited", "Hold"),
            "case {case:?}: the states after the wait must not have run yet, got {held:?}"
        );
        assert!(
            !holds(&held, "PassStateEntered", "held-after"),
            "case {case:?}: the state after the wait must not have been entered yet, got \
             {held:?}"
        );
        for prompt in 0..*prompt {
            let named = format!("prompt-{prompt}-done");
            assert!(
                holds(&held, "PassStateExited", &named),
                "case {case:?}: the branches beside the held one run as ever, so {named} must \
                 have finished, got {held:?}"
            );
        }

        // And the states after the wait run when the span has run out: the execution
        // reaches its own outcome, and the history reports them after every sibling's.
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the held branch to carry the execution on, got {settled:?}"
        );
        let events = history(&emulator, &execution, json!({ "maxResults": 1000 })).await;
        let after = id_of(&events, case, "PassStateEntered", "held-after");
        for prompt in 0..*prompt {
            let named = format!("prompt-{prompt}-done");
            let sibling = id_of(&events, case, "PassStateExited", &named);
            assert!(
                sibling < after,
                "case {case:?}: the state after the wait (id {after}) must follow {named}'s own \
                 (id {sibling})"
            );
        }
        // "The branches run concurrently": the `Parallel` puts out one result per branch,
        // in branch order, and the held branch's own result is among them.
        let output: Value = serde_json::from_str(
            settled
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected an output in {settled:?}")),
        )
        .unwrap_or_else(|why| panic!("case {case:?}: expected a JSON output, got {why}"));
        assert_eq!(
            output.as_array().map(Vec::len),
            Some(prompt + 1),
            "case {case:?}: expected one result per branch, got {output}"
        );
    }
}
