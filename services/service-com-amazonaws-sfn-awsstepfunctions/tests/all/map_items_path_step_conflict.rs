// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a `Map` state whose `ItemsPath` carries a step that cannot be
//! APPLIED to the state's effective input, driven over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **a `Map` state's items are selected by APPLYING its
//! `ItemsPath` — a reference path — to its effective input one step at a time, so a step
//! that cannot be applied to the value it reaches (a member of a value that is not an
//! object or that does not carry that member, an index of a value that is not an array or
//! that the array does not reach) ends the execution `FAILED` with error
//! `States.ReferencePathConflict` and cause `Unable to apply step "<step>" to input
//! <the whole document the path was applied to>`, before any iteration runs and with
//! neither a `Retry` nor a `Catch` — that
//! error named included — taking it over.** Applying a step is not searching for it: there
//! is nothing for the rest of the path to be applied to, whichever way the step failed.
//!
//! The rows differ along what the rule generalises over: the TYPE the step was applied to
//! (an array, a string, a number, a boolean, `null`, an object), WHICH step it was (a
//! member, an index), how DEEP in the path it sits, the FORM the path writes it in (`.name`
//! and `['name']`), and whether the value it reached carries the named place at all.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` declares every suite of this target, so both
//! are reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The error a reference-path step that could not be applied reports.
const CONFLICT: &str = "States.ReferencePathConflict";

/// The error every other failure of a state's own expressions reports, which the catchers
/// below name beside the conflict to show that neither takes it over.
const RUNTIME: &str = "States.Runtime";

/// The `Map` state every row declares, and the state its error handling would take the
/// execution on at — which must never be entered.
const MAP: &str = "M";
const RECOVERED: &str = "Recovered";

/// The history a run that failed on its items carries: the state was entered and nothing
/// was iterated for it.
const FAILED_BEFORE_ANY_ITERATION: [&str; 3] =
    ["ExecutionStarted", "MapStateEntered", "ExecutionFailed"];

/// What one row expects of its run.
enum Expected {
    /// A step the path could not apply: the step as the path wrote it, and the document
    /// the path was applied to as the execution carries it — the whole document, however
    /// deep in the path the failing step sits.
    Conflict {
        step: &'static str,
        applied_to: &'static str,
    },
    /// The items were selected, so the state iterated them.
    Iterated(&'static str),
}

/// One row: the `ItemsPath` the `Map` state declares, the execution input and the outcome.
struct Row {
    case: &'static str,
    items_path: &'static str,
    input: &'static str,
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a member step applied to the array the input itself is",
            items_path: "$.items",
            input: r#"["A","A"]"#,
            expected: Expected::Conflict {
                step: "items",
                applied_to: r#"["A","A"]"#,
            },
        },
        Row {
            case: "the same step written in its bracket form",
            items_path: "$['items']",
            input: "[1]",
            expected: Expected::Conflict {
                step: "items",
                applied_to: "[1]",
            },
        },
        Row {
            case: "a member step applied to a string",
            items_path: "$.items",
            input: r#""just text""#,
            expected: Expected::Conflict {
                step: "items",
                applied_to: r#""just text""#,
            },
        },
        Row {
            case: "a SECOND member step applied to a number",
            items_path: "$.batch.items",
            input: r#"{"batch":7}"#,
            expected: Expected::Conflict {
                step: "items",
                applied_to: r#"{"batch":7}"#,
            },
        },
        Row {
            case: "a member step applied to null",
            items_path: "$.batch.items",
            input: r#"{"batch":null}"#,
            expected: Expected::Conflict {
                step: "items",
                applied_to: r#"{"batch":null}"#,
            },
        },
        Row {
            case: "a member step applied to a boolean",
            items_path: "$.flag.items",
            input: r#"{"flag":true}"#,
            expected: Expected::Conflict {
                step: "items",
                applied_to: r#"{"flag":true}"#,
            },
        },
        Row {
            case: "an INDEX step applied to an object",
            items_path: "$.batch[0]",
            input: r#"{"batch":{"a":1}}"#,
            expected: Expected::Conflict {
                step: "0",
                applied_to: r#"{"batch":{"a":1}}"#,
            },
        },
        // A step that names a place the document does not carry cannot be applied to it
        // either: there is nothing for the rest of the path to be applied to.
        Row {
            case: "a member step the object it applies to does not carry",
            items_path: "$.items",
            input: r#"{"other":[1]}"#,
            expected: Expected::Conflict {
                step: "items",
                applied_to: r#"{"other":[1]}"#,
            },
        },
        Row {
            case: "an index step past the end of the array it applies to",
            items_path: "$.items[3]",
            input: r#"{"items":[1,2]}"#,
            expected: Expected::Conflict {
                step: "3",
                applied_to: r#"{"items":[1,2]}"#,
            },
        },
        // The control row: every step of the path APPLIES, so nothing conflicted.
        Row {
            case: "a path every step of which names a place the input carries",
            items_path: "$.items",
            input: r#"{"items":["A","A"]}"#,
            expected: Expected::Iterated(r#"["A","A"]"#),
        },
    ]
}

/// The definition one row runs: a `Map` state reading `items_path`, under a `Retry` and
/// the catchers that would answer for the conflict if anything answered for it.
fn definition(items_path: &str) -> String {
    json!({
        "StartAt": MAP,
        "States": {
            MAP: {
                "Type": "Map",
                "ItemsPath": items_path,
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "INLINE" },
                    "StartAt": "Echo",
                    "States": { "Echo": { "Type": "Pass", "End": true } },
                },
                "Retry": [{
                    "ErrorEquals": ["States.ALL"],
                    "IntervalSeconds": 1,
                    "MaxAttempts": 2,
                    "BackoffRate": 1.0,
                }],
                "Catch": [
                    { "ErrorEquals": [CONFLICT], "Next": RECOVERED },
                    { "ErrorEquals": [RUNTIME], "Next": RECOVERED },
                    { "ErrorEquals": ["States.ALL"], "Next": RECOVERED },
                ],
                "End": true,
            },
            RECOVERED: { "Type": "Pass", "End": true },
        },
    })
    .to_string()
}

/// The kinds of the events `execution` recorded, in order.
async fn event_kinds(emulator: &Emulator, execution: &str) -> Vec<String> {
    history(emulator, execution, json!({}))
        .await
        .iter()
        .map(|event| string(event, "type"))
        .collect()
}

/// RULE: a step of a `Map` state's `ItemsPath` that cannot be applied to the value it
/// reaches fails the execution with `States.ReferencePathConflict`, naming the step and
/// the document the path was applied to — whole — with nothing iterated and nothing
/// catching it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_items_path_step_that_cannot_be_applied_is_a_reference_path_conflict() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every row is started first and read afterwards, so what each wait is for is the
    // CONDITION — the execution leaving `RUNNING` — rather than a span.
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("items-step-{index}"),
            &definition(row.items_path),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", row.input).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        let described = settled_execution(&emulator, case, &execution).await;
        let status = described.get("status").and_then(Value::as_str);
        let error = described.get("error").and_then(Value::as_str);
        match &row.expected {
            Expected::Conflict { step, applied_to } => {
                assert_eq!(
                    (status, error, described.get("output")),
                    (Some("FAILED"), Some(CONFLICT), None),
                    "case {case:?}: expected FAILED with {CONFLICT} and no output, got \
                     {described:?}"
                );
                let expected = format!("Unable to apply step \"{step}\" to input {applied_to}");
                let cause = string(&described, "cause");
                assert_eq!(
                    cause, expected,
                    "case {case:?}: expected the cause {expected:?}, got {cause:?}"
                );
                // Nothing was iterated and nothing answered for the failure: the state was
                // entered, the run ended there, and no catcher's target was reached.
                let kinds = event_kinds(&emulator, &execution).await;
                assert_eq!(
                    kinds, FAILED_BEFORE_ANY_ITERATION,
                    "case {case:?}: expected the history {FAILED_BEFORE_ANY_ITERATION:?}, got \
                     {kinds:?}"
                );
            }
            Expected::Iterated(output) => {
                assert_eq!(
                    (status, described.get("output").and_then(Value::as_str)),
                    (Some("SUCCEEDED"), Some(*output)),
                    "case {case:?}: expected SUCCEEDED with the items it iterated, got \
                     {described:?}"
                );
            }
        }
    }
}
