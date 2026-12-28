// SPDX-License-Identifier: CC0-1.0

//! The ORDER a two-clause refusal states the clauses about ONE member in, for the two shapes
//! whose recorded refusals state the EXPRESSION clause before the bound clause.
//!
//! The rule, one level above the recorded cases (a `DeleteCodeSigningConfig` whose
//! `CodeSigningConfigArn` was both past its maximum and no configuration ARN, and a
//! `DeleteLayerVersion` / `GetLayerVersionPolicy` whose `LayerName` was past its maximum):
//!
//! > A value that breaks both its member's `@length` maximum and its member's `@pattern`
//! > earns TWO clauses of one `ValidationException` envelope, and their order is the order
//! > this service's validator evaluates the member's SHAPE in. For
//! > `com.amazonaws.lambda#CodeSigningConfigArn` and `com.amazonaws.lambda#LayerNameOrArn`
//! > that order is the EXPRESSION clause first and the bound clause second, and because the
//! > order belongs to the shape it does not change with the operation that refused the
//! > request or with the binding the value arrived in.
//!
//! So the rows reach each shape through EVERY operation of this service that carries it, in
//! every binding the model gives it (a URI label, a request body member), rather than only
//! through the operations a report cited. The control rows send a value that breaks the
//! expression ALONE — inside the maximum — so the second clause is the bound's and not a
//! second rendering of the same fault. The sibling suite
//! `clause_order_travels_with_the_shape` holds the same rule for the shapes stated BOUND
//! first, and `layer_name_published_pattern` holds which expression a layer-name clause
//! quotes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{router_on, zip_file};
use crate::refusal_clause_order_and_grammar::{
    clause, envelope, given_function, grammar, message, text, VALIDATION_EXCEPTION,
};

/// The function the body-bound rows address, created once so a refusal is about the request
/// and not about a missing function.
const FUNCTION: &str = "expression-before-bound";

/// `CodeSigningConfigArn`'s expression as a clause quotes it: the model's own text without
/// the whole-value pair every clause of this service drops
/// (`smithy_query(query="shape",shape="CodeSigningConfigArn")`).
const CODE_SIGNING_CONFIG_ARN_EXPRESSION: &str = r"arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:code-signing-config:csc-[a-z0-9]{17}";

/// That shape's `@length` maximum (`smithy_query(query="shape",shape="CodeSigningConfigArn")`:
/// `@length(min 0, max 200)`).
const CODE_SIGNING_CONFIG_ARN_MAX: usize = 200;

/// `LayerNameOrArn`'s expression as a clause quotes it, for the operations that read the
/// member on the shape it targets
/// (`smithy_query(query="shape",shape="LayerNameOrArn")`).
const LAYER_NAME_EXPRESSION: &str = r"(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})";

/// That shape's `@length` maximum (`smithy_query(query="shape",shape="LayerNameOrArn")`:
/// `@length(min 1, max 2048)`).
const LAYER_NAME_MAX: usize = 2048;

/// The requirement clause a `@length` maximum of `max` states.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// One row: how a failing assertion names it, the request, and the clauses the refusal must
/// state in that order.
struct Row {
    label: String,
    method: &'static str,
    uri: String,
    body: Value,
    clauses: Vec<String>,
}

/// Every operation of this service that carries a `CodeSigningConfigArn`, with the request
/// that puts `arn` in it: the four that take it as a URI label and the write that takes it in
/// a request BODY (`smithy_query(query="digest")`).
fn code_signing_config_arn_requests(arn: &str) -> Vec<(&'static str, &'static str, String, Value)> {
    vec![
        (
            "DeleteCodeSigningConfig",
            "DELETE",
            format!("/2020-04-22/code-signing-configs/{arn}"),
            Value::Null,
        ),
        (
            "GetCodeSigningConfig",
            "GET",
            format!("/2020-04-22/code-signing-configs/{arn}"),
            Value::Null,
        ),
        (
            "UpdateCodeSigningConfig",
            "PUT",
            format!("/2020-04-22/code-signing-configs/{arn}"),
            json!({ "Description": "updated" }),
        ),
        (
            "ListFunctionsByCodeSigningConfig",
            "GET",
            format!("/2020-04-22/code-signing-configs/{arn}/functions"),
            Value::Null,
        ),
        (
            "PutFunctionCodeSigningConfig",
            "PUT",
            format!("/2020-06-30/functions/{FUNCTION}/code-signing-config"),
            json!({ "CodeSigningConfigArn": arn }),
        ),
    ]
}

/// Every operation of this service that carries a `LayerName` on the shape it TARGETS, with
/// the request that puts `name` in it. `ListLayerVersions` is left out on purpose: its own
/// validator reads the member on the other shape the model declares for a layer's name, whose
/// bound is its own (see `layer_name_published_pattern`).
fn layer_name_requests(name: &str) -> Vec<(&'static str, &'static str, String, Value)> {
    vec![
        (
            "GetLayerVersion",
            "GET",
            format!("/2018-10-31/layers/{name}/versions/1"),
            Value::Null,
        ),
        (
            "DeleteLayerVersion",
            "DELETE",
            format!("/2018-10-31/layers/{name}/versions/1"),
            Value::Null,
        ),
        (
            "GetLayerVersionPolicy",
            "GET",
            format!("/2018-10-31/layers/{name}/versions/1/policy"),
            Value::Null,
        ),
        (
            "PublishLayerVersion",
            "POST",
            format!("/2018-10-31/layers/{name}/versions"),
            json!({ "Content": { "ZipFile": zip_file(b"layer") } }),
        ),
        (
            "AddLayerVersionPermission",
            "POST",
            format!("/2018-10-31/layers/{name}/versions/1/policy"),
            json!({
                "StatementId": "grant",
                "Action": "lambda:GetLayerVersion",
                "Principal": "*",
            }),
        ),
        (
            "RemoveLayerVersionPermission",
            "DELETE",
            format!("/2018-10-31/layers/{name}/versions/1/policy/grant"),
            Value::Null,
        ),
    ]
}

/// The rows: each shape past its maximum AND outside its expression through every carrier,
/// and the control value that breaks the expression alone.
fn rows() -> Vec<Row> {
    // An ARN-shaped value of more characters than the maximum allows, which the expression
    // admits in no position either: one value, two broken requirements.
    let long_arn = format!("arn-{}", "q".repeat(CODE_SIGNING_CONFIG_ARN_MAX));
    // The same fault inside the maximum, so only the expression is broken.
    let short_arn = "arn-not-a-code-signing-config".to_string();
    // A layer name of more characters than ITS maximum allows. Every character is one the
    // grammar admits, so what the value breaks is the bounded runs of the expression and the
    // member's own maximum — nothing else.
    let long_name = "z".repeat(LAYER_NAME_MAX + 1);
    // A name far past the maximum, to show the order is not an artefact of one length.
    let longer_name = "y".repeat(LAYER_NAME_MAX * 2);
    // Past the 140-character runs of the expression but INSIDE the member's maximum: the
    // expression alone is broken, so one clause is stated.
    let name_inside_the_maximum = "x".repeat(200);

    let mut rows = Vec::new();
    for (value, requirements) in [
        (
            long_arn.clone(),
            vec![
                grammar(CODE_SIGNING_CONFIG_ARN_EXPRESSION),
                at_most(CODE_SIGNING_CONFIG_ARN_MAX),
            ],
        ),
        (
            short_arn.clone(),
            vec![grammar(CODE_SIGNING_CONFIG_ARN_EXPRESSION)],
        ),
    ] {
        for (operation, method, uri, body) in code_signing_config_arn_requests(&value) {
            rows.push(Row {
                label: format!(
                    "{operation} with a configuration ARN of {} characters",
                    value.chars().count()
                ),
                method,
                uri,
                body,
                clauses: requirements
                    .iter()
                    .map(|requirement| clause(&value, "codeSigningConfigArn", requirement))
                    .collect(),
            });
        }
    }
    for (value, requirements) in [
        (
            long_name.clone(),
            vec![grammar(LAYER_NAME_EXPRESSION), at_most(LAYER_NAME_MAX)],
        ),
        (
            longer_name.clone(),
            vec![grammar(LAYER_NAME_EXPRESSION), at_most(LAYER_NAME_MAX)],
        ),
        (
            name_inside_the_maximum.clone(),
            vec![grammar(LAYER_NAME_EXPRESSION)],
        ),
    ] {
        for (operation, method, uri, body) in layer_name_requests(&value) {
            rows.push(Row {
                label: format!(
                    "{operation} with a layer name of {} characters",
                    value.chars().count()
                ),
                method,
                uri,
                body,
                clauses: requirements
                    .iter()
                    .map(|requirement| clause(&value, "layerName", requirement))
                    .collect(),
            });
        }
    }
    rows
}

/// RULE: for the two shapes above, the clauses about one member are stated with the
/// EXPRESSION clause before the bound clause — whichever operation refused the request and
/// whichever binding the value arrived in — and a value that breaks the expression alone is
/// stated in one clause.
#[tokio::test]
async fn the_expression_clause_is_stated_before_the_bound_clause() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router: MultiServiceRouter = router_on(&engine);
    given_function(&engine, &router, FUNCTION).await;

    for row in rows() {
        let payload = match row.body.is_null() {
            true => Vec::new(),
            false => serde_json::to_vec(&row.body).expect("the test request body must serialize"),
        };
        let answer = crate::function_lifecycle::send(
            &router,
            row.method,
            &row.uri,
            "application/json",
            payload,
            &[],
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {:?}: expected 400 {VALIDATION_EXCEPTION}, got {} {}",
            row.label,
            answer.status,
            text(&answer)
        );
        let expected = envelope(&row.clauses);
        let reported = message(&answer);
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?}, got {reported:?}",
            row.label
        );
    }
}
