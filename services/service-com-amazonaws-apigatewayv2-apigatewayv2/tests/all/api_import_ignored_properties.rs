// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what `ImportApi` and `ReimportApi` do with a property of the
//! submitted definition they do not import.
//!
//! The rule, one level above the recorded case (an OpenAPI 3.0.1 document whose one operation
//! declares a `requestBody` against a schema the document factors out under
//! `components.schemas`):
//!
//! > A property of the definition that API Gateway reads over is INFORMATIONAL, not a warning:
//! > the api is created, the property is carried over as nothing, and the caller is told which
//! > keys were discarded in `ImportInfo` — "the validation information during API import. This
//! > may include particular properties of your OpenAPI definition which are ignored during
//! > import" (`ImportApi$ImportInfo`) — as `<location>: key [<key>] will be ignored by API
//! > Gateway`, where the location is the OBJECT the key was declared in. `Warnings` stays
//! > empty, so `FailOnWarnings` — the safe setting — imports the document unchanged. A
//! > definition declaring no such property reports no `ImportInfo` at all.
//!
//! An operation that declares NO integration is the same kind of thing: it asks for nothing the
//! import could not do, so the route is imported with no `Target` and nothing is reported — a
//! warning there would make `FailOnWarnings` refuse every document whose routes are declared
//! ahead of their backends. What IS a warning is a definition asking for something the import
//! could not carry out (`api_import_integration_warnings`, `api_import_security_warnings`).
//!
//! The rows span what the rule generalises over: WHICH object the discarded key sits in (the
//! document's `components`, one operation of a path), how many keys one object discards, which
//! operation carried the definition in (`ImportApi`, `ReimportApi`), and the twin document that
//! declares none of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_import::{import, stored_routes};
use crate::api_lifecycle::{as_str, call, emulator};
use crate::api_reimport::reimport;

/// The status `ImportApi` and `ReimportApi` answer a served definition with.
const IMPORTED: u16 = 200;

/// The path and the operation every definition below declares, and the route key that
/// operation is imported as.
const PATH: &str = "/orders";
const OPERATION: &str = "post";
const ROUTE_KEY: &str = "POST /orders";

/// The `ImportInfo` entry one discarded key is reported with: fixed text, the location the
/// document declared it in, and the key itself.
fn ignored(location: &str, key: &str) -> String {
    format!("{location}: key [{key}] will be ignored by API Gateway")
}

/// Every `ImportInfo` entry an answer reports, in order.
fn import_info(answer: &Value) -> Vec<String> {
    strings(answer, "importInfo")
}

/// Every `Warnings` entry an answer reports, in order.
fn warnings(answer: &Value) -> Vec<String> {
    strings(answer, "warnings")
}

/// One `__listOf__string` member of an answer, in order.
fn strings(answer: &Value, member: &str) -> Vec<String> {
    answer[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(ToString::to_string))
        .collect()
}

/// The recorded document: one operation declaring a request body against a schema the document
/// factors out, and nothing else.
fn body_and_schemas(name: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": name, "version": "1.0" },
        "paths": {
            PATH: {
                OPERATION: {
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Order" }
                            }
                        }
                    },
                    "responses": { "200": { "description": "accepted" } }
                }
            }
        },
        "components": {
            "schemas": {
                "Order": {
                    "type": "object",
                    "properties": { "sku": { "type": "string" } }
                }
            }
        }
    })
    .to_string()
}

/// The bodyless twin of the recorded document: the same operation, declaring none of the keys
/// the import reads over.
fn bodyless(name: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": name, "version": "1.0" },
        "paths": {
            PATH: { OPERATION: { "responses": { "200": { "description": "accepted" } } } }
        }
    })
    .to_string()
}

/// A document whose `components` discards SEVERAL keys beside the catalogue the import reads:
/// the schemes under `securitySchemes` are read, everything else is reported.
fn several_components(name: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": name, "version": "1.0" },
        "paths": {
            PATH: { OPERATION: { "responses": { "200": { "description": "accepted" } } } }
        },
        "components": {
            "schemas": { "Order": { "type": "object" } },
            "examples": { "order": { "value": { "sku": "x" } } },
            "parameters": { "page": { "name": "page", "in": "query" } },
            "securitySchemes": {
                "pool": {
                    "type": "oauth2",
                    "flows": {},
                    "x-amazon-apigateway-authorizer": {
                        "type": "jwt",
                        "identitySource": "$request.header.Authorization",
                        "jwtConfiguration": {
                            "issuer": "https://issuer.example.com",
                            "audience": ["aud"]
                        }
                    }
                }
            }
        }
    })
    .to_string()
}

/// Read one api's own record back.
async fn stored(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Value {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi must answer 200, got {status} {body}"
    );
    body
}

/// Every model of an api, read back through `GetModels`: what `components.schemas` becoming
/// nothing is read as.
async fn stored_models(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Vec<Value> {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}/models"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetModels must answer 200, got {status} {body}"
    );
    body["items"].as_array().cloned().unwrap_or_default()
}

/// One row: the definition submitted and the `ImportInfo` it must report, in order.
struct Row {
    case: &'static str,
    definition: fn(&str) -> String,
    expected_info: Vec<String>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded case.
            case: "an operation declaring a request body against a factored-out schema",
            definition: body_and_schemas,
            expected_info: vec![
                ignored("components", "schemas"),
                ignored(&format!("paths.{PATH}.{OPERATION}"), "requestBody"),
            ],
        },
        Row {
            case: "the bodyless twin, declaring none of those keys",
            definition: bodyless,
            expected_info: Vec::new(),
        },
        Row {
            case: "a components object discarding several keys beside the schemes it reads",
            definition: several_components,
            expected_info: vec![
                ignored("components", "examples"),
                ignored("components", "parameters"),
                ignored("components", "schemas"),
            ],
        },
    ]
}

/// RULE: an ignored property is reported in `ImportInfo`, never in `Warnings`, and the api the
/// definition describes is created either way — with `FailOnWarnings` set, which is what makes
/// the distinction observable.
#[tokio::test]
async fn an_ignored_property_is_reported_as_import_info_and_imports_the_api() {
    let emulator = emulator();
    for row in rows() {
        let case = row.case;
        let name = format!("ignored-properties-{}", case.replace(' ', "-"));
        let (status, imported) = import(
            &emulator,
            "?failOnWarnings=true",
            &(row.definition)(&name),
        )
        .await;
        assert_eq!(
            status, IMPORTED,
            "case {case:?}: ImportApi must answer {IMPORTED} even with FailOnWarnings, got \
             {status} {imported}"
        );
        assert!(
            warnings(&imported).is_empty(),
            "case {case:?}: an ignored property is no warning, got {imported}"
        );
        assert_eq!(
            import_info(&imported),
            row.expected_info,
            "case {case:?}: expected the ImportInfo {:?}, got {imported}",
            row.expected_info
        );

        // The api, its route and the absence of a model for the discarded schemas are read
        // back through this service's own readers.
        let api_id = as_str(&imported, "apiId");
        let read = stored(&emulator, case, &api_id).await;
        assert_eq!(
            as_str(&read, "name"),
            name,
            "case {case:?}: GetApi must report the imported api, got {read}"
        );
        assert!(
            stored_routes(&emulator, &api_id)
                .await
                .contains_key(ROUTE_KEY),
            "case {case:?}: the operation must be imported as {ROUTE_KEY:?}"
        );
        assert!(
            stored_models(&emulator, case, &api_id).await.is_empty(),
            "case {case:?}: a discarded schema becomes no model"
        );
    }
}

/// RULE: `ReimportApi` reads a definition exactly as `ImportApi` does, so the same document
/// reports the same `ImportInfo` and no warning over an api that already exists.
#[tokio::test]
async fn a_reimport_reports_the_same_ignored_properties() {
    let emulator = emulator();
    let case = "the recorded document, reimported over an api of its own";
    let (status, seeded) = import(&emulator, "", &bodyless("ignored-properties-reimport")).await;
    assert_eq!(
        status, IMPORTED,
        "case {case:?}: the seed import must answer {IMPORTED}, got {status} {seeded}"
    );
    assert!(
        import_info(&seeded).is_empty(),
        "case {case:?}: the seed definition reports nothing, got {seeded}"
    );
    let api_id = as_str(&seeded, "apiId");

    let (status, reimported) = reimport(
        &emulator,
        &api_id,
        "?failOnWarnings=true",
        &body_and_schemas("ignored-properties-reimport"),
    )
    .await;
    assert_eq!(
        status, IMPORTED,
        "case {case:?}: ReimportApi must answer {IMPORTED}, got {status} {reimported}"
    );
    assert!(
        warnings(&reimported).is_empty(),
        "case {case:?}: an ignored property is no warning on a reimport either, got {reimported}"
    );
    assert_eq!(
        import_info(&reimported),
        vec![
            ignored("components", "schemas"),
            ignored(&format!("paths.{PATH}.{OPERATION}"), "requestBody"),
        ],
        "case {case:?}: expected the same ImportInfo the import reports, got {reimported}"
    );
}

/// RULE: an operation declaring no integration imports a route with no `Target` and reports
/// nothing at all — so `FailOnWarnings` serves the document rather than refusing it.
#[tokio::test]
async fn an_operation_with_no_integration_is_imported_without_a_warning() {
    let emulator = emulator();
    let case = "a definition whose routes are declared ahead of their backends";
    let (status, imported) = import(
        &emulator,
        "?failOnWarnings=true",
        &bodyless("ignored-properties-no-integration"),
    )
    .await;
    assert_eq!(
        status, IMPORTED,
        "case {case:?}: ImportApi must answer {IMPORTED}, got {status} {imported}"
    );
    assert!(
        warnings(&imported).is_empty(),
        "case {case:?}: a route without an integration is no warning, got {imported}"
    );
    let api_id = as_str(&imported, "apiId");
    assert_eq!(
        stored_routes(&emulator, &api_id).await.get(ROUTE_KEY),
        Some(&None),
        "case {case:?}: the route must be imported with no target"
    );
}
