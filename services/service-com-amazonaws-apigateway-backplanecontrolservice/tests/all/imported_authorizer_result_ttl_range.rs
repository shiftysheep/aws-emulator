// SPDX-License-Identifier: CC0-1.0

//! What an imported definition whose authorizer declares a result TTL OUTSIDE the member's
//! window does to the import.
//!
//! THE RULE UNDER TEST:
//!
//! > A value an imported document states outside a member's own published range refuses the
//! > WHOLE import — no API is created and no record of the document is stored — and the refusal
//! > lists every error the document earned under `Errors found during import:`, one per line:
//! > the authorizer that could not be created, with the sentence that member is refused with
//! > wherever it is written, and every method that would have been put naming the scheme whose
//! > authorizer the import refused.
//!
//! `Authorizer$authorizerResultTtlInSeconds` publishes that window itself — "if this field is
//! not set, the default value is 300", "if it equals 0, authorization caching is disabled" and
//! "the maximum value is 3600, or 1 hour" — so the bound is the member's, and
//! `CreateAuthorizer` refuses a value outside it with the same sentence.
//!
//! The rows span what the rule generalises over: both documented bounds and the value one past
//! each of them (0 and 3600 import, -1 and 3601 refuse), the two operations that read a
//! definition (`ImportRestApi`, which creates an API, and `PutRestApi`, which restates one over
//! an API that exists), and — for a refused document — that the method the scheme guards is
//! named beside the authorizer and that nothing of the document is left behind.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, resource_paths, string_member, Gateway};

/// The scheme the document declares its authorizer under, which the refusal names.
const SCHEME: &str = "gate";

/// The method the document guards with that scheme, and the path it sits on — both named by
/// the refusal's second line.
const VERB: &str = "GET";
const PATH: &str = "/pets";

/// The window the member publishes, and the value one past each end of it.
const MIN_TTL: i64 = 0;
const MAX_TTL: i64 = 3600;

/// The sentence the member is refused with wherever it is written, which is what the first
/// line of the import's own refusal carries.
fn ttl_out_of_range() -> String {
    format!(
        "Authorizer result TTL outside allowable range. TTL must be between {MIN_TTL} and \
         {MAX_TTL} seconds."
    )
}

/// The refusal an import that earned `errors` answers: API Gateway's fixed lead and one line
/// per error, each on its own tab-indented line.
fn errors_refusal(errors: &[String]) -> String {
    let mut message = String::from("Errors found during import:");
    for error in errors {
        message.push_str("\n\t");
        message.push_str(error);
    }
    message
}

/// An OpenAPI 3 document declaring one `REQUEST` authorizer with `ttl` as its result TTL, and
/// one method guarded by it.
fn definition(name: &str, ttl: i64) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": name, "version": "1.0" },
        "paths": {
            PATH: {
                "get": {
                    "security": [{ SCHEME: [] }],
                    "x-amazon-apigateway-integration": {
                        "type": "mock",
                        "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
                    },
                    "responses": { "200": { "description": "ok" } },
                },
            },
        },
        "components": {
            "securitySchemes": {
                SCHEME: {
                    "type": "apiKey",
                    "name": "Authorization",
                    "in": "header",
                    "x-amazon-apigateway-authtype": "custom",
                    "x-amazon-apigateway-authorizer": {
                        "type": "request",
                        "authorizerUri":
                            "arn:aws:apigateway:us-east-1:lambda:path/2015-03-31/functions/\
                             arn:aws:lambda:us-east-1:123456789012:function:gate/invocations",
                        "identitySource": "method.request.header.Authorization",
                        "authorizerResultTtlInSeconds": ttl,
                    },
                },
            },
        },
    })
    .to_string()
}

/// The `warnings` an import reported, as text.
fn warnings(body: &Value) -> Vec<String> {
    body["warnings"]
        .as_array()
        .map(|reported| {
            reported
                .iter()
                .filter_map(|warning| warning.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_result_ttl_outside_the_window_refuses_the_whole_import() {
    // `(case, the TTL the document states, whether the import is served)`.
    let rows: &[(&str, i64, bool)] = &[
        ("the window's own minimum", MIN_TTL, true),
        ("the window's own maximum", MAX_TTL, true),
        ("a value inside the window", 300, true),
        ("one second past the maximum", MAX_TTL + 1, false),
        ("one second below the minimum", MIN_TTL - 1, false),
        ("far past the maximum", 86_400, false),
    ];
    // What a refused document earns: the authorizer the import could not create, and the method
    // that would have been put naming it.
    let refusal = errors_refusal(&[
        format!("Unable to create authorizer '{SCHEME}': {}", ttl_out_of_range()),
        format!(
            "Unable to put method '{VERB}' on resource at path '{PATH}': Invalid authorizer ID \
             specified. Setting the authorization type to CUSTOM or COGNITO_USER_POOLS requires \
             a valid authorizer."
        ),
    ]);

    let gateway = Gateway::new();
    for (case, ttl, served) in rows {
        // ImportRestApi: the api is created only when the document holds together.
        let answered = gateway
            .call_raw("POST", "/restapis?mode=import", &definition(case, *ttl))
            .await;
        if *served {
            assert_eq!(
                answered.status, 201,
                "case {case:?}: expected the import to be served, got {} with {}",
                answered.status, answered.body
            );
            // ...and the api it created carries the path the document declared, which is what
            // says the document was imported rather than merely accepted.
            let api = string_member(&answered.body, "id", case);
            assert!(
                resource_paths(&gateway, &api).await.contains(&PATH.to_string()),
                "case {case:?}: expected the imported api to carry {PATH}"
            );
            assert!(
                warnings(&answered.body).is_empty(),
                "case {case:?}: expected a document inside the window to earn no warning, got \
                 {:?}",
                warnings(&answered.body)
            );
            continue;
        }
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected the import to be refused 400, got {} with {}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.error.as_deref(),
            Some("BadRequestException"),
            "case {case:?}: expected a BadRequestException, got {:?} with {}",
            answered.error,
            answered.body
        );
        assert_eq!(
            answered.body.get("message").and_then(Value::as_str),
            Some(refusal.as_str()),
            "case {case:?}: expected the errors the document earned, got {}",
            answered.body
        );
        // Nothing of a refused document is left behind: no api of the account carries the name
        // the document gave it.
        let listed = gateway.call("GET", "/restapis", None).await;
        let named = listed.body["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|api| api["name"].as_str())
                    .any(|name| name == *case)
            })
            .unwrap_or(false);
        assert!(
            !named,
            "case {case:?}: expected no api left behind by a refused import, got {}",
            listed.body
        );
    }
}

#[tokio::test]
async fn the_same_document_put_on_an_api_is_refused_the_same_way() {
    // `PutRestApi` reads a definition through the same reader, so a document it cannot carry
    // out is refused there too — and the api it was put on keeps what it already carried.
    let gateway = Gateway::new();
    let (api, _root) = create_api(&gateway, "import-authorizer-ttl-put").await;
    let before = resource_paths(&gateway, &api).await;
    let answered = gateway
        .call_raw(
            "PUT",
            &format!("/restapis/{api}?mode=overwrite"),
            &definition("import-authorizer-ttl-put", MAX_TTL + 1),
        )
        .await;
    assert_eq!(
        answered.status, 400,
        "case \"a put outside the window\": expected 400, got {} with {}",
        answered.status, answered.body
    );
    assert_eq!(
        answered
            .body
            .get("message")
            .and_then(Value::as_str)
            .map(|message| message.starts_with("Errors found during import:")),
        Some(true),
        "case \"a put outside the window\": expected the import's own errors, got {}",
        answered.body
    );
    assert_eq!(
        resource_paths(&gateway, &api).await,
        before,
        "case \"a put outside the window\": expected the api's resources to be untouched"
    );
}
