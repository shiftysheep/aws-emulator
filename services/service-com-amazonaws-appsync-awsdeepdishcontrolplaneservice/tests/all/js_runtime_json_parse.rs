// SPDX-License-Identifier: CC0-1.0

//! What this runtime's `JSON.parse` answers for the text it is handed, driven both through a
//! live resolver on the address an API publishes and through `EvaluateCode`.
//!
//! The rule these cases assert, one level above the recorded argument it came from:
//!
//! > The APPSYNC_JS runtime's `JSON.parse` is TOTAL: text that frames a JSON document is read
//! > as that document, exactly as the language reads it, and text that frames none is read as
//! > the empty string instead of raising. So a handler that parses a value it was handed goes
//! > on with what the parse answered — the field resolves and the response reports no error for
//! > it — whatever text arrived.
//!
//! Why it is the runtime's rule rather than the engine's: AppSync's documented JS subset
//! forbids `try`/`catch` (which `CreateResolver` refuses, `crate::code_rules`), so resolver code
//! cannot guard the call at all; a parse that raised would end every field whose argument is not
//! a document, and the error-free path such code is written against would be unreachable.
//!
//! The rows span what the rule generalises over: the KIND of document the text frames (object,
//! array, string, number, boolean, the null document), the whitespace around it, and the FORM
//! the unreadable text takes (a bare word with trailing text, nothing at all, whitespace alone,
//! a truncated document, a quoting the grammar does not admit, a trailing comma, and the
//! identifiers the grammar has no literal for). Both entry points of the one runtime are driven,
//! because a resolver and an `EvaluateCode` call run the same sandbox
//! (`ops::evaluate_code::appsync_js`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, try_post_answer, GRAPHQL_PATH,
};

/// The `runtime` the resolver of this suite names. Source: `AppSyncRuntime`'s own values
/// (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The local data source the resolver resolves against: `NONE` is "There is no data source",
/// so the request half's own payload is the result.
const DATA_SOURCE: &str = "local";

/// The field the parse is read under, and the argument the text arrives in.
const LABEL_FIELD: &str = "label";
const DOCUMENT_ARGUMENT: &str = "doc";

/// The schema an API of this suite serves: one field taking the text to parse.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Query {\n  label(doc: String): String\n}\n";

/// The resolver attached to that field: it parses the argument it was handed and answers what
/// the parse came to — the TYPE of the value beside the value itself, so a text read as a
/// document and one read as the empty string are told apart by the answer.
const RESOLVER: &str = "export function request(ctx) { return {payload: null}; }\n\
                        export function response(ctx) {\n\
                        \u{20}   const parsed = JSON.parse(ctx.args.doc);\n\
                        \u{20}   return JSON.stringify({ kind: typeof parsed, value: parsed });\n\
                        }\n";

/// One row: the text handed to the parse, and what the parse answered about it.
struct Row {
    case: &'static str,
    document: &'static str,
    /// The `typeof` of the value the parse answered.
    kind: &'static str,
    /// The value itself, as the answer carries it.
    value: Value,
}

/// The rows: every text that FRAMES a document, read as that document, beside every form of
/// text that frames none, read as the empty string.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an object",
            document: r#"{"label": "kite"}"#,
            kind: "object",
            value: json!({"label": "kite"}),
        },
        Row {
            case: "a nested object with whitespace around it",
            document: "  { \"a\": { \"b\": [1, 2] } }\n",
            kind: "object",
            value: json!({"a": {"b": [1, 2]}}),
        },
        Row {
            case: "an array",
            document: "[1, \"two\", null]",
            kind: "object",
            value: json!([1, "two", null]),
        },
        Row {
            case: "a string",
            document: "\"kite\"",
            kind: "string",
            value: json!("kite"),
        },
        Row {
            case: "a number",
            document: "42",
            kind: "number",
            value: json!(42),
        },
        Row {
            case: "a boolean",
            document: "true",
            kind: "boolean",
            value: json!(true),
        },
        Row {
            // The null document's own type is what the language reports for it.
            case: "the null document",
            document: "null",
            kind: "object",
            value: Value::Null,
        },
        Row {
            case: "a bare word with text after it",
            document: "kite, not a document",
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "no text at all",
            document: "",
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "whitespace alone",
            document: "   \n  ",
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "a truncated object",
            document: r#"{"label":"#,
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "a quoting the grammar does not admit",
            document: "'kite'",
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "a trailing comma",
            document: r#"{"a": 1,}"#,
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "an identifier the grammar has no literal for",
            document: "undefined",
            kind: "string",
            value: json!(""),
        },
        Row {
            case: "the number the grammar has no literal for",
            document: "NaN",
            kind: "string",
            value: json!(""),
        },
    ]
}

/// What the resolver answers for one row: the JSON text its `JSON.stringify` wrote.
fn answered_for(row: &Row) -> String {
    json!({"kind": row.kind, "value": row.value}).to_string()
}

/// RULE (see the module docs): every text resolves the field — the document it frames when it
/// frames one, the empty string when it frames none — and the response carries no error.
#[tokio::test]
async fn a_resolver_parsing_its_argument_is_answered_for_every_text() {
    let router = emulator();
    let api = create_api(&router, "json-parse").await;

    for row in rows() {
        let case = row.case;
        let (status, answered) = post(
            case,
            &api,
            &json!({
                "query": format!(
                    "query Parse($d: String) {{ {LABEL_FIELD}({DOCUMENT_ARGUMENT}: $d) }}"
                ),
                "variables": {"d": row.document},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published endpoint answers 200, got {status} and {answered}"
        );
        // The field RESOLVED: a parse that raised would null the field and report an error
        // beside it, which is exactly what code written for this runtime cannot catch.
        assert_eq!(
            answered["errors"].as_array().cloned().unwrap_or_default(),
            Vec::<Value>::new(),
            "case {case:?}: expected no error at all, got {answered}"
        );
        let expected = answered_for(&row);
        assert_eq!(
            answered["data"][LABEL_FIELD],
            json!(expected),
            "case {case:?}: expected {expected:?} under data.{LABEL_FIELD}, got {answered}"
        );
    }
}

/// RULE (the same runtime, reached through `EvaluateCode`): the parse answers the same value
/// for the same text, and the evaluation reports no error.
#[tokio::test]
async fn an_evaluated_mapping_parsing_its_argument_is_answered_for_every_text() {
    use crate::error_contract::{call, router};

    let router = router();
    let code = "export function request(ctx) {\n\
                \u{20}   const parsed = JSON.parse(ctx.args.doc);\n\
                \u{20}   return JSON.stringify({ kind: typeof parsed, value: parsed });\n\
                }\n\
                export function response(ctx) { return ctx.result }\n";
    for row in rows() {
        let case = row.case;
        let context = json!({"arguments": {"doc": row.document}}).to_string();
        let answer = call(
            &router,
            "POST",
            "/v1/dataplane-evaluatecode",
            Some(json!({
                "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
                "code": code,
                "context": context,
                "function": "request",
            })),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: EvaluateCode answers 200, got {} and {}",
            answer.status, answer.body
        );
        assert!(
            answer.body["error"].is_null(),
            "case {case:?}: expected no error member at all, got {}",
            answer.body
        );
        // `evaluationResult` is the JSON of what the function returned, which here is the
        // TEXT its `JSON.stringify` wrote — so the result is that text as a JSON string.
        let expected = json!(answered_for(&row)).to_string();
        assert_eq!(
            answer.body["evaluationResult"].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the evaluation to come to {expected:?}, got {}",
            answer.body
        );
    }
}

/// Create one API with an API key, [`SCHEMA`], a `NONE` data source and [`RESOLVER`] on the
/// field the rows select, and read the address its GraphQL endpoint is served on.
async fn create_api(router: &MultiServiceRouter, name: &str) -> ParseApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": format!("json-parse-{name}"),
            "authenticationType": "API_KEY",
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
    assert!(
        graphql.starts_with(&format!("{LOOPBACK_HOST}:")),
        "uris.GRAPHQL must be published on an address this emulator serves, got {graphql:?}"
    );
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let (status, attached) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": LABEL_FIELD,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "code": RESOLVER,
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for Query.{LABEL_FIELD} must answer 200, got {attached}"
    );
    ParseApi {
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// One created GraphQL API: the address its GraphQL endpoint is served on, and a live key.
struct ParseApi {
    graphql: String,
    api_key: String,
}

/// POST one document to the API's published endpoint, presenting the API's own key.
async fn post(case: &str, api: &ParseApi, body: &Value) -> (u16, Value) {
    let fields: Vec<(&str, &str)> = vec![("x-api-key", api.api_key.as_str())];
    let (status, _fields, document) =
        try_post_answer(case, &api.graphql, GRAPHQL_PATH, "POST", body, &fields)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the published GraphQL endpoint {:?} must answer this request",
                    api.graphql
                )
            });
    (status, document)
}
