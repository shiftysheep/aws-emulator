// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SOURCES an HTTP api's response parameter mapping may select
//! from.
//!
//! The rule, one level above the recorded case (one `append:header.x-echo` mapping whose
//! source was a request header):
//!
//! > A mapping of an integration's `ResponseParameters` transforms "the HTTP response from a
//! > backend integration before returning the response to clients"
//! > (`CreateIntegration$ResponseParameters`), and the answer being returned is what its
//! > sources are read from. A mapping whose value selects a value of the REQUEST is therefore
//! > prohibited: the write is refused `400 BadRequestException` carrying API Gateway's mapping
//! > validation envelope with the offending source echoed as the request wrote it, and nothing
//! > is stored — a following `GetIntegration` carries no such mapping and the data plane maps
//! > no such header. Every writer of an integration is held to it: the create, the patch, and
//! > the import that writes one from an OpenAPI definition.
//!
//! The rows span what the rule generalises over: WHICH part of the request a source names (a
//! header, a query-string parameter, the path, a path variable, the body, a member of the
//! body), the mapping ACTION the key states, whether the expression stands alone or inside
//! text, and the sources the response leg MAY select from — the answer's own headers and body,
//! the call's context variables, the stage's variables and a static value — which stay
//! accepted.
//!
//! What a mapping KEY may name is `integration_parameter_mapping`'s rule; what the data plane
//! does with a stored response mapping is `http_api_integration_response_mapping`'s.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_import::{import, stored_integrations};
use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The modelled error every refusal below carries, and its status.
const BAD_REQUEST: &str = "BadRequestException";
const REFUSED: u16 = 400;

/// The status a served `CreateIntegration` and a served `UpdateIntegration` answer.
const CREATED: u16 = 201;
const PATCHED: u16 = 200;

/// The status code every mapping below is selected for: a success the backend answers, inside
/// the 200-599 window the member documents.
const SELECTION_KEY: &str = "200";

/// The mapping key every row writes its source under, unless the row states another action.
const MAPPED_HEADER: &str = "append:header.x-echo";

/// The sentence API Gateway refuses a response mapping selecting from the request with. Only
/// the source varies, and it is the one the request's mapping wrote.
fn prohibited(source: &str) -> String {
    format!(
        "Invalid mapping expression specified: Validation Result: warnings : [], errors : \
         [Request mappings in Response Parameters are prohibited: {source}]"
    )
}

/// One row: the mapping key and the source behind it, and whether the response leg may select
/// from that source.
struct Row {
    case: &'static str,
    key: &'static str,
    source: &'static str,
    admitted: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded case.
            case: "a request header",
            key: MAPPED_HEADER,
            source: "$request.header.x-in",
            admitted: false,
        },
        Row {
            case: "a request query-string parameter, overwritten",
            key: "overwrite:header.x-echo",
            source: "$request.querystring.page",
            admitted: false,
        },
        Row {
            case: "the request path",
            key: MAPPED_HEADER,
            source: "$request.path",
            admitted: false,
        },
        Row {
            case: "a path variable of the matched route key",
            key: MAPPED_HEADER,
            source: "$request.path.id",
            admitted: false,
        },
        Row {
            case: "the request body",
            key: MAPPED_HEADER,
            source: "$request.body",
            admitted: false,
        },
        Row {
            case: "a member of the request body",
            key: MAPPED_HEADER,
            source: "$request.body.item.sku",
            admitted: false,
        },
        Row {
            case: "a request source inside text of its own",
            key: MAPPED_HEADER,
            source: "echoed-$request.header.x-in",
            admitted: false,
        },
        Row {
            case: "a request source behind the status the mapping replaces",
            key: "overwrite:statuscode",
            source: "$request.header.x-status",
            admitted: false,
        },
        Row {
            case: "a header the backend itself answered",
            key: MAPPED_HEADER,
            source: "$response.header.x-from-backend",
            admitted: true,
        },
        Row {
            case: "the backend's own body",
            key: MAPPED_HEADER,
            source: "$response.body",
            admitted: true,
        },
        Row {
            case: "a context variable of the invocation",
            key: MAPPED_HEADER,
            source: "$context.requestId",
            admitted: true,
        },
        Row {
            case: "a variable of the serving stage",
            key: MAPPED_HEADER,
            source: "$stageVariables.tenant",
            admitted: true,
        },
        Row {
            case: "a static value",
            key: MAPPED_HEADER,
            source: "'by-the-api'",
            admitted: true,
        },
        Row {
            case: "a header name that merely contains the word request",
            key: MAPPED_HEADER,
            source: "$response.header.x-request-id",
            admitted: true,
        },
    ]
}

/// Create one HTTP api and answer its `ApiId`.
async fn http_api(emulator: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateApi for {name}, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// An `HTTP_PROXY` integration of an HTTP api, carrying `response_parameters` when the row
/// gives it any.
fn http_proxy(response_parameters: Option<Value>) -> Value {
    let mut integration = json!({
        "integrationType": "HTTP_PROXY",
        "integrationUri": "https://upstream.example.com/orders",
        "integrationMethod": "GET",
        "payloadFormatVersion": "1.0"
    });
    if let Some(parameters) = response_parameters {
        integration["responseParameters"] = parameters;
    }
    integration
}

/// The `ResponseParameters` map one row writes.
fn mapping(row: &Row) -> Value {
    json!({ SELECTION_KEY: { row.key: row.source } })
}

/// Assert `answered` is the prohibited-request-mapping refusal naming `source`.
fn assert_refused(case: &str, status: u16, answered: &Value, source: &str) {
    assert_eq!(
        status, REFUSED,
        "case {case:?}: expected {REFUSED}, got {status} {answered}"
    );
    assert_eq!(
        error_code(answered),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {answered}"
    );
    assert_eq!(
        answered.get("message").and_then(Value::as_str),
        Some(prohibited(source).as_str()),
        "case {case:?}: expected the refusal echoing {source:?}, got {answered}"
    );
}

/// How many integrations the api holds, so a refused write can be shown to have stored
/// nothing.
async fn integration_count(emulator: &MultiServiceRouter, api_id: &str) -> usize {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/integrations"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from GetIntegrations, got {status} {listed}"
    );
    listed["items"].as_array().map_or(0, Vec::len)
}

/// RULE: `CreateIntegration` refuses a response mapping selecting from the request and stores
/// nothing; a mapping selecting from the answer, the context, the stage or a static value is
/// created and reported back.
#[tokio::test]
async fn a_created_response_mapping_may_not_select_from_the_request() {
    let emulator = emulator();
    for row in rows() {
        let case = row.case;
        let api_id = http_api(&emulator, "response-mapping-create").await;
        let before = integration_count(&emulator, &api_id).await;
        let (status, answered) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(http_proxy(Some(mapping(&row)))),
        )
        .await;
        if !row.admitted {
            assert_refused(case, status, &answered, row.source);
            assert_eq!(
                integration_count(&emulator, &api_id).await,
                before,
                "case {case:?}: a refused create must store no integration"
            );
            continue;
        }
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateIntegration must answer {CREATED}, got {status} {answered}"
        );
        let integration_id = as_str(&answered, "integrationId");
        let (status, read) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations/{integration_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetIntegration must answer 200, got {status} {read}"
        );
        assert_eq!(
            read.get("responseParameters"),
            Some(&mapping(&row)),
            "case {case:?}: GetIntegration must report the mapping that was stored, got {read}"
        );
    }
}

/// RULE: `UpdateIntegration` refuses the same mapping and stores nothing — the integration is
/// left exactly as it was, carrying no `ResponseParameters` at all.
#[tokio::test]
async fn a_patched_response_mapping_may_not_select_from_the_request() {
    let emulator = emulator();
    let api_id = http_api(&emulator, "response-mapping-patch").await;

    for row in rows() {
        let case = row.case;
        // One integration per row, carrying no mapping at all, so each row is weighed on an
        // integration no earlier row wrote anything onto.
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(http_proxy(None)),
        )
        .await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateIntegration must answer {CREATED}, got {status} {created}"
        );
        let integration_id = as_str(&created, "integrationId");
        let path = format!("/v2/apis/{api_id}/integrations/{integration_id}");

        let (status, answered) = call(
            &emulator,
            "PATCH",
            &path,
            Some(json!({ "responseParameters": mapping(&row) })),
        )
        .await;
        let (status_read, read) = call(&emulator, "GET", &path, None).await;
        assert_eq!(
            status_read, 200,
            "case {case:?}: GetIntegration must answer 200, got {status_read} {read}"
        );
        if !row.admitted {
            assert_refused(case, status, &answered, row.source);
            assert!(
                read.get("responseParameters")
                    .is_none_or(|stored| stored.as_object().is_none_or(|map| map.is_empty())),
                "case {case:?}: a refused patch must store no response parameters, got {read}"
            );
            continue;
        }
        assert_eq!(
            status, PATCHED,
            "case {case:?}: UpdateIntegration must answer {PATCHED}, got {status} {answered}"
        );
        assert_eq!(
            read.get("responseParameters"),
            Some(&mapping(&row)),
            "case {case:?}: GetIntegration must report the mapping that was stored, got {read}"
        );
    }
}

/// RULE: the import that writes an integration from an OpenAPI definition is held to the same
/// reading — the definition's own integration extension carries the prohibited mapping, so the
/// integration is not created and the import reports why.
#[tokio::test]
async fn an_imported_response_mapping_may_not_select_from_the_request() {
    let emulator = emulator();
    let case = "an imported integration whose response mapping selects a request header";
    let source = "$request.header.x-in";
    let body = json!({
        "openapi": "3.0.1",
        "info": { "title": "imported-response-mapping", "version": "1.0" },
        "paths": {
            "/orders": {
                "post": {
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "POST",
                        "uri": "https://upstream.example.com/orders",
                        "payloadFormatVersion": "1.0",
                        "responseParameters": { SELECTION_KEY: { MAPPED_HEADER: source } }
                    }
                }
            }
        }
    })
    .to_string();

    let (status, imported) = import(&emulator, "", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the api must be created, got {status} {imported}"
    );
    let api_id = as_str(&imported, "apiId");
    let integrations = stored_integrations(&emulator, &api_id).await;
    assert!(
        integrations.is_empty(),
        "case {case:?}: the prohibited mapping must leave no integration behind, got \
         {integrations:?}"
    );
    let warnings: Vec<String> = imported["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(ToString::to_string))
        .collect();
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains(&prohibited(source))),
        "case {case:?}: the import must report why the integration was not created, got \
         {warnings:?}"
    );
}
