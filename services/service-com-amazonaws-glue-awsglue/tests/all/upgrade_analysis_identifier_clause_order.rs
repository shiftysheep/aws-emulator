// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses about a job-upgrade analysis identifier are stated in when one value
//! breaks more than one of that member's modelled requirements.
//!
//! # The rule
//!
//! Which order one member's clauses run in is not derivable from the constraint classes nor
//! from the shape the member targets: this service states the LENGTH FLOOR of an upgrade
//! analysis's identifier ahead of the expression that identifier has to match, while every
//! other member it refuses states the expression first
//! (`crate::constraint_clause_order`). The member a clause names is what selects the order, so
//! it holds at every operation that carries the member — the three of this surface do — and
//! only the FLOOR moves: a value past the same member's CEILING is still stated as outside the
//! expression first.
//!
//! The rows below differ along what the rule generalises over: which operation carried the
//! value (all three that declare `analysisId`), how the value breaks the member's fixed
//! 39-character length (shorter, longer), and the contrast row where exactly one requirement
//! is broken (a 39-character value outside the expression).

use serde_json::{json, Value};

use crate::wire::{call, constraint_message, emulator};

/// `analysisId`'s modelled expression
/// (`smithy_query(query="operation",operation="StopJobUpgradeAnalysis")`), quoted the way this
/// service publishes an expression: without the anchoring pair that wraps a whole-value
/// expression.
const ANALYSIS_ID_EXPRESSION: &str =
    "ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";

/// The fixed length `analysisId` declares (`@length` min 39, max 39), so a value of any other
/// length breaks one of the two bounds.
const ANALYSIS_ID_LENGTH: usize = 39;

/// Every operation that carries an `analysisId`, with the rest of the request its own input
/// shape requires: each takes the job the analysis belongs to beside it.
const CARRYING_OPERATIONS: [&str; 3] = [
    "StopJobUpgradeAnalysis",
    "GetJobUpgradeAnalysis",
    "StartJobUpgradeAnalysis",
];

/// One request of `operation` carrying `analysis_id`.
fn request(operation: &str, analysis_id: &str) -> Value {
    let mut body = json!({ "jobName": "a-job", "analysisId": analysis_id });
    if operation == "StartJobUpgradeAnalysis" {
        body["upgradeConsent"] = json!("APPROVE");
    }
    body
}

/// The requirement a value below its member's `@length` MINIMUM breaks.
fn at_least(characters: usize) -> String {
    format!("Member must have length greater than or equal to {characters}")
}

/// The requirement a value past its member's `@length` MAXIMUM breaks.
fn at_most(characters: usize) -> String {
    format!("Member must have length less than or equal to {characters}")
}

/// The requirement a value outside its member's `@pattern` breaks.
fn must_match() -> String {
    format!("Member must satisfy regular expression pattern: {ANALYSIS_ID_EXPRESSION}")
}

/// AWS's validation report over `requirements` about `analysisId`, each clause quoting the
/// value the request carried: the count the envelope opens with, then one clause per
/// requirement in the order given.
fn report(value: &str, requirements: &[String]) -> String {
    let clauses: Vec<String> = requirements
        .iter()
        .map(|requirement| {
            format!("Value '{value}' at 'analysisId' failed to satisfy constraint: {requirement}")
        })
        .collect();
    let detected = if clauses.len() == 1 {
        "1 validation error detected".to_string()
    } else {
        format!("{} validation errors detected", clauses.len())
    };
    format!("{detected}: {}", clauses.join("; "))
}

/// RULE: the clauses about an upgrade analysis's identifier state the length FLOOR the value
/// fell under BEFORE the expression it also missed, at every operation that carries the
/// member — while the member's CEILING stays behind that expression.
#[tokio::test]
async fn an_analysis_identifiers_length_clause_is_stated_before_its_expression_clause() {
    let router = emulator();

    // A value one character past the fixed length, every character of which the expression
    // admits in no position, so it breaks the ceiling and the expression at once.
    let too_long = "z".repeat(ANALYSIS_ID_LENGTH + 1);
    // A value of exactly the fixed length that the expression still refuses: the contrast row
    // where only the expression is broken.
    let right_length = "z".repeat(ANALYSIS_ID_LENGTH);

    // (case, the value the request carried, the requirements in the order the report states
    // them)
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "shorter than the fixed length and outside the expression",
            "ja-1234".to_string(),
            vec![at_least(ANALYSIS_ID_LENGTH), must_match()],
        ),
        (
            "empty, so under the floor and outside the expression",
            String::new(),
            vec![at_least(ANALYSIS_ID_LENGTH), must_match()],
        ),
        (
            "longer than the fixed length and outside the expression",
            too_long,
            vec![must_match(), at_most(ANALYSIS_ID_LENGTH)],
        ),
        (
            "of the fixed length and outside the expression alone",
            right_length,
            vec![must_match()],
        ),
    ];

    for (case, value, requirements) in &rows {
        for operation in CARRYING_OPERATIONS {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, &request(operation, value)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            let expected = report(value, requirements);
            assert_eq!(
                constraint_message(&body),
                expected,
                "case {case:?}: expected {expected:?}, got {body}"
            );
        }
    }
}

/// The control: an identifier inside every requirement of the member is not refused for the
/// SHAPE of the value, so the reports above are decisions about the values and not about the
/// calls. A well-formed identifier no analysis was ever minted under is refused for naming no
/// analysis instead, and never with a clause about `analysisId`'s own constraints.
#[tokio::test]
async fn a_well_formed_analysis_identifier_earns_no_constraint_clause() {
    let router = emulator();
    let well_formed = "ja-01234567-89ab-cdef-0123-456789abcdef";
    assert_eq!(
        well_formed.len(),
        ANALYSIS_ID_LENGTH,
        "the control identifier must sit at the fixed length the member declares"
    );
    for operation in CARRYING_OPERATIONS {
        let (_status, body) = call(&router, operation, &request(operation, well_formed)).await;
        let message = constraint_message(&body);
        assert!(
            !message.contains("failed to satisfy constraint"),
            "case {operation:?}: an identifier inside every requirement earns no constraint \
             clause, got {body}"
        );
    }
}
