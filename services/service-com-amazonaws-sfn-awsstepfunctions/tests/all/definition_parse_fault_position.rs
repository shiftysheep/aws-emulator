// SPDX-License-Identifier: CC0-1.0

//! Where a refused state machine `definition` is reported to have stopped parsing.
//!
//! `json_parse_diagnostics` owns WHAT the diagnostic says for each fault class; this
//! suite owns the POSITION it says it at, under one rule:
//!
//! > a diagnostic that NAMES the unquoted word the parse stopped on is located at the
//! > line and column that word BEGINS at — in the `location` member and in the clause
//! > the message itself carries — because the position a reader needs is the position
//! > of what the sentence names, not the one a parser's cursor stopped at after
//! > reading it.
//!
//! The rows differ along where the word sits (the first column of the document, inside
//! a state, after a character written outside ASCII — a column counts BYTES — on a
//! later line, and at the very end of a document that ran out of input) and along the
//! word itself, with each expected position written out rather than read back off the
//! service.
//!
//! The reading is asserted through the service's own constructors and through
//! `ValidateStateMachineDefinition`, which reports the same parse as a diagnostic of
//! its own; `tests/all/main.rs` picks this file up.

use serde_json::{json, Value};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    json_parse_definition_diagnostic, json_parse_definition_location,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::Emulator;
use service_com_amazonaws_sfn_awsstepfunctions::state::VALIDATION_RESULT_FAIL;

/// The token classes a JSON value may begin with, as the diagnostic lists them.
///
/// Spelled literally here rather than read off the service, so the suite fails if the
/// list is reworded.
const VALUE_CLASSES: &str = "JSON String, Number, Array, Object or token 'null', 'true' or 'false'";

/// Every row: what the fault is, the document carrying it, the word the diagnostic
/// names, and the line and column that word begins at.
fn rows() -> Vec<(&'static str, &'static str, &'static str, usize, usize)> {
    vec![
        // A document that is nothing but the word: it begins at the first column.
        ("a word on its own", "tru", "tru", 1, 1),
        // The word is the value of the first member, five characters in.
        ("a literal spelled short", r#"{"a":tru}"#, "tru", 1, 6),
        (
            // A column counts BYTES from the start of its line, which is the convention
            // the parser reports in, so the two-byte name before it moves the word two
            // columns and not one.
            "a word after a name written outside ASCII",
            r#"{"ü":tru}"#,
            "tru",
            1,
            7,
        ),
        (
            "a word on the second line of the document",
            "{\n\"a\":tru,\n\"b\":1}",
            "tru",
            2,
            5,
        ),
        (
            "a word deep inside a definition",
            r#"{"StartAt":"A","States":{"A":{"Type":"Pass","End":tru}}}"#,
            "tru",
            1,
            51,
        ),
        (
            "a word a template left unsubstituted",
            r#"{"StartAt":"A","States":{"A":$state}}"#,
            "$state",
            1,
            30,
        ),
        (
            // The document ran out INSIDE the word, which this service reports as the
            // token it is: the position is still where that token begins.
            "a document that stops part-way through a literal",
            r#"{"StartAt":"A","States":{"A":{"Type":"Pass","End":tru"#,
            "tru",
            1,
            51,
        ),
    ]
}

/// The parse that refuses `document`, or a panic when it parses.
fn refusal(case: &str, document: &str) -> serde_json::Error {
    serde_json::from_str::<Value>(document)
        .expect_err(&format!("case {case:?}: the document must not parse"))
}

/// The diagnostic names the word and is located at the column that word begins at, in
/// the `location` clause and in the message alike.
#[test]
fn a_named_token_is_located_where_that_token_begins() {
    for (case, document, token, line, column) in rows() {
        let why = refusal(case, document);
        let clause = format!("line: {line}, column: {column}]");
        let location = json_parse_definition_location(document, &why);
        assert!(
            location.ends_with(&clause),
            "case {case:?}: expected a location ending {clause:?}, got {location:?}"
        );
        let diagnostic = json_parse_definition_diagnostic(document, &why);
        let sentence = format!("Unrecognized token '{token}': was expecting ({VALUE_CLASSES})");
        assert!(
            diagnostic.starts_with(&sentence),
            "case {case:?}: expected the diagnostic to open {sentence:?}, got {diagnostic:?}"
        );
        assert!(
            diagnostic.ends_with(&clause),
            "case {case:?}: expected the diagnostic to end {clause:?}, got {diagnostic:?}"
        );
    }
}

/// `ValidateStateMachineDefinition` reports that same position for the same document:
/// the walk that validates a definition and the refusal that rejects one read ONE
/// construction of where a document stopped parsing.
#[tokio::test]
async fn the_validation_reports_the_position_the_parse_names() {
    let emulator = Emulator::new();

    for (case, document, token, line, column) in rows() {
        let reported = validate(&emulator, case, &json!({ "definition": document })).await;
        assert_eq!(
            result_of(&reported),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected a FAIL result, got {reported:?}"
        );
        let clause = format!("line: {line}, column: {column}]");
        let found: Vec<(String, String)> = diagnostics(&reported)
            .iter()
            .map(|diagnostic| {
                let member = |name: &str| {
                    diagnostic
                        .get(name)
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>")
                        .to_string()
                };
                (member("location"), member("message"))
            })
            .collect();
        assert!(
            found.iter().any(|(location, message)| location
                .ends_with(&clause)
                && message.contains(&format!("Unrecognized token '{token}'"))
                && message.ends_with(&clause)),
            "case {case:?}: expected a diagnostic naming {token:?} at {clause:?}, got {found:?}"
        );
    }
}
