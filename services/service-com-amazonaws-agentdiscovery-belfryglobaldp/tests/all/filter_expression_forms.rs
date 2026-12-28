// SPDX-License-Identifier: CC0-1.0

//! Which FORMS of a `filters` expression `SearchPublicRecords` admits.
//!
//! The grammar is a choice of exactly two forms
//! (`smithy_query(query="doc", shape="SearchFilterExpression")`: "an object of field →
//! `{operator: value}`, or one `$and`/`$or` key holding an array of such objects"), so a
//! logical operator key holds the WHOLE expression. An expression naming a logical key
//! beside another key is neither form — the conjunction that would read it is defined by
//! nothing — and is answered with the `ValidationException` every other out-of-grammar
//! expression on this surface gets.
//!
//! The rows below span what the rule generalises over: which logical key is named, how
//! many keys sit beside it, whether those are logical keys or field conditions, and
//! whether a key beside the logical one is itself out of grammar. The admitted table
//! holds the two forms themselves, so the rule refuses only what sits outside them.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket.

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::state::ERROR_CODE_INVALID_ARGUMENT;

use crate::public_record_search::{search, searched, seeded_router};

/// The sentence refusing an expression that names a logical operator beside another key:
/// the rule's own words, carrying neither the keys the request happened to name nor the
/// member the expression arrived in.
const MIXED_REFUSAL: &str =
    "$and and $or hold the whole filter expression, so one cannot be named beside another key.";

/// A branch of a logical operator: one single-condition object, the form the grammar
/// admits inside a `$and` / `$or`.
fn branch(field: &str, value: &str) -> Value {
    json!({ field: { "$eq": value } })
}

/// An expression naming a logical operator beside another key is refused, whichever
/// logical key it names, however many keys sit beside it and whether those are logical
/// keys or field conditions.
#[tokio::test]
async fn a_logical_key_beside_another_key_is_refused_as_an_invalid_argument() {
    let cases: Vec<(&str, Value)> = vec![
        (
            "$and and $or in one expression",
            json!({
                "$and": [branch("recordType", "AGENT")],
                "$or": [branch("recordType", "TOOL")],
            }),
        ),
        (
            "$or beside one field condition",
            json!({
                "recordType": { "$eq": "AGENT" },
                "$or": [branch("domain", "bot.example.com")],
            }),
        ),
        (
            "$and beside two field conditions",
            json!({
                "$and": [branch("recordType", "AGENT")],
                "domain": { "$eq": "support.acme.example" },
                "recordVersion": { "$eq": "1.0" },
            }),
        ),
        (
            "$or beside a condition naming identifier's own operator",
            json!({
                "identifier": { "$prefix": "https://" },
                "$or": [branch("recordType", "SKILL")],
            }),
        ),
        (
            "$or beside a field condition naming several operators",
            json!({
                "domain": { "$ne": "gateway.example.org", "$in": ["bot.example.com"] },
                "$or": [branch("recordType", "WEB_BOT")],
            }),
        ),
        (
            "$and over several branches beside a field condition",
            json!({
                "$and": [
                    branch("recordType", "AGENT"),
                    branch("descriptorType", "a2aAgentCard"),
                ],
                "domain": { "$eq": "payments.acme.example" },
            }),
        ),
        (
            "$or beside a field the grammar does not name",
            json!({
                "displayName": { "$eq": "Payments Agent" },
                "$or": [branch("recordType", "AGENT")],
            }),
        ),
        (
            "$or whose own branches are out of grammar, beside a field condition",
            json!({
                "$or": [{ "$and": [branch("recordType", "AGENT")] }],
                "recordType": { "$eq": "AGENT" },
            }),
        ),
    ];

    let router = seeded_router();
    for (case, filters) in cases {
        let (status, response) = search(&router, &json!({ "filters": filters })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert!(
            response["__type"]
                .as_str()
                .is_some_and(|code| code.contains("ValidationException")),
            "case {case:?}: expected a ValidationException, got {response}"
        );
        assert_eq!(
            response["errorCode"].as_str(),
            Some(ERROR_CODE_INVALID_ARGUMENT),
            "case {case:?}: expected the errorCode {ERROR_CODE_INVALID_ARGUMENT}, got {response}"
        );
        assert_eq!(
            response["message"].as_str(),
            Some(MIXED_REFUSAL),
            "case {case:?}: expected the message {MIXED_REFUSAL:?}, got {response}"
        );
    }
}

/// How many times the mixed expression below is sent: the keys of a filter document carry
/// no order of their own, so the same request is sent several times and every answer has
/// to be the same one.
const REPEATS: usize = 25;

/// Which rule refuses an expression never depends on the order its keys happen to be
/// walked in: a mixed expression whose other keys are each out of grammar too is refused
/// by the form rule every time it is sent.
#[tokio::test]
async fn a_mixed_expression_is_refused_by_one_rule_whatever_order_its_keys_carry() {
    let filters = json!({
        "$or": [branch("recordType", "AGENT")],
        "$and": [{ "recordType": { "$eq": "AGENT" }, "domain": { "$eq": "a.example" } }],
        "displayName": { "$eq": "Payments Agent" },
        "recordType": { "$like": "AGENT" },
    });

    let router = seeded_router();
    for attempt in 0..REPEATS {
        let (status, response) = search(&router, &json!({ "filters": filters })).await;
        assert_eq!(
            status, 400,
            "attempt {attempt}: expected 400, got {status}: {response}"
        );
        assert_eq!(
            response["message"].as_str(),
            Some(MIXED_REFUSAL),
            "attempt {attempt}: expected the message {MIXED_REFUSAL:?}, got {response}"
        );
    }
}

/// Each of the two forms the grammar names is admitted and selects the records it names:
/// a logical key holding the whole expression, and an object of field conditions — one
/// field or several, and a field condition naming several operators.
#[tokio::test]
async fn each_documented_form_of_an_expression_is_admitted() {
    let agents = vec![
        "payments.acme.example".to_string(),
        "support.acme.example".to_string(),
    ];
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "one $or key holding the whole expression",
            json!({ "$or": [
                branch("recordType", "GATEWAY"),
                branch("domain", "bot.example.com"),
            ] }),
            vec![
                "gateway.example.org".to_string(),
                "bot.example.com".to_string(),
            ],
        ),
        (
            "one $and key holding the whole expression",
            json!({ "$and": [
                branch("recordType", "AGENT"),
                branch("descriptorType", "a2aAgentCard"),
            ] }),
            agents.clone(),
        ),
        (
            "an object of one field condition",
            json!({ "recordType": { "$eq": "AGENT" } }),
            agents,
        ),
        (
            "an object of two field conditions, which are conjunctive",
            json!({
                "recordType": { "$eq": "AGENT" },
                "domain": { "$eq": "support.acme.example" },
            }),
            vec!["support.acme.example".to_string()],
        ),
        (
            "an object of one field condition naming two operators",
            json!({ "identifier": {
                "$prefix": "https://",
                "$ne": "https://skills.example.net/skill/翻訳",
            } }),
            vec!["https://tools.acme.example/mcp/invoices".to_string()],
        ),
    ];

    let router = seeded_router();
    for (case, filters, expected) in cases {
        let body = json!({ "filters": filters, "maxResults": 100 });
        let reported = searched(case, &router, &body).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}
