// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the NUMBERS a JSONata-mode execution puts out, driven over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: a number a state's expression computes is carried into that
//! state's output as the double the language computed — written as the shortest decimal
//! that reads back as exactly that double — so a client reading the output recovers the
//! figure the arithmetic produced, not a neighbouring one. A figure rounded to a fixed
//! number of fractional digits is a DIFFERENT number: the square root of two rounded to
//! fourteen fractional digits squares to something that is not two.
//!
//! The rows differ along what the rule generalises over: which arithmetic produces the
//! figure (a root, a reciprocal power, a quotient, a sum of two decimals, a product), how
//! many significant digits the double needs (the full seventeen, sixteen, one), and
//! whether the figure is a whole number, which the language writes with no fractional part
//! at all.
//!
//! That figure is the same one at every reading of the run: the state's own exit event
//! and the execution's terminal event carry it, and a later state that reads it back out
//! of a variable the earlier one assigned computes from the double, not from a rounding
//! of it.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use std::time::Instant;

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator, SETTLE_DEADLINE,
    SETTLE_POLL,
};

/// One row: the case, the JSONata expression the state's `Output` computes the figure
/// with, the double it comes to, and the decimal the output document spells it with.
struct Row {
    case: &'static str,
    expression: &'static str,
    figure: f64,
    written: &'static str,
}

/// A JSONata definition whose one state puts out `{ "figure": <expression> }`.
fn computing(expression: &str) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Compute",
        "States": {
            "Compute": {
                "Type": "Pass",
                "Output": format!("{{% {{ \"figure\": {expression} }} %}}"),
                "End": true,
            },
        },
    })
    .to_string()
}

/// RULE: the figure a JSONata expression computes reaches the execution's output as the
/// double it is, spelled by the shortest decimal that reads back as that double.
#[tokio::test]
async fn a_computed_figure_reaches_the_output_as_the_double_the_expression_produced() {
    let rows: [Row; 6] = [
        Row {
            case: "a root needing all seventeen significant digits",
            expression: "$sqrt($states.input.two)",
            figure: ::std::f64::consts::SQRT_2,
            written: "1.4142135623730951",
        },
        Row {
            case: "a reciprocal power",
            expression: "$power($states.input.three, -2)",
            figure: 0.111_111_111_111_111_1,
            written: "0.1111111111111111",
        },
        Row {
            case: "a quotient of two whole numbers",
            expression: "$states.input.two / $states.input.three",
            figure: 2.0 / 3.0,
            written: "0.6666666666666666",
        },
        Row {
            case: "a sum whose double is neither addend's figure",
            expression: "0.1 + 0.2",
            figure: 0.300_000_000_000_000_04,
            written: "0.30000000000000004",
        },
        Row {
            case: "a product of a root and a whole number",
            expression: "$sqrt($states.input.two) * 10",
            figure: 14.142_135_623_730_951,
            written: "14.142135623730951",
        },
        Row {
            case: "a root that is a whole number, which carries no fractional part",
            expression: "$sqrt($states.input.sixteen)",
            figure: 4.0,
            written: "4",
        },
    ];
    // The figures the expressions read, so each row's arithmetic runs over the
    // EXECUTION's input rather than over literals the definition carries.
    let input = json!({ "two": 2, "three": 3, "sixteen": 16 }).to_string();

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("computed-figure-{index}"),
            &computing(row.expression),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let Row {
            case,
            expression,
            figure,
            written,
        } = row;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to succeed, got {described:?}"
        );
        let output = string(&described, "output");
        let expected = format!("{{\"figure\":{written}}}");
        assert_eq!(
            output, expected,
            "case {case:?}: expected the output document {expected:?}, got {output:?}"
        );
        // And the decimal that document spells names exactly the double the arithmetic
        // comes to, read with the standard library's own reader: a decimal of seventeen
        // significant digits is only the figure it reads back as.
        let read: f64 = written.parse().unwrap_or_else(|why| {
            panic!("case {case:?}: expected {written:?} to be a decimal: {why}")
        });
        assert_eq!(
            read, *figure,
            "case {case:?}: expected the decimal {written:?} to name {figure:?}, got {read:?}"
        );
    }
}

/// One member of a document a reading of the run carries: its name, the decimal the figure
/// is spelled by, and the double that decimal names.
struct Member {
    name: &'static str,
    written: &'static str,
    figure: f64,
}

/// Every one of `members` is in the document `document` holds the text of, spelled by its
/// own decimal and reading back as its own double.
fn carries(case: &str, document: &str, members: &[Member]) {
    let parsed: Value = ::serde_json::from_str(document).unwrap_or_else(|why| {
        panic!("case {case:?}: expected {document:?} to be a document: {why}")
    });
    for Member {
        name,
        written,
        figure,
    } in members
    {
        let member = parsed
            .get(name)
            .unwrap_or_else(|| panic!("case {case:?}: expected a member {name:?} in {parsed:?}"));
        assert_eq!(
            member.to_string(),
            *written,
            "case {case:?}: expected {name:?} to be written {written:?}, got {member:?}"
        );
        assert_eq!(
            member.as_f64(),
            Some(*figure),
            "case {case:?}: expected {name:?} to read as {figure:?}, got {member:?}"
        );
    }
}

/// The events of `execution` once its terminal event has been written, looked for again
/// until it is there or the generous deadline passes: the wait is for that CONDITION, so
/// nothing here depends on how fast the host runs.
async fn settled_history(emulator: &Emulator, case: &str, execution: &str) -> Vec<Value> {
    let began = Instant::now();
    loop {
        let events = history(emulator, execution, json!({})).await;
        if events
            .iter()
            .any(|event| event.get("type").and_then(Value::as_str) == Some("ExecutionSucceeded"))
        {
            return events;
        }
        assert!(
            began.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: expected the execution's outcome to be written, got {events:?}"
        );
        ::std::thread::sleep(SETTLE_POLL);
    }
}

/// The `output` the one `PassStateExited` event of the state `name` recorded.
fn exited_output(case: &str, events: &[Value], name: &str) -> String {
    let exits: Vec<&Value> = events
        .iter()
        .filter(|event| {
            event.get("type").and_then(Value::as_str) == Some("PassStateExited")
                && event
                    .pointer("/stateExitedEventDetails/name")
                    .and_then(Value::as_str)
                    == Some(name)
        })
        .collect();
    assert_eq!(
        exits.len(),
        1,
        "case {case:?}: expected one exit of {name:?}, got {exits:?}"
    );
    exits[0]
        .pointer("/stateExitedEventDetails/output")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an output in {:?}", exits[0]))
        .to_string()
}

/// RULE: the double an expression computed is the figure EVERY reading of the run reports
/// — the execution's own output, the output the state recorded when it exited, and the
/// terminal event of the execution — and a state that reads the figure back out of a
/// variable an earlier state assigned computes from that double rather than from a
/// rounding of it.
///
/// The second state's `squared` is what makes the carry observable: the square of the
/// double of the square root of two is a figure just past two, while the square of a root
/// rounded to a fixed fractional width is a different figure again, so this member reads
/// the double that crossed the state boundary.
#[tokio::test]
async fn every_reading_of_the_run_reports_the_figure_the_expression_produced() {
    let case = "a figure computed in one state and carried into the next";
    // The first state's own output: a root, a reciprocal power and a quotient, each
    // computed over the EXECUTION's input.
    let computed = [
        Member {
            name: "root",
            written: "1.4142135623730951",
            figure: ::std::f64::consts::SQRT_2,
        },
        Member {
            name: "recip",
            written: "0.1111111111111111",
            figure: 0.111_111_111_111_111_1,
        },
        Member {
            name: "quotient",
            written: "0.6666666666666666",
            figure: 2.0 / 3.0,
        },
    ];
    // The second state's, computed over the VARIABLE the first assigned.
    let carried = [
        Member {
            name: "carried",
            written: "1.4142135623730951",
            figure: ::std::f64::consts::SQRT_2,
        },
        Member {
            name: "squared",
            written: "2.0000000000000004",
            figure: 2.000_000_000_000_000_4,
        },
    ];

    let definition = json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Compute",
        "States": {
            "Compute": {
                "Type": "Pass",
                "Output": "{% { \"root\": $sqrt($states.input.two), \
                                 \"recip\": $power($states.input.three, -2), \
                                 \"quotient\": $states.input.two / $states.input.three } %}",
                "Assign": { "root": "{% $sqrt($states.input.two) %}" },
                "Next": "Carry",
            },
            "Carry": {
                "Type": "Pass",
                "Output": "{% { \"carried\": $root, \"squared\": $root * $root } %}",
                "End": true,
            },
        },
    })
    .to_string();

    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "carried-figure", &definition).await;
    let input = json!({ "two": 2, "three": 3 }).to_string();
    let execution = start_execution(&emulator, &machine, "only", &input).await;

    let described = settled_execution(&emulator, case, &execution).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the run to succeed, got {described:?}"
    );
    carries(case, &string(&described, "output"), &carried);

    let events = settled_history(&emulator, case, &execution).await;
    carries(case, &exited_output(case, &events, "Compute"), &computed);
    carries(case, &exited_output(case, &events, "Carry"), &carried);
    let succeeded: Vec<&Value> = events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("ExecutionSucceeded"))
        .collect();
    assert_eq!(
        succeeded.len(),
        1,
        "case {case:?}: expected one terminal event, got {succeeded:?}"
    );
    let outcome = succeeded[0]
        .pointer("/executionSucceededEventDetails/output")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an output in {:?}", succeeded[0]));
    carries(case, outcome, &carried);
}
