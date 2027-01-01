// SPDX-License-Identifier: CC0-1.0

//! The FORM a document this service reports is written in, driven over this service's own
//! wire protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.TestState`)
//! through the production `MultiServiceRouter`, so what is asserted is the text a signed
//! AWS SDK request observes.
//!
//! The rules under test, each about a document the state BUILT rather than one it was
//! given (a document given as text is reported in those bytes, which
//! `test_state_reported_detail` covers):
//!
//! 1. a FIGURE is written in the form the service writes a number in: a double whose
//!    magnitude leaves the plain decimal band — below a thousandth, or a ten-millionth
//!    and up — in scientific notation with one digit in front of the point, at least one
//!    behind it and an upper-case exponent mark (`1.0E-6`), one inside that band as a
//!    plain decimal carrying at least one fractional digit (`100.0`), and a whole number
//!    with the digits it holds, a signed zero being the zero it denotes;
//! 2. a payload template places the members it RESOLVES after the ones it writes as
//!    literals, each group in the order the template writes it;
//! 3. `States.ArrayUnique` answers the distinct elements in the order the set behind it is
//!    walked, which is not the order the array wrote them in.
//!
//! Every rule is asserted on the TEXT of the reported documents and never on a parse of
//! them, because the rules are about which bytes those documents carry.
//!
//! The harness (`Emulator`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs`
//! picks this file up, so it is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{Emulator, ROLE_ARN};

/// `TestState`'s request body at the level that reports the data flow.
fn traced(definition: &str, input: &str) -> Value {
    json!({
        "definition": definition,
        "input": input,
        "roleArn": ROLE_ARN,
        "inspectionLevel": "TRACE",
    })
}

/// The TEXT the response's `output` carries, which is the document the state put out.
fn output(case: &str, answered: &Value) -> String {
    answered
        .get("output")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an output in {answered:?}"))
        .to_string()
}

/// The TEXT one `inspectionData` stage carries.
fn stage(case: &str, answered: &Value, member: &str) -> String {
    answered
        .get("inspectionData")
        .and_then(|data| data.get(member))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected inspectionData.{member} in {answered:?}"))
        .to_string()
}

/// RULE 1: a figure a reported document carries is written in the form the service writes
/// a number in.
///
/// Each row hands the state one figure through the execution input and has it select that
/// figure into a document it BUILDS, so what is asserted is the figure as the service
/// writes it rather than the bytes the caller sent. The rows differ along what the rule
/// generalises over: the magnitude (inside the plain band, at each of its edges, past each
/// of them, far outside), the sign, whether the figure is whole or fractional, how many
/// significant digits the double needs, and whether the zero carries a sign.
#[tokio::test]
async fn a_figure_is_written_in_the_form_the_service_writes_a_number_in() {
    // (case, the figure as the caller writes it, the text the reported document carries)
    let rows: [(&str, &str, &str); 14] = [
        ("a whole number", "42", "42"),
        ("a negative whole number", "-42", "-42"),
        ("a signed zero", "-0", "0"),
        ("a zero written as a decimal", "0.0", "0.0"),
        ("a whole figure written as a decimal", "100.0", "100.0"),
        ("a fraction", "1.5", "1.5"),
        ("a figure written with an exponent", "1e2", "100.0"),
        ("the smallest plain magnitude", "0.001", "0.001"),
        ("just below the plain band", "0.000999", "9.99E-4"),
        ("a millionth", "1e-6", "1.0E-6"),
        ("a negative millionth", "-1e-6", "-1.0E-6"),
        ("the first magnitude past the plain band", "10000000.0", "1.0E7"),
        ("far past it", "1.2345e30", "1.2345E30"),
        (
            "a figure needing every significant digit",
            "0.30000000000000004",
            "0.30000000000000004",
        ),
    ];

    // The state SELECTS the figure into a document of its own, so the document reported
    // is one the state built rather than the caller's own bytes.
    const DEFINITION: &str =
        r#"{"Type":"Pass","Parameters":{"figure.$":"$.given"},"End":true}"#;

    let emulator = Emulator::new();
    for (case, given, written) in rows {
        let answered = emulator
            .ok("TestState", &traced(DEFINITION, &format!("{{\"given\":{given}}}")))
            .await;
        let expected = format!("{{\"figure\":{written}}}");
        let actual = output(case, &answered);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {given} to be reported as {expected:?}, got {actual:?}"
        );
        // Every stage that carries a document the state built carries the same form.
        let stage = stage(case, &answered, "afterParameters");
        assert_eq!(
            stage, expected,
            "case {case:?}: expected afterParameters {expected:?}, got {stage:?}"
        );
    }
}

/// RULE 1, over a document the state SELECTS whole rather than one member of: a figure is
/// written the same way wherever the document it sits in came from, nested members and
/// array elements included.
#[tokio::test]
async fn a_selected_document_carries_its_figures_in_that_same_form() {
    const DEFINITION: &str = r#"{"Type":"Pass","InputPath":"$.detail","End":true}"#;

    let emulator = Emulator::new();
    let answered = emulator
        .ok(
            "TestState",
            &traced(
                DEFINITION,
                r#"{"detail":{"b":-0,"c":[100.0,1.5,1e-6],"d":{"e":1e9}}}"#,
            ),
        )
        .await;
    let expected = r#"{"b":0,"c":[100.0,1.5,1.0E-6],"d":{"e":1.0E9}}"#;
    for member in ["afterInputPath", "afterResultPath"] {
        let actual = stage("a selected document", &answered, member);
        assert_eq!(
            actual, expected,
            "expected inspectionData.{member} {expected:?}, got {actual:?}"
        );
    }
    let actual = output("a selected document", &answered);
    assert_eq!(actual, expected, "expected the output {expected:?}, got {actual:?}");
}

/// RULE 2: a payload template places the members it RESOLVES after the ones it writes as
/// literals, each group in the order the template writes it.
///
/// The rows differ along what the rule generalises over: where the resolved members sit
/// among the literal ones (first, last, between two of them), how many of each there are,
/// what resolves them (a path, an intrinsic function), and whether the object is the
/// template's own or one nested inside it.
#[tokio::test]
async fn a_template_places_the_members_it_resolves_after_its_literal_ones() {
    // (case, the Parameters template, the document it builds)
    let rows: [(&str, &str, &str); 6] = [
        (
            "a resolved member written first",
            r#"{"x.$":"$.n","lit":"text"}"#,
            r#"{"lit":"text","x":1}"#,
        ),
        (
            "a resolved member written last",
            r#"{"lit":"text","x.$":"$.n"}"#,
            r#"{"lit":"text","x":1}"#,
        ),
        (
            "two resolved members around a literal one",
            r#"{"x.$":"$.n","lit":"text","y.$":"$.n"}"#,
            r#"{"lit":"text","x":1,"y":1}"#,
        ),
        (
            "a template of resolved members only, which keeps its own order",
            r#"{"b.$":"$.n","a.$":"$.n"}"#,
            r#"{"b":1,"a":1}"#,
        ),
        (
            "a template of literal members only, which keeps its own order",
            r#"{"b":2,"a":1}"#,
            r#"{"b":2,"a":1}"#,
        ),
        (
            "a nested object, which follows the same rule",
            r#"{"outer":{"i.$":"States.ArrayLength($.list)","lit":"text"},"first":1}"#,
            r#"{"outer":{"lit":"text","i":2},"first":1}"#,
        ),
    ];

    let emulator = Emulator::new();
    for (case, template, built) in rows {
        let definition = format!(r#"{{"Type":"Pass","Parameters":{template},"End":true}}"#);
        let answered = emulator
            .ok("TestState", &traced(&definition, r#"{"n":1,"list":[7,8]}"#))
            .await;
        let actual = output(case, &answered);
        assert_eq!(
            actual, built,
            "case {case:?}: expected the template {template} to build {built:?}, got {actual:?}"
        );
    }
}

/// RULE 3: `States.ArrayUnique` answers the distinct elements in the order the set behind
/// it is walked.
///
/// The rows differ along what the rule generalises over: the element types (whole
/// numbers, a double, strings), whether the array wrote them in the order the set walks
/// them, whether any element repeats, and how many elements there are.
#[tokio::test]
async fn array_unique_answers_its_elements_in_the_order_the_set_is_walked() {
    // (case, the array the input carries, the array the answer carries)
    let rows: [(&str, &str, &str); 5] = [
        (
            "whole numbers written out of order, one of them twice",
            "[3,1,2,3]",
            "[1,2,3]",
        ),
        (
            "whole numbers already in the order the set is walked",
            "[1,2,3]",
            "[1,2,3]",
        ),
        (
            // A double is keyed by its bits rather than by its figure, so it sits in the
            // first bucket of the table and comes out in front of the whole number it
            // denotes.
            "a figure written as a double and as a whole number",
            "[1,1.0,\"1\",true]",
            "[1.0,1,\"1\",true]",
        ),
        ("no element at all", "[]", "[]"),
        ("one element", "[\"only\"]", "[\"only\"]"),
    ];

    const DEFINITION: &str =
        r#"{"Type":"Pass","Parameters":{"u.$":"States.ArrayUnique($.a)"},"End":true}"#;

    let emulator = Emulator::new();
    for (case, items, unique) in rows {
        let answered = emulator
            .ok("TestState", &traced(DEFINITION, &format!("{{\"a\":{items}}}")))
            .await;
        let expected = format!("{{\"u\":{unique}}}");
        let actual = output(case, &answered);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the elements of {items} to be answered {expected:?}, got \
             {actual:?}"
        );
    }
}
