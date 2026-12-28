// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH requirement the READ of one layer version refuses a `LayerName`
//! for.
//!
//! The RULE pinned here: a constraint refusal states the requirement the refused member's OWN
//! shape declares. `GetLayerVersion`'s `LayerName` label targets `LayerNameOrArn`
//! (`smithy_query(query="operation", operation="GetLayerVersion")` and
//! `smithy_query(query="shape", shape="LayerNameOrArn")`: `@length(min 1, max 2048)` with an
//! alternation that splices the 140-character bound into both of its branches), so a bare name
//! longer than 140 characters is INSIDE that member's length bound and OUTSIDE its expression:
//! the refusal is the grammar clause over the model's own text, not a 140-character length
//! clause, and a name past 2048 characters breaks the length bound as well and earns a second
//! clause for it.
//!
//! The rows span what the rule generalises over: WHERE the value falls against each published
//! bound of the member (at the 140-character runs of its expression, one character past them,
//! far past them, at the member's own 2048-character maximum and one character past that), WHICH
//! branch of the alternation the value is written in (a bare name and a layer ARN whose name
//! segment overruns the runs) and WHAT ELSE makes a value inadmissible (a character the runs
//! admit in no position), with the admitted side — a name AT the 140-character bound and a
//! one-character name — read back to show it is not refused for the member at all.
//!
//! The sibling suites hold the rest of the rule: `layer_name_published_pattern` holds which
//! expression each layer operation's clause quotes, and `expression_clause_precedes_the_bound_clause`
//! the ORDER a two-clause refusal of this member states its clauses in.

use std::sync::Arc;

use serde_json::Value;

use crate::function_lifecycle::{json_call, router_on, Answer, ACCOUNT, REGION};
use crate::refusal_clause_order_and_grammar::{
    clause, envelope, grammar, message, text, VALIDATION_EXCEPTION,
};

/// `LayerNameOrArn`'s expression as a clause quotes it: the model's own text without the
/// whole-value `^`/`$` pair every clause of this service drops
/// (`smithy_query(query="shape", shape="LayerNameOrArn")`).
const LAYER_NAME_EXPRESSION: &str = r"(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})";

/// The member's own `@length` maximum (`smithy_query(query="shape", shape="LayerNameOrArn")`:
/// `@length(min 1, max 2048)`).
const LAYER_NAME_MAX: usize = 2048;

/// How many characters each branch of that expression admits in its name run
/// (`[a-zA-Z0-9-_]{1,140}`), which is the bound a name past it falls outside.
const NAME_RUN: usize = 140;

/// The requirement a `@length` maximum of `max` states.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// `GetLayerVersion` on a layer name, with the label percent-encoded where it carries a
/// character a URI path cannot: `GET /2018-10-31/layers/{LayerName}/versions/{VersionNumber}`.
async fn read_version(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> Answer {
    let uri = format!(
        "/2018-10-31/layers/{}/versions/1",
        name.replace(':', "%3A")
    );
    json_call(router, "GET", &uri, &Value::Null).await
}

/// One refused name: how a failing assertion names the case, the value, and the requirements
/// the refusal must state for it in that order.
struct Row {
    case: String,
    name: String,
    requirements: Vec<String>,
}

fn rows() -> Vec<Row> {
    let grammar_clause = grammar(LAYER_NAME_EXPRESSION);
    vec![
        Row {
            case: "a bare name one character past the expression's name run".to_string(),
            name: "z".repeat(NAME_RUN + 1),
            requirements: vec![grammar_clause.clone()],
        },
        Row {
            case: "a bare name far past that run".to_string(),
            name: "z".repeat(2_000),
            requirements: vec![grammar_clause.clone()],
        },
        Row {
            case: "a bare name at the member's own maximum".to_string(),
            name: "z".repeat(LAYER_NAME_MAX),
            requirements: vec![grammar_clause.clone()],
        },
        Row {
            case: "a bare name one character past the member's own maximum".to_string(),
            name: "z".repeat(LAYER_NAME_MAX + 1),
            requirements: vec![grammar_clause.clone(), at_most(LAYER_NAME_MAX)],
        },
        Row {
            case: "a layer ARN whose name segment passes that run".to_string(),
            name: format!(
                "arn:aws:lambda:{REGION}:{ACCOUNT}:layer:{}",
                "y".repeat(NAME_RUN + 1)
            ),
            requirements: vec![grammar_clause.clone()],
        },
        Row {
            case: "a short name carrying a character the run admits nowhere".to_string(),
            name: "shared.helpers".to_string(),
            requirements: vec![grammar_clause],
        },
    ]
}

/// RULE: the read of one layer version refuses a `LayerName` for the requirement its own
/// member declares — the grammar of `LayerNameOrArn` for a name its runs do not admit, however
/// long it is, with that member's 2048-character maximum stated beside it only for a value past
/// THAT bound.
#[tokio::test]
async fn the_read_refuses_a_layer_name_for_the_requirement_its_member_declares() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in rows() {
        let answered = read_version(&router, &row.name).await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {:?}: expected 400 {VALIDATION_EXCEPTION}, got {} {}",
            row.case,
            answered.status,
            text(&answered)
        );
        let expected = envelope(
            &row.requirements
                .iter()
                .map(|requirement| clause(&row.name, "layerName", requirement))
                .collect::<Vec<_>>(),
        );
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {:?}: expected the refusal {expected:?}, got {stated:?}",
            row.case
        );
    }
}

/// RULE, the admitted side: a name the member's expression does admit is not refused for the
/// member at all — the read answers for the layer it addresses, which no publish has created
/// here, so it is the modelled 404 and no validation clause about `layerName`.
#[tokio::test]
async fn a_layer_name_the_member_admits_is_read_rather_than_refused() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (case, name) in [
        ("a bare name at the expression's name run", "z".repeat(NAME_RUN)),
        ("a bare name of one character", "z".to_string()),
        (
            "a layer ARN of this Region",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:layer:shared-helpers"),
        ),
    ] {
        let answered = read_version(&router, &name).await;
        assert_eq!(
            answered.status,
            404,
            "case {case:?}: expected the addressed layer to be reported absent, got {} {}",
            answered.status,
            text(&answered)
        );
        assert!(
            !message(&answered).contains("layerName"),
            "case {case:?}: an admitted name must earn no clause about the member, got {}",
            message(&answered)
        );
    }
}
