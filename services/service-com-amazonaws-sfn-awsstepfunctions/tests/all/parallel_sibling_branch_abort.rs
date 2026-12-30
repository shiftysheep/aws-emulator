// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `Parallel` state records about the work a BRANCH FAILURE
//! caught in flight, driven over this service's own wire protocol (`awsJson1_0`, `POST /`
//! with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **the branches of one `Parallel` state share one
//! clock, so the state is never held at a `Wait` in one branch at an instant a sibling's
//! own work has already run past — and when a branch FAILS, every state and every `Map`
//! iteration of its siblings that was still running at that instant is cancelled and
//! records the aborted event the service models for it, rather than being reported as
//! having finished.** `HistoryEventType` models `WaitStateAborted`, `MapIterationAborted`,
//! `MapStateAborted`, `TaskStateAborted` and `ParallelStateAborted`
//! (`smithy_query(query="shape",shape="HistoryEventType")`), and they are what tells the
//! unit that failed from the work its failure stopped: a consumer of
//! `GetExecutionHistory` must not read a `Map` as SUCCEEDED inside a `Parallel` the
//! service reports as FAILED.
//!
//! The rows differ along what the rule generalises over: WHAT the sibling branch had in
//! flight (an inline `Map` whose iterations are each held at a `Wait`, the same with the
//! span read through a reference path rather than stated, and a single `Wait` state of its
//! own), and — as the control — the same definition whose branch does NOT fail, where
//! nothing is cancelled and the sibling runs to its own end.
//!
//! Nothing here asserts on how fast the host runs: each row waits for the CONDITION (the
//! execution leaving `RUNNING`) under a generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`) is
//! the one `state_machine_lifecycle` builds and the history reader is `execution_history`'s;
//! `tests/all/main.rs` picks this file up, so each is reached through `crate::<suite>`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, Emulator,
};

/// How long a row waits for an execution to leave `RUNNING`, and how long it pauses
/// between two looks. Generous: what it waits for is the span the failing branch's own
/// `Wait` declares and this emulator's settle delay.
const DEADLINE: Duration = Duration::from_secs(120);
/// See [`DEADLINE`].
const POLL: Duration = Duration::from_millis(25);

/// The span the failing branch settles for before it fails, which is the instant the
/// sibling's work is cut short at.
const SETTLE_SECONDS: u64 = 3;

/// The span each held state of the SIBLING branch asks for: far beyond the whole run, so
/// every one of them is still waiting when the failure reaches it.
const HELD_SECONDS: u64 = 300;

/// The error the failing branch's `Fail` state names.
const BRANCH_ERROR: &str = "Branch.Broken";

/// The branch that decides the run: a `Choice` on the input that either settles for a
/// span and then FAILS, or leaves at once with a result.
fn deciding_branch() -> Value {
    json!({
        "StartAt": "Gate",
        "States": {
            "Gate": {
                "Type": "Choice",
                "Choices": [
                    { "Variable": "$.broken", "BooleanEquals": true, "Next": "Settle" },
                ],
                "Default": "Fine",
            },
            "Settle": { "Type": "Wait", "Seconds": SETTLE_SECONDS, "Next": "Boom" },
            "Boom": { "Type": "Fail", "Error": BRANCH_ERROR },
            "Fine": { "Type": "Pass", "Result": "no-failure", "End": true },
        },
    })
}

/// A branch holding an inline `Map` over `$.items`, each iteration a single `Wait`: the
/// span is read through a reference path into the item when `by_path`, and stated when it
/// is not.
fn mapping_branch(by_path: bool) -> Value {
    let waits = match by_path {
        true => json!({ "Type": "Wait", "SecondsPath": "$.pause", "End": true }),
        false => json!({ "Type": "Wait", "Seconds": HELD_SECONDS, "End": true }),
    };
    json!({
        "StartAt": "Each",
        "States": {
            "Each": {
                "Type": "Map",
                "ItemsPath": "$.items",
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "INLINE" },
                    "StartAt": "Hold",
                    "States": { "Hold": waits },
                },
                "End": true,
            },
        },
    })
}

/// A branch holding one `Wait` state of its own, and a `Pass` after it that the failure
/// must keep it from ever entering.
fn holding_branch() -> Value {
    json!({
        "StartAt": "Hold",
        "States": {
            "Hold": { "Type": "Wait", "Seconds": HELD_SECONDS, "Next": "After" },
            "After": { "Type": "Pass", "Result": "ran-anyway", "End": true },
        },
    })
}

/// How many events of each type the history holds.
fn tally(events: &[Value]) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for event in events {
        let event_type = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        *counts.entry(event_type).or_default() += 1;
    }
    counts
}

/// Where in the history the one event of type `event_type` sits; `None` where the history
/// holds none.
fn position(events: &[Value], event_type: &str) -> Option<usize> {
    events
        .iter()
        .position(|event| event.get("type").and_then(Value::as_str) == Some(event_type))
}

/// Poll `execution` until it reports a status other than `RUNNING`, and answer that record.
async fn settled(emulator: &Emulator, case: &str, execution: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_execution(emulator, execution).await;
        if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to leave RUNNING, got {described:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row: the sibling branch under test, the input the run is started with, and what the
/// history must hold of it.
struct Row {
    case: &'static str,
    /// The branch the failure catches in flight, listed FIRST so the state reaches it
    /// before the branch that decides the run.
    sibling: Value,
    /// Whether the deciding branch fails.
    broken: bool,
    /// The event types the history must hold, with how many of each.
    expected: &'static [(&'static str, usize)],
    /// And the event types it must hold NONE of.
    absent: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an inline Map whose iterations wait for a span read through a path",
            sibling: mapping_branch(true),
            broken: true,
            expected: &[
                ("MapStateAborted", 1),
                ("MapIterationAborted", 2),
                ("WaitStateAborted", 2),
                // The one `Wait` that really ran out is the failing branch's own settle.
                ("WaitStateExited", 1),
                ("ExecutionFailed", 1),
            ],
            absent: &[
                "MapStateSucceeded",
                "MapStateExited",
                "MapIterationSucceeded",
                "MapIterationFailed",
            ],
        },
        Row {
            case: "the same Map with the span STATED on the Wait rather than read",
            sibling: mapping_branch(false),
            broken: true,
            expected: &[
                ("MapStateAborted", 1),
                ("MapIterationAborted", 2),
                ("WaitStateAborted", 2),
                ("WaitStateExited", 1),
                ("ExecutionFailed", 1),
            ],
            absent: &[
                "MapStateSucceeded",
                "MapStateExited",
                "MapIterationSucceeded",
                "MapIterationFailed",
            ],
        },
        Row {
            case: "a single Wait state of the sibling branch's own",
            sibling: holding_branch(),
            broken: true,
            expected: &[
                ("WaitStateAborted", 1),
                ("WaitStateExited", 1),
                ("ExecutionFailed", 1),
            ],
            // The state after that wait is never entered, and no `Map` is involved.
            absent: &["PassStateEntered", "MapStateAborted", "MapIterationAborted"],
        },
        Row {
            case: "the control: the same Map beside a branch that does not fail",
            sibling: mapping_branch(true),
            broken: false,
            expected: &[
                ("MapStateSucceeded", 1),
                ("MapStateExited", 1),
                ("MapIterationSucceeded", 2),
                ("ExecutionSucceeded", 1),
            ],
            absent: &[
                "MapStateAborted",
                "MapIterationAborted",
                "WaitStateAborted",
                "ExecutionFailed",
            ],
        },
    ]
}

/// RULE: a branch failure cancels whatever its siblings still had running at that instant,
/// and the history records the aborted event the service models for each of them.
#[tokio::test]
async fn a_branch_failure_aborts_what_its_siblings_still_had_running() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let definition = json!({
            "StartAt": "Fan",
            "States": {
                "Fan": {
                    "Type": "Parallel",
                    "Branches": [row.sibling, deciding_branch()],
                    "End": true,
                },
            },
        });
        let machine = create_machine(
            &emulator,
            &format!("sibling-abort-{index}"),
            &definition.to_string(),
        )
        .await;
        // A control run holds its items for no time at all, so the `Map` beside the
        // branch that does not fail reaches its own end.
        let pause = match row.broken {
            true => HELD_SECONDS,
            false => 0,
        };
        let execution = start_execution(
            &emulator,
            &machine,
            "only",
            &json!({ "broken": row.broken, "items": [{ "pause": pause }, { "pause": pause }] })
                .to_string(),
        )
        .await;
        let described = settled(&emulator, case, &execution).await;
        let expected_status = match row.broken {
            true => "FAILED",
            false => "SUCCEEDED",
        };
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some(expected_status),
            "case {case:?}: expected the execution to end {expected_status}, got {described:?}"
        );
        if row.broken {
            assert_eq!(
                described.get("error").and_then(Value::as_str),
                Some(BRANCH_ERROR),
                "case {case:?}: expected the failing branch's own error, got {described:?}"
            );
        }

        let events = history(&emulator, &execution, json!({})).await;
        let counts = tally(&events);
        for (event_type, wanted) in row.expected {
            let held = counts.get(*event_type).copied().unwrap_or(0);
            assert_eq!(
                held, *wanted,
                "case {case:?}: expected {wanted} {event_type} event(s), got {held} in {counts:?}"
            );
        }
        for event_type in row.absent {
            let held = counts.get(*event_type).copied().unwrap_or(0);
            assert_eq!(
                held, 0,
                "case {case:?}: expected no {event_type} event, got {held} in {counts:?}"
            );
        }
        // The last event of a run is the one it ENDED on, whichever way it ended.
        let last = events
            .last()
            .and_then(|event| event.get("type"))
            .and_then(Value::as_str);
        let ended_on = match row.broken {
            true => "ExecutionFailed",
            false => "ExecutionSucceeded",
        };
        assert_eq!(
            last,
            Some(ended_on),
            "case {case:?}: expected the history to end on {ended_on}, got {last:?}"
        );
        // And the cancellation is recorded between the failure that caused it and the
        // state reporting itself failed: the unit that failed is reported first, then
        // what its failure stopped, then the state.
        if row.broken {
            let failing = position(&events, "FailStateEntered")
                .unwrap_or_else(|| panic!("case {case:?}: expected a FailStateEntered"));
            let state_failed = position(&events, "ParallelStateFailed")
                .unwrap_or_else(|| panic!("case {case:?}: expected a ParallelStateFailed"));
            for (event_type, _) in row.expected {
                if !event_type.ends_with("Aborted") {
                    continue;
                }
                let aborted = position(&events, event_type).unwrap_or_else(|| {
                    panic!("case {case:?}: expected a {event_type} in {counts:?}")
                });
                assert!(
                    failing < aborted && aborted < state_failed,
                    "case {case:?}: expected {event_type} (at {aborted}) between \
                     FailStateEntered (at {failing}) and ParallelStateFailed (at \
                     {state_failed})"
                );
            }
        }
    }
}
