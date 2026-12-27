// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ACCOUNT a JSONata-mode state reports for an expression that
//! threw, driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule: the tail of the cause of a `States.QueryEvaluationError` is the LANGUAGE's own
//! account of the failure — the error code, a colon and the message that code states — and
//! nothing else. Where the engine underneath this service words a note of its own about
//! what its walk saw before the message, that note is the engine's and not the language's,
//! so no reader parsing the cause back into a code and a message sees it. The selection of
//! exactly one matching value is the failure class the engine notes that way, under two
//! codes: one for a predicate nothing matched and one for a predicate more than one value
//! matched. A deliberate failure, whose message is a text the caller handed it, keeps every
//! word of that text — the ones that read like such a note included — which is the control.
//!
//! The harness (`Emulator`, `create_machine`, `settled_execution`, `start_execution`) is
//! the one `state_machine_lifecycle` builds, and the cause wording and the readings are the
//! ones `jsonata_evaluation_failure_routing` states; `tests/all/main.rs` picks this file up,
//! so each is reached through `crate::<suite>`. Every wait below is for the CONDITION an
//! execution has left `RUNNING`, through that one reader, rather than for a span.

use serde_json::{json, Value};

use crate::jsonata_evaluation_failure_routing::{
    diagnosed, output_of, ENTERED_AT, QUERY_EVALUATION_ERROR,
};
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, Emulator,
};

/// The state every definition below evaluates its expression in, which the cause names.
const STATE: &str = "Pick";

/// The member of the state's `Output` the expression is written in, and the field the
/// cause names for it.
const MEMBER: &str = "line";
const FIELD: &str = "Output/line";

/// What the language states for a selection of exactly one value that matched NOTHING, and
/// what it states for one more than one value matched. Both are the fixed text of the
/// code's own message — the catalogue the engine underneath this service renders, which is
/// also what the service records: the program is the opaque `definition` string, so the
/// model states neither code.
const NO_MATCH: &str =
    "D3139: The $single() function expected exactly 1 matching result.  Instead it matched 0.";
const MANY_MATCHES: &str =
    "D3138: The $single() function expected exactly 1 matching result.  Instead it matched more.";

/// A one-state JSONata definition whose `Pass` state writes `expression` into the member
/// [`MEMBER`] of its `Output`, with no handler at all: the execution ends on a failure.
fn definition(expression: &str) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": STATE,
        "States": {
            STATE: {
                "Type": "Pass",
                "Output": { MEMBER: format!("{{% {expression} %}}") },
                "End": true,
            },
        },
    })
    .to_string()
}

/// The cause of a query-evaluation failure ends with the language's own account of it,
/// with nothing the engine noted about its own walk in front of the message.
///
/// Rows vary along how many values the predicate matched (none, two of several, every
/// element, none at all because the array is empty), along the type the selection is over
/// (objects, numbers, strings) and along who worded the message: the two rows whose text a
/// caller handed the failure keep it whole, and one of them spells exactly the note the
/// engine words for a selection that matched nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_thrown_expression_reports_the_languages_account_and_no_note_of_the_engines() {
    // (case, the expression the Output member is, the account the cause must end with)
    let rows: [(&str, &str, &str); 8] = [
        (
            "a predicate no element of an array of objects matched",
            "$single($states.input.lines, function($l) { $l.sku = $states.input.sku })",
            NO_MATCH,
        ),
        (
            "a predicate no number matched",
            "$single($states.input.quantities, function($n) { $n > 100 })",
            NO_MATCH,
        ),
        (
            "a predicate over an array with no elements to match",
            "$single($states.input.empty, function($n) { true })",
            NO_MATCH,
        ),
        (
            "a predicate two of several objects matched",
            "$single($states.input.lines, function($l) { $l.sku = 'ap-1' })",
            MANY_MATCHES,
        ),
        (
            "a predicate every number matched",
            "$single($states.input.quantities, function($n) { $n > 0 })",
            MANY_MATCHES,
        ),
        (
            "a predicate two strings matched",
            "$single($states.input.codes, function($s) { $s = 'a' })",
            MANY_MATCHES,
        ),
        (
            "a deliberate failure whose text reads like the engine's own note",
            "$error('No values matched the predicate.: the ledger is empty')",
            "D3137: No values matched the predicate.: the ledger is empty",
        ),
        (
            "a failed assertion whose text reads like the engine's own note",
            "($assert(false, 'More than one value matched the predicate at index 1'); 1)",
            "D3141: More than one value matched the predicate at index 1",
        ),
    ];

    let emulator = Emulator::new();
    // One document every row reads: a code no line carries, lines two of which share a
    // code, numbers, strings and an array with nothing in it.
    let input = json!({
        "sku": "zz-0",
        "lines": [
            { "sku": "ap-1", "qty": 2 },
            { "sku": "bo-7", "qty": 5 },
            { "sku": "ap-1", "qty": 9 },
        ],
        "quantities": [2, 5, 9],
        "codes": ["a", "b", "a"],
        "empty": [],
    })
    .to_string();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, expression, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("single-account-{index}"),
            &definition(expression),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    for ((case, expression, account), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        let expected = diagnosed(STATE, ENTERED_AT, expression, FIELD, account);
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("cause").and_then(Value::as_str),
                described.get("output").and_then(Value::as_str),
            ),
            (
                Some("FAILED"),
                Some(QUERY_EVALUATION_ERROR),
                Some(expected.as_str()),
                None,
            ),
            "case {case:?}: expected the execution to fail with {expected:?} and carry no \
             output, got {described:?}"
        );
    }
}

/// The same selection a failing row asks for answers the ONE matching value where exactly
/// one matches, so what the rows above pin is the account of a failure rather than a
/// function this service cannot compute.
///
/// Rows vary along the type the selection is over and along where in the array the one
/// matching element sits: first, last and alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_selection_exactly_one_value_matches_answers_that_value() {
    // (case, the expression the Output member is, the value the member must carry)
    let rows: [(&str, &str, Value); 4] = [
        (
            "the one object whose code the input names",
            "$single($states.input.lines, function($l) { $l.sku = $states.input.sku })",
            json!({ "sku": "bo-7", "qty": 5 }),
        ),
        (
            "the first element, the only one that matches",
            "$single($states.input.quantities, function($n) { $n < 5 })",
            json!(2),
        ),
        (
            "the last element, the only one that matches",
            "$single($states.input.quantities, function($n) { $n > 5 })",
            json!(9),
        ),
        (
            "the one element of a one-element array",
            "$single($states.input.codes, function($s) { $s = 'b' })",
            json!("b"),
        ),
    ];

    let emulator = Emulator::new();
    let input = json!({
        "sku": "bo-7",
        "lines": [
            { "sku": "ap-1", "qty": 2 },
            { "sku": "bo-7", "qty": 5 },
        ],
        "quantities": [2, 5, 9],
        "codes": ["b"],
    })
    .to_string();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, expression, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("single-value-{index}"),
            &definition(expression),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    for ((case, _, value), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the selection to produce its value, got {described:?}"
        );
        let produced = output_of(&described);
        let wanted = json!({ MEMBER: value });
        assert_eq!(
            produced, wanted,
            "case {case:?}: expected the output {wanted}, got {produced}"
        );
    }
}
