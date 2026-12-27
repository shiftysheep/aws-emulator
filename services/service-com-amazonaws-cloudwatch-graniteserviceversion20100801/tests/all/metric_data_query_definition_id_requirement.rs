// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a value that is no ID of a metric data query definition.
//!
//! THE RULE: the three operations that name a definition by its id carry one shape for it
//! (`DefinitionId`, `@length 1..64`, `@pattern ^[a-zA-Z0-9-]{1,64}$`,
//! `smithy_query(query="shape",shape="DefinitionId")`), and a value outside it is refused with HTTP
//! 400, the request-validation class in full (`com.amazon.coral.validate#ValidationException` in
//! the body, `ValidationError;Sender` in the legacy report a query-compatible client reads) and ONE
//! sentence naming the member and the expression its values have to match — the same sentence
//! however many of the shape's constraints the value broke, and with nothing of the value the
//! request carried, since the expression is what tells a caller what to send.
//!
//! The rows span what the rule generalises over: WHICH operation named the definition (the read,
//! the delete and the write that saves one), HOW the value misses the shape (a character the
//! expression does not admit, no characters at all, a value one past the longest id, and a value
//! that breaks the characters AND the length at once) and WHERE the length bound falls (64
//! characters accepted, 65 refused) — beside the values the shape ADMITS, which are answered by the
//! operation itself rather than refused: an id of the greatest length, one of the shortest, and the
//! id a create really minted, which round-trips through the reader.

use serde_json::{json, Value};

use crate::harness::{build_router, call, call_in_query_mode, error_message, error_type, ok};

/// The qualified shape id the body names the request-validation class under, and the legacy report
/// a query-compatible client branches on for it.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The header a query-compatible client reads that legacy report from.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The sentence every such refusal states: the member, and the expression the whole value has to
/// match exactly as the model declares it (`DefinitionId`'s `@pattern`,
/// `smithy_query(query="shape",shape="DefinitionId")`).
const ID_MUST_MATCH: &str = r"Id must match ^[a-zA-Z0-9-]{1,64}$";

/// The greatest number of characters an id carries (`DefinitionId`'s `@length`, the same call).
const ID_MAX: usize = 64;

/// The three operations that name a definition by its id, with the request each makes for `id`.
///
/// The WRITE carries the members it requires beside the id, so the id is the only thing a row can
/// be refused for; its path names the id, so two rows never ask for one path.
fn requests_naming(id: &str) -> [(&'static str, Value); 3] {
    [
        ("GetMetricDataQueryDefinition", json!({"Id": id})),
        ("DeleteMetricDataQueryDefinition", json!({"Id": id})),
        (
            "PutMetricDataQueryDefinition",
            json!({
                "Id": id,
                "Path": format!("definition-id/{id}"),
                "Expression": "m1",
                "Type": "SQL",
            }),
        ),
    ]
}

/// An id of `length` characters built from ones the expression admits, so a row past the length
/// bound is past THAT bound alone.
fn id_of(length: usize) -> String {
    "a".repeat(length)
}

#[tokio::test]
async fn an_id_outside_the_shape_is_refused_with_the_one_expression_its_values_must_match() {
    // (case, the id the request names the definition by). Each misses the shape a different way,
    // and the sentence is the same one for all of them.
    let rows: Vec<(&str, String)> = vec![
        // The recorded case: characters the expression does not admit.
        ("an underscore and a dot", "not_a_valid.id".to_string()),
        ("a space between words", "two words".to_string()),
        ("punctuation alone", "!".to_string()),
        ("no characters at all", String::new()),
        // One past the longest id, built from characters the expression DOES admit: the value
        // breaks the length and, with it, the expression — and is told the one requirement.
        ("one character past the longest id", id_of(ID_MAX + 1)),
        (
            "far past the longest id, with characters it does not admit either",
            format!("{}_", id_of(ID_MAX * 2)),
        ),
    ];

    let router = build_router();
    for (case, id) in rows {
        for (operation, request) in requests_naming(&id) {
            let case = format!("{case} on {operation}");
            let (status, headers, body) = call_in_query_mode(&router, operation, &request).await;
            assert_eq!(
                (status, error_type(&body).as_str()),
                (400, VALIDATION_SHAPE_ID),
                "case {case:?}: expected HTTP 400 {VALIDATION_SHAPE_ID}, got {status} with {body}"
            );
            let stated = error_message(&body);
            assert_eq!(
                stated, ID_MUST_MATCH,
                "case {case:?}: expected {ID_MUST_MATCH:?}, got {stated:?}"
            );
            let reported = headers
                .get(QUERY_ERROR_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            assert_eq!(
                reported, VALIDATION_REPORT,
                "case {case:?}: expected the legacy validation report, got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_id_the_shape_admits_is_answered_by_the_operation_itself() {
    // The other side of the bound: a value INSIDE the shape is not refused for its form at all —
    // it is answered by the operation, which for an id no definition is held under is the
    // not-found of the read, the success of the idempotent delete ("This operation is idempotent.
    // If the definition doesn't exist, the operation succeeds without returning an error.",
    // `DeleteMetricDataQueryDefinition`) and, for the write, the definition it saves under that
    // very id.
    let rows: [(&str, String); 3] = [
        ("an id of the greatest length", id_of(ID_MAX)),
        ("an id of one character", "a".to_string()),
        ("letters, digits and hyphens", "Def-42-abc".to_string()),
    ];

    let router = build_router();
    for (case, id) in rows {
        for (operation, request) in requests_naming(&id) {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, &request).await;
            let expected = match operation {
                "GetMetricDataQueryDefinition" => 404,
                _ => 200,
            };
            assert_eq!(
                status, expected,
                "case {case:?}: expected HTTP {expected} for an id the shape admits, got {status} \
                 with {body}"
            );
            if operation == "PutMetricDataQueryDefinition" {
                assert_eq!(
                    body.get("Id").and_then(Value::as_str),
                    Some(id.as_str()),
                    "case {case:?}: expected the definition saved under the id the write named, \
                     got {body}"
                );
            }
        }
    }

    // And the id a create MINTS is such a value: it round-trips through the reader, so the rows
    // above refuse a form rather than every id.
    let created = ok(
        &router,
        "PutMetricDataQueryDefinition",
        &json!({"Path": "definition-id/minted", "Expression": "m1", "Type": "SQL"}),
    )
    .await;
    let minted = created
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a create answers the id it minted, got {created}"))
        .to_string();
    let read = ok(
        &router,
        "GetMetricDataQueryDefinition",
        &json!({"Id": minted.clone()}),
    )
    .await;
    assert_eq!(
        read.get("Id").and_then(Value::as_str),
        Some(minted.as_str()),
        "case \"the id a create minted\": expected the definition to read back, got {read}"
    );
}
