// SPDX-License-Identifier: CC0-1.0

//! How a `Choice` rule's STRING comparators collate, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.TestState`)
//! through the production `MultiServiceRouter`, so what is asserted is what a signed AWS
//! SDK request observes.
//!
//! The rule under test: the `String*` ordering comparators of a `Choice` rule compare two
//! strings by UTF-16 CODE UNIT. The scalar values of the characters give a DIFFERENT
//! order: a character outside the basic multilingual plane is encoded as a surrogate
//! pair, whose leading unit sits in the surrogate block and therefore below every unit
//! above it, so such a character orders BELOW a single-unit character of a higher scalar
//! value. A rule that collated by scalar value would take the other branch for every
//! supplementary-plane operand.
//!
//! The rows differ along what the rule generalises over: which comparator of the family
//! decides (`StringLessThan`, `StringGreaterThan` and the two `*Equals` forms, plus
//! `StringEquals`), whether the operands are inside or outside the basic multilingual
//! plane, which side the supplementary-plane operand is on, whether the two orders agree
//! or disagree for the pair, and whether one string is a prefix of the other.
//!
//! The second test asserts the same rule where a client sees its CONSEQUENCE: the branch
//! a whole express run takes, and so the `output` a synchronous start answers.
//!
//! The harness (`Emulator`, `create_express`, `document`) is the one
//! `state_machine_lifecycle` and `sync_execution` build; `tests/all/main.rs` picks this
//! file up, so each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{Emulator, ROLE_ARN};
use crate::sync_execution::{create_express, document};

/// The state a row takes when its comparator holds, and the one it takes otherwise.
const WHEN_IT_HOLDS: &str = "Holds";
const WHEN_IT_DOES_NOT: &str = "DoesNot";

/// A character outside the basic multilingual plane (U+1F34E), encoded as the surrogate
/// pair `D83C DF4E`, so its FIRST code unit is below every unit a single-unit character
/// above `U+D7FF` is written with.
const SUPPLEMENTARY: &str = "\u{1F34E}";

/// A single-unit character of a HIGHER scalar value than [`SUPPLEMENTARY`]'s: the
/// fullwidth capital A, `U+FF21`.
const FULLWIDTH_A: &str = "\u{FF21}";

/// One `Choice` state whose single rule tests `$.s` with `comparator` against `operand`.
fn choosing(comparator: &str, operand: &str) -> String {
    let mut rule = serde_json::Map::new();
    rule.insert("Variable".to_string(), json!("$.s"));
    rule.insert(comparator.to_string(), json!(operand));
    rule.insert("Next".to_string(), json!(WHEN_IT_HOLDS));
    json!({
        "Type": "Choice",
        "Choices": [Value::Object(rule)],
        "Default": WHEN_IT_DOES_NOT,
    })
    .to_string()
}

/// RULE: a `String*` comparator of a `Choice` rule orders its operands by UTF-16 code
/// unit, so the branch a rule takes is the one that order decides.
#[tokio::test]
async fn a_string_comparator_collates_by_utf16_code_unit() {
    // (case, the comparator, the string the input carries, the operand, whether the rule
    // holds)
    let rows: [(&str, &str, &str, &str, bool); 14] = [
        (
            // A supplementary-plane character is written with a leading surrogate below
            // the fullwidth A's single unit, so it orders below it — the scalar values
            // say the opposite.
            "a supplementary-plane character below a fullwidth one",
            "StringLessThan",
            SUPPLEMENTARY,
            FULLWIDTH_A,
            true,
        ),
        (
            "the same pair the other way round",
            "StringLessThan",
            FULLWIDTH_A,
            SUPPLEMENTARY,
            false,
        ),
        (
            "the same pair under the greater-than comparator",
            "StringGreaterThan",
            FULLWIDTH_A,
            SUPPLEMENTARY,
            true,
        ),
        (
            "a supplementary-plane character is not greater than a fullwidth one",
            "StringGreaterThan",
            SUPPLEMENTARY,
            FULLWIDTH_A,
            false,
        ),
        (
            "the at-or-before form over the same pair",
            "StringLessThanEquals",
            SUPPLEMENTARY,
            FULLWIDTH_A,
            true,
        ),
        (
            "the at-or-after form over the same pair",
            "StringGreaterThanEquals",
            SUPPLEMENTARY,
            FULLWIDTH_A,
            false,
        ),
        (
            // A private-use character sits above the surrogate block and below the
            // supplementary planes, so the two orders disagree here too.
            "a supplementary-plane character below a private-use one",
            "StringLessThan",
            SUPPLEMENTARY,
            "\u{E000}",
            true,
        ),
        (
            // Two supplementary-plane characters share a leading surrogate here, so the
            // trailing one decides and both orders agree.
            "two characters of the same supplementary plane",
            "StringLessThan",
            SUPPLEMENTARY,
            "\u{1F34F}",
            true,
        ),
        (
            // Different leading surrogates: the units order the characters the same way
            // their scalar values do.
            "two characters of different supplementary planes",
            "StringLessThan",
            SUPPLEMENTARY,
            "\u{20000}",
            true,
        ),
        (
            "two characters inside the basic multilingual plane",
            "StringLessThan",
            "\u{00E9}",
            "\u{65E5}",
            true,
        ),
        ("two ASCII strings", "StringLessThan", "apple", "banana", true),
        (
            "a string that is a prefix of the other",
            "StringLessThan",
            "ab",
            "abc",
            true,
        ),
        (
            "equal strings under the ordering comparator",
            "StringLessThan",
            SUPPLEMENTARY,
            SUPPLEMENTARY,
            false,
        ),
        (
            "equal strings under the equality comparator",
            "StringEquals",
            SUPPLEMENTARY,
            SUPPLEMENTARY,
            true,
        ),
    ];

    let emulator = Emulator::new();
    for (case, comparator, carried, operand, holds) in rows {
        let request = json!({
            "definition": choosing(comparator, operand),
            "input": json!({ "s": carried }).to_string(),
            "roleArn": ROLE_ARN,
        });
        let answered = emulator.ok("TestState", &request).await;
        let expected = match holds {
            true => WHEN_IT_HOLDS,
            false => WHEN_IT_DOES_NOT,
        };
        let actual = answered.get("nextState").and_then(Value::as_str);
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected {comparator} over {carried:?} and {operand:?} to take \
             {expected:?}, got {answered:?}"
        );
    }
}

/// An express workflow whose `Choice` rule sends the run down one of two branches, each
/// putting out the branch it is.
const COLLATING: &str = r#"{
    "StartAt": "Route",
    "States": {
        "Route": {
            "Type": "Choice",
            "Choices": [{ "Variable": "$.s", "StringLessThan": "\uff21", "Next": "Below" }],
            "Default": "NotBelow"
        },
        "Below": { "Type": "Pass", "Result": { "branch": "below" }, "End": true },
        "NotBelow": { "Type": "Pass", "Result": { "branch": "notBelow" }, "End": true }
    }
}"#;

/// RULE, as a whole run observes it: the branch an express execution takes on a `String*`
/// comparison is the one the UTF-16 code units of its operands decide.
#[tokio::test]
async fn a_sync_run_branches_on_the_code_unit_order_of_its_strings() {
    // (case, the string the run's input carries, the branch it must take)
    let rows: [(&str, &str, &str); 4] = [
        (
            // The pair the two collations disagree on, through a whole run.
            "a supplementary-plane character against the fullwidth A",
            SUPPLEMENTARY,
            "below",
        ),
        (
            "the fullwidth A against itself, which is not below it",
            FULLWIDTH_A,
            "notBelow",
        ),
        (
            "a character below the fullwidth A in both collations",
            "A",
            "below",
        ),
        (
            "a character above it in both collations",
            "\u{FFE0}",
            "notBelow",
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, carried, branch)) in rows.iter().enumerate() {
        let machine = create_express(&emulator, &format!("collating-{index}"), COLLATING).await;
        let request = json!({
            "stateMachineArn": machine,
            "name": "run",
            "input": json!({ "s": carried }).to_string(),
        });
        let answered = emulator.ok("StartSyncExecution", &request).await;
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the run to succeed, got {answered:?}"
        );
        assert_eq!(
            document(&answered, "output"),
            Some(json!({ "branch": branch })),
            "case {case:?}: expected the run to take the {branch:?} branch, got {answered:?}"
        );
    }
}
