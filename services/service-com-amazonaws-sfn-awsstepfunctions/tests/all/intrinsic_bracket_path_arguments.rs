// SPDX-License-Identifier: CC0-1.0

//! What an INTRINSIC invocation makes of an argument written as a BRACKET-notation path
//! — driven over this service's own wire protocol through the production router, so what
//! is asserted is what a signed AWS SDK request observes.
//!
//! The rule under test: an intrinsic argument that opens with the root marker is a PATH,
//! and the bracket form is how the Amazon States Language spells a member name the dot
//! shorthand cannot — a name carrying whitespace, a separator or a quote. So such an
//! argument resolves against the data the state is evaluated over exactly as the same
//! member written in the shorthand would, and the value the function computed from it is
//! what the state puts out: `StartSyncExecution` reports it as the run's `output`
//! (`smithy_query(query="operation",operation="StartSyncExecution")`, whose `status` is
//! the required `SyncExecutionStatus` enum).
//!
//! The harness (`Emulator`) is the one `state_machine_lifecycle` builds and the EXPRESS
//! machine comes from `sync_execution`'s own helper; `tests/all/main.rs` is this binary's
//! crate root, so both are reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::Emulator;
use crate::sync_execution::create_express;

/// One `Pass` state building ONE member with `expression`, which is the reference field
/// the invocation under test is written in.
fn building(expression: &str) -> String {
    let built = json!({ "built.$": expression });
    format!(
        r#"{{"StartAt":"A","States":{{"A":{{"Type":"Pass","Parameters":{built},"OutputPath":"$.built","End":true}}}}}}"#
    )
}

/// An intrinsic argument written in the bracket form resolves against the execution's own
/// input, and the function's result is the run's output.
///
/// Rows vary along what the bracket form spells that the shorthand cannot — a name
/// carrying a space, a hyphen, a dot, a comma, a quote — along the function the argument
/// is handed to (`States.Format` over several arguments, `States.JsonToString`,
/// `States.ArrayGetItem` over a nested array), along mixing the two spellings in one
/// invocation, and along nesting one invocation inside another.
#[tokio::test]
async fn an_intrinsic_argument_written_as_a_bracket_path_reads_the_member_it_names() {
    // (case, the invocation, the execution input, the output the run reports)
    let cases: [(&str, &str, &str, Value); 8] = [
        (
            "names the shorthand cannot spell, in one Format",
            "States.Format('{}|{}|{}', $['order id'], $['qty'], $['city name'])",
            r#"{"order id":"A-17","qty":5,"city name":"Springfield"}"#,
            json!("A-17|5|Springfield"),
        ),
        (
            "a member name carrying a hyphen",
            "States.Format('{}', $['line-total'])",
            r#"{"line-total":42}"#,
            json!("42"),
        ),
        (
            // The bracket form reads the whole quoted string as the name, so a `.` in it
            // is a character of that name rather than a step into a member.
            "a member name carrying a dot",
            "States.Format('{}', $['a.b'])",
            r#"{"a.b":"dotted","a":{"b":"nested"}}"#,
            json!("dotted"),
        ),
        (
            // And a `,` inside the string is a character of the name rather than the
            // comma that separates two arguments of the invocation.
            "a member name carrying a comma",
            "States.Format('{} and {}', $['x, y'], $['z'])",
            r#"{"x, y":"pair","z":"last"}"#,
            json!("pair and last"),
        ),
        (
            // A quote of the OTHER kind inside the string is a character of the name too.
            "a member name carrying a quote of the other kind",
            r#"States.Format('{}', $["it's"])"#,
            r#"{"it's":"quoted"}"#,
            json!("quoted"),
        ),
        (
            "the two spellings mixed in one invocation",
            "States.Format('{}/{}', $['order id'], $.ship['to city'])",
            r#"{"order id":"A-17","ship":{"to city":"Springfield"}}"#,
            json!("A-17/Springfield"),
        ),
        (
            "a bracket path into a nested array, read by another function",
            "States.ArrayGetItem($['pick list'], 1)",
            r#"{"pick list":["first","second","third"]}"#,
            json!("second"),
        ),
        (
            "an invocation nested inside another over a bracket path",
            "States.Format('{}', States.JsonToString($['order id']))",
            r#"{"order id":{"id":"A-17"}}"#,
            json!(r#"{"id":"A-17"}"#),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, expression, input, output)) in cases.into_iter().enumerate() {
        let machine = create_express(
            &emulator,
            &format!("bracket-argument-{index}"),
            &building(expression),
        )
        .await;
        let answered = emulator
            .ok(
                "StartSyncExecution",
                &json!({ "stateMachineArn": machine, "name": "run", "input": input }),
            )
            .await;
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the run to succeed, got {answered:?}"
        );
        assert_eq!(
            answered
                .get("output")
                .and_then(Value::as_str)
                .map(|text| serde_json::from_str::<Value>(text).expect("a JSON output")),
            Some(output.clone()),
            "case {case:?}: expected the output {output:?}, got {answered:?}"
        );
    }
}

/// A bracket-notation argument naming a member the input does NOT carry selects nothing,
/// which fails the run exactly as the same member in the shorthand would: the argument is
/// read as the path it is rather than passed through as text.
#[tokio::test]
async fn a_bracket_path_argument_naming_no_member_fails_the_run() {
    let emulator = Emulator::new();
    let machine = create_express(
        &emulator,
        "bracket-argument-absent",
        &building("States.Format('{}', $['order id'])"),
    )
    .await;
    let answered = emulator
        .ok(
            "StartSyncExecution",
            &json!({
                "stateMachineArn": machine,
                "name": "run",
                "input": r#"{"other":"value"}"#,
            }),
        )
        .await;
    assert_eq!(
        answered.get("status").and_then(Value::as_str),
        Some("FAILED"),
        "expected a run whose argument names no member to fail, got {answered:?}"
    );
    assert!(
        answered
            .get("error")
            .and_then(Value::as_str)
            .is_some_and(|error| !error.is_empty()),
        "expected the failure to name an error, got {answered:?}"
    );
}
