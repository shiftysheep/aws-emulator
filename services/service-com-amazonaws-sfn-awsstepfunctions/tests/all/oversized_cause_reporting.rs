// SPDX-License-Identifier: CC0-1.0

//! What this service reports for a failure whose CAUSE is longer than the member that
//! carries it.
//!
//! RULE 1: the Amazon States Language bounds a `Fail` state's `Cause` by nothing of its
//! own, so a definition carrying one longer than the member that reports it is CREATED:
//! what bounds it is the size of the definition itself.
//!
//! RULE 2: such a cause is cut where it is REPORTED, to the characters the modelled
//! `SensitiveCause` (0..32768) carries and marked as cut — a `@length` on a string counts
//! characters, so a cause of many two-byte characters is carried whole when its count is
//! inside that maximum however many bytes it takes.
//!
//! RULE 3: ONE failure is reported as ONE cause: the execution's own
//! (`DescribeExecution`) and the terminal event that records it (`GetExecutionHistory`)
//! are held to the same bound, so the two readings of one failed execution say the same
//! thing.
//!
//! The rows span what the rules generalise over: how long the cause is (well inside the
//! maximum, exactly at it, one character past it, many times it) and how many BYTES each of
//! its characters takes (one, two, four), which is what tells a count of characters from a
//! count of bytes.
//!
//! Driven end to end over this service's own wire protocol through the production router,
//! so what is asserted is what a signed SDK request observes.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`) is
//! the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::MAX_CAUSE_BYTES;

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The error name every machine below fails with, which is what a `Catch` matches on and
/// is well inside the bytes the error member carries whatever the cause does.
const ERROR_NAME: &str = "OversizedCause";

/// What marks a cause this service CUT to the characters the member reports it through.
const CUT_MARK: &str = "...";

/// A definition whose one `Fail` state raises `ERROR_NAME` with `cause` as its `Cause`.
fn failing_with(cause: &str) -> String {
    json!({
        "StartAt": "Boom",
        "States": {
            "Boom": { "Type": "Fail", "Error": ERROR_NAME, "Cause": cause },
        },
    })
    .to_string()
}

/// The cause the terminal event of `execution_arn` reports, which is the one event of its
/// history that records the failure.
async fn event_cause(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let events = history(emulator, execution_arn, json!({ "maxResults": 1000 })).await;
    let details = events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("ExecutionFailed"))
        .filter_map(|event| event.get("executionFailedEventDetails").cloned())
        .collect::<Vec<Value>>();
    assert_eq!(
        details.len(),
        1,
        "case {case:?}: expected exactly one ExecutionFailed event, got {events:?}"
    );
    string(&details[0], "cause")
}

/// RULES 1, 2 and 3 together, one row per length and per character width.
#[tokio::test]
async fn an_oversized_fail_cause_is_created_and_cut_where_it_is_reported() {
    // (case, the character the cause is made of, how many of them it holds)
    let rows: &[(&str, char, usize)] = &[
        ("a cause well inside the maximum", 'c', 16),
        ("a cause at the maximum itself", 'c', MAX_CAUSE_BYTES),
        ("a cause one character past the maximum", 'c', MAX_CAUSE_BYTES + 1),
        ("a cause many times the maximum", 'c', MAX_CAUSE_BYTES * 4),
        // A two-byte character: twenty thousand of them are forty thousand BYTES and
        // twenty thousand CHARACTERS, which is inside a maximum counted in characters.
        ("twenty thousand two-byte characters", 'é', 20_000),
        (
            "two-byte characters past the maximum",
            'é',
            MAX_CAUSE_BYTES + 1,
        ),
        ("four-byte characters inside the maximum", '𝄞', 10_000),
    ];

    let emulator = Emulator::new();
    for (index, (case, character, count)) in rows.iter().enumerate() {
        let cause: String = std::iter::repeat_n(*character, *count).collect();
        // RULE 1: the definition is CREATED, whatever the cause's length.
        let machine = create_machine(
            &emulator,
            &format!("oversized-cause-{index}"),
            &failing_with(&cause),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(ERROR_NAME)),
            "case {case:?}: expected the state's own failure, got {described:?}"
        );

        // RULE 2: the cause is the state's own where it fits, and cut to the characters
        // the member carries — marked as cut — where it does not.
        let reported = string(&described, "cause");
        let characters = reported.chars().count();
        match *count <= MAX_CAUSE_BYTES {
            true => assert_eq!(
                reported, cause,
                "case {case:?}: a cause of {count} characters fits the {MAX_CAUSE_BYTES} the \
                 member carries, so it must be reported whole, got {characters} characters"
            ),
            false => {
                assert_eq!(
                    characters, MAX_CAUSE_BYTES,
                    "case {case:?}: a cause of {count} characters must be cut to \
                     {MAX_CAUSE_BYTES}, got {characters}"
                );
                assert!(
                    reported.ends_with(CUT_MARK),
                    "case {case:?}: a cause that was cut must be marked as cut, got a cause \
                     ending {:?}",
                    reported.chars().rev().take(8).collect::<String>()
                );
                assert!(
                    reported.starts_with(*character),
                    "case {case:?}: the cut cause must still open with the state's own cause, \
                     got {:?}",
                    reported.chars().take(8).collect::<String>()
                );
            }
        }

        // RULE 3: the event that records the failure reports that same cause.
        let recorded = event_cause(&emulator, case, &execution).await;
        assert_eq!(
            recorded, reported,
            "case {case:?}: the event that records the failure and the execution itself must \
             report one cause, got {} characters against {characters}",
            recorded.chars().count()
        );
    }
}
