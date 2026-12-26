// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a reference path a state READS that selects no value, driven over
//! this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **the `*Path` members and `Choice` conditions a state
//! reads SEARCH the document for the place the path names, so a path that selects no value
//! is the executing state's own `States.Runtime` failure — whatever the document along the
//! path looks like** (a member of a value that carries no members, an index of a value that
//! is no array, a place the document simply does not carry). The cause is the diagnosis the
//! READING words — a `*Path` member naming that member, a `Choice` rule's condition naming
//! the path it was written with — inside the sentence the executing state names itself and
//! its entry event in. The step-conflict failure `States.ReferencePathConflict` belongs to a
//! reference path being APPLIED to the document, which `reference_path_conflict_is_terminal`
//! and `map_items_path_step_conflict` span.
//!
//! The rows differ along what the rule generalises over: WHICH reading evaluates the path (a
//! `Wait` state's `SecondsPath` and `TimestampPath`, a `Choice` rule's `Variable`), the value
//! the path's last step was read at (`null`, a string, a number, an object carrying no such
//! member, an array read past its end), which segment it was (a member, an index), how deep in
//! the path it sits, the notation the path is written in (`.name` and `['name']`), the
//! comparator the rule names and whether that rule sits at the top of `Choices` or nested
//! inside `And`/`Not`.
//!
//! Two things every row asserts beside the cause: the failed execution carries NO `output`,
//! and the state the reading failed in is the LAST one entered — a `Choice` whose condition
//! could not be evaluated decided nothing, so neither the rule's `Next` nor the state's
//! `Default` is entered.
//!
//! The control is the second suite: the same `Choice` rule over inputs its path DOES select a
//! value from transitions — to the rule's `Next` or to the `Default`, per the comparator — so
//! the failures above belong to the unresolvable path rather than to the definition.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The error name every reading of a path that selected nothing fails under.
const RUNTIME: &str = "States.Runtime";

/// One row: the state to run, the input to run it on, and the diagnosis the state names
/// itself around.
struct Row {
    case: &'static str,
    /// The state the definition declares under the name [`STATE`].
    state: Value,
    input: &'static str,
    /// The event the state records when it is ENTERED, which the sentence names the id of.
    entered: &'static str,
    /// What the reading says, with no state named in it.
    diagnosis: String,
}

/// The one state every row declares, so the sentence names the same state in each.
const STATE: &str = "Readers";

/// The diagnosis a `*Path` member whose path selected nothing states.
fn parameter_without_input_value(member: &str, path: &str) -> String {
    format!("The {member} parameter does not reference an input value: {path}")
}

/// The diagnosis a `Choice` rule's condition path that selected nothing states.
fn invalid_choice_condition_path(path: &str) -> String {
    format!("Invalid path '{path}': The choice state's condition path references an invalid value.")
}

/// A `Choice` state whose single rule reads `variable`, with a `Default` so a rule that
/// merely did not match would transition rather than fail.
fn choice(variable: &str) -> Value {
    choice_rule(json!({ "Variable": variable, "StringEquals": "never", "Next": "Done" }))
}

/// A `Choice` state whose single rule is `rule`, with a `Default` so a rule that merely did
/// not match would transition rather than fail.
fn choice_rule(rule: Value) -> Value {
    json!({ "Type": "Choice", "Choices": [rule], "Default": "Done" })
}

/// The state every row's definition names as the one the failing state would have
/// transitioned to: it is both the rule's `Next` and the state's `Default`, so a row that
/// entered it transitioned where the rule under test says nothing can be decided.
const AFTER: &str = "Done";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Wait state's SecondsPath whose last step reads a null member",
            state: json!({ "Type": "Wait", "SecondsPath": "$.val.seconds", "Next": "Done" }),
            input: r#"{"val":null}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.val.seconds"),
        },
        Row {
            case: "a Wait state's SecondsPath whose last step reads a member of a string",
            state: json!({ "Type": "Wait", "SecondsPath": "$.val.seconds", "Next": "Done" }),
            input: r#"{"val":"ten"}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.val.seconds"),
        },
        Row {
            case: "a Wait state's SecondsPath naming a member the input does not carry",
            state: json!({ "Type": "Wait", "SecondsPath": "$.seconds", "Next": "Done" }),
            input: r#"{"other":5}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.seconds"),
        },
        Row {
            case: "a Wait state's SecondsPath reading past the end of an array",
            state: json!({ "Type": "Wait", "SecondsPath": "$.vals[3]", "Next": "Done" }),
            input: r#"{"vals":[1,2]}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.vals[3]"),
        },
        Row {
            case: "a Wait state's TimestampPath whose last step reads a member of a number",
            state: json!({ "Type": "Wait", "TimestampPath": "$.when.at", "Next": "Done" }),
            input: r#"{"when":7}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("TimestampPath", "$.when.at"),
        },
        Row {
            case: "a Choice rule indexing a scalar string",
            state: choice("$.a[0]"),
            input: r#"{"a":"a-scalar-string"}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.a[0]"),
        },
        Row {
            case: "a Choice rule reading a member of a null value",
            state: choice("$.a.b"),
            input: r#"{"a":null}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.a.b"),
        },
        Row {
            case: "a Choice rule naming a member the input does not carry",
            state: choice("$.missing"),
            input: r#"{"a":1}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.missing"),
        },
        Row {
            case: "a Choice rule indexing past the end of an array",
            state: choice("$.items[5]"),
            input: r#"{"items":["a","b"]}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.items[5]"),
        },
        Row {
            case: "a Choice rule indexing past the end of an array in bracket notation",
            state: choice("$['items'][2]"),
            input: r#"{"items":["a","b"]}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$['items'][2]"),
        },
        Row {
            case: "a Choice rule indexing a number deep in the path",
            state: choice("$.a.b[0]"),
            input: r#"{"a":{"b":3}}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.a.b[0]"),
        },
        Row {
            case: "a Choice rule reading a member of an array",
            state: choice("$.items.first"),
            input: r#"{"items":["a","b"]}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.items.first"),
        },
        Row {
            case: "a Choice rule whose numeric condition is nested in 'And'",
            state: choice_rule(json!({
                "And": [{ "Variable": "$.n[0]", "NumericEquals": 1 }],
                "Next": "Done",
            })),
            input: r#"{"n":7}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.n[0]"),
        },
        Row {
            case: "a Choice rule whose condition is nested in 'Not'",
            state: choice_rule(json!({
                "Not": { "Variable": "$.a[0]", "StringEquals": "never" },
                "Next": "Done",
            })),
            input: r#"{"a":"a-scalar-string"}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.a[0]"),
        },
    ]
}

/// Whether any event of `events` entered the state `name`, over every state type's own
/// entered event.
fn entered_state(events: &[Value], name: &str) -> bool {
    events.iter().any(|event| {
        event
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.ends_with("StateEntered"))
            && event
                .get("stateEnteredEventDetails")
                .and_then(|details| details.get("name"))
                .and_then(Value::as_str)
                == Some(name)
    })
}

/// The id of the event `kind` that entered the state [`STATE`].
fn entered_event_id(case: &str, events: &[Value], kind: &str) -> i64 {
    events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some(kind))
        .and_then(|event| event.get("id").and_then(Value::as_i64))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {kind} event, got {events:?}"))
}

/// RULE: a path a state READS that selected no value ends the execution under
/// `States.Runtime`, with the reading's own diagnosis inside the sentence the state names
/// itself and its entry event in — never the step-conflict failure of a result being placed.
#[tokio::test]
async fn a_path_that_selects_nothing_is_the_states_own_runtime_failure() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every row is started first and read afterwards, so what each wait is for is the
    // CONDITION — the execution leaving `RUNNING` — rather than a span.
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let definition = json!({
            "StartAt": STATE,
            "States": {
                STATE: row.state,
                AFTER: { "Type": "Pass", "End": true },
            },
        });
        let machine = create_machine(
            &emulator,
            &format!("reads-nothing-{index}"),
            &definition.to_string(),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", row.input).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RUNTIME)),
            "case {case:?}: expected the execution to fail with {RUNTIME}, got {described:?}"
        );
        let events = history(&emulator, &execution, json!({})).await;
        let entered = entered_event_id(case, &events, row.entered);
        let expected = format!(
            "An error occurred while executing the state '{STATE}' (entered at the event id \
             #{entered}). {}",
            row.diagnosis
        );
        let cause = string(&described, "cause");
        assert_eq!(
            cause, expected,
            "case {case:?}: expected the cause {expected:?}, got {cause:?}"
        );
        assert_eq!(
            described.get("output"),
            None,
            "case {case:?}: a failed execution carries no output, got {described:?}"
        );
        assert!(
            !entered_state(&events, AFTER),
            "case {case:?}: expected the state {AFTER:?} never to be entered, got {events:?}"
        );
    }
}

/// CONTROL for the rule above: the same `Choice` rule over an input its condition path DOES
/// select a value from decides a transition — the rule's own `Next` where the comparator
/// holds, the state's `Default` where it does not — so the failures above are attributable to
/// the path and not to the definition.
#[tokio::test]
async fn a_condition_path_that_selects_a_value_decides_the_transition() {
    let emulator = Emulator::new();

    // (case, the execution's input, the state the Choice must transition to)
    let rows: [(&str, &str, &str); 3] = [
        ("an index the array carries, matching the comparator", r#"{"a":["x"]}"#, "Matched"),
        ("an index the array carries, not matching", r#"{"a":["other"]}"#, "Fallback"),
        ("an index of a nested array", r#"{"a":["x","y"]}"#, "Matched"),
    ];

    let definition = json!({
        "StartAt": STATE,
        "States": {
            STATE: {
                "Type": "Choice",
                "Choices": [{ "Variable": "$.a[0]", "StringEquals": "x", "Next": "Matched" }],
                "Default": "Fallback",
            },
            "Matched": { "Type": "Pass", "Result": "matched", "End": true },
            "Fallback": { "Type": "Pass", "Result": "fell-back", "End": true },
        },
    })
    .to_string();
    let machine = create_machine(&emulator, "reads-something", &definition).await;

    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, input, _)) in rows.iter().enumerate() {
        started.push(start_execution(&emulator, &machine, &format!("run-{index}"), input).await);
    }

    for ((case, _, target), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution to succeed, got {described:?}"
        );
        let events = history(&emulator, &execution, json!({})).await;
        assert!(
            entered_state(&events, target),
            "case {case:?}: expected the state {target:?} to be entered, got {events:?}"
        );
    }
}
