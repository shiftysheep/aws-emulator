// SPDX-License-Identifier: CC0-1.0

//! The sentence a write of an authorizer earns for an `AuthorizerPayloadFormatVersion` that
//! names no payload format at all, driven end to end over HTTP.
//!
//! The rule these rows assert:
//!
//! > `AuthorizerPayloadFormatVersion` "specifies the format of the payload sent to an HTTP API
//! > Lambda authorizer … Supported values are 1.0 and 2.0"
//! > (`smithy_query(query="doc",shape="CreateAuthorizerRequest",member="AuthorizerPayloadFormatVersion")`),
//! > so a value naming neither asks for a payload shape the service has no authorizer event
//! > for. It is refused as the unsupported VERSION it is: HTTP 400 `BadRequestException`
//! > (`smithy_query(query="operation",operation="CreateAuthorizer")`) carrying fixed text
//! > around that one variable part — the version the request wrote, copied as it wrote it —
//! > and naming neither the catalog nor the authorizer type that asked for it. The matching is
//! > EXACT, so a supported version written another way (its minor part dropped, a prefix, a
//! > third component) names no format either.
//!
//! The rows span what the rule generalises over: the FORM of the value naming no format (a
//! higher major — the recorded request's value — a known version with its minor dropped, with a
//! prefix, with a third component added, a lower minor, and a value that is no number at all)
//! and the owning api's `ProtocolType`, since the member may be stated on an api of either and
//! names no format on either.
//!
//! Every writer of an authorizer is driven, because one configuration gate words the refusal for
//! all of them: `CreateAuthorizer`, `UpdateAuthorizer` — where a refused patch also leaves the
//! stored authorizer exactly as it was — and `ImportApi`, which reports the same sentence as the
//! reason a declared authorizer could not be built. The positive controls are asserted beside
//! them: both supported versions are stored and read back.
//!
//! What the sibling suites own and this one does not restate: WHICH configurations an
//! authorizer's type and its api's protocol admit at all (`authorizer_lifecycle`,
//! `authorizer_update`), and the OTHER refusal this member carries — the one a Lambda
//! authorizer of an HTTP api stating no version at all earns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_import::import;
use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The status and the error code every refusal of this member carries.
const BAD_REQUEST: u16 = 400;
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// The two versions the member's own sentence publishes, which the controls below store.
const SUPPORTED: &[&str] = &["1.0", "2.0"];

/// Values naming no payload format at all, differing in FORM: a higher major (the recorded
/// request's value), a supported version with its minor part dropped, one carrying a prefix, one
/// with a third component added, a lower minor, and a value that is no number at all. None of
/// them is one of the two the member documents.
const UNSUPPORTED: &[&str] = &["3.0", "2", "v2.0", "1.0.0", "0.9", "latest"];

/// A well-formed Lambda authorizer URI, the form `AuthorizerUri` documents: "For REQUEST
/// authorizers, this must be a well-formed Lambda function URI, for example,
/// arn:aws:apigateway:{region}:lambda:path/2015-03-31/functions/{function-arn}/invocations".
fn lambda_uri(function: &str) -> String {
    format!(
        "arn:aws:apigateway:us-east-1:lambda:path/2015-03-31/functions/\
         arn:aws:lambda:us-east-1:123456789012:function:{function}/invocations"
    )
}

/// The sentence a value naming no payload format earns, as API Gateway words it: fixed text
/// around the version the request stated.
fn unsupported_message(version: &str) -> String {
    format!("AuthorizerPayloadFormatVersion {version} is not supported")
}

/// The identity source an authorizer of an api of `protocol` takes: a request header, in the
/// expression language that api's own authorizers are written in.
fn identity_source(protocol: &str) -> Value {
    if protocol == "WEBSOCKET" {
        json!(["route.request.header.Auth"])
    } else {
        json!(["$request.header.Authorization"])
    }
}

/// Create one api of `protocol` and answer its `ApiId`.
async fn create_api(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    protocol: &str,
) -> String {
    let mut request = json!({ "name": name, "protocolType": protocol });
    if protocol == "WEBSOCKET" {
        // "This property is required for WebSocket APIs"
        // (`CreateApi$RouteSelectionExpression`).
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi for a {protocol} api, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// The `CreateAuthorizer` request for a Lambda authorizer of an api of `protocol` carrying
/// `version`, and nothing else that could be refused ahead of it.
fn authorizer_request(name: &str, protocol: &str, version: &str) -> Value {
    json!({
        "name": name,
        "authorizerType": "REQUEST",
        "authorizerUri": lambda_uri(name),
        "authorizerPayloadFormatVersion": version,
        "identitySource": identity_source(protocol)
    })
}

/// Assert one refusal: the status, the code and the WHOLE sentence.
fn assert_refused(case: &str, expected: &str, status: u16, body: &Value) {
    assert_eq!(
        status, BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        BAD_REQUEST_CODE,
        "case {case:?}: expected {BAD_REQUEST_CODE}, got {body}"
    );
    assert_eq!(
        as_str(body, "message"),
        expected,
        "case {case:?}: expected the refusal {expected:?}, got {body}"
    );
}

#[tokio::test]
async fn a_version_naming_no_payload_format_is_refused_as_the_unsupported_version_it_is() {
    // RULE: a value naming neither published payload format is refused 400 `BadRequestException`
    // with fixed text around the version the request wrote — on an api of either protocol, and
    // on both writers of an authorizer, the refused patch leaving the stored record untouched.
    // See the module docs.
    let emulator = emulator();
    for protocol in ["HTTP", "WEBSOCKET"] {
        for (index, version) in UNSUPPORTED.iter().enumerate() {
            let case = format!("a {protocol} api's authorizer asking for {version:?}");
            let expected = unsupported_message(version);
            let api_id = create_api(
                &emulator,
                &case,
                &format!("payload-format-{protocol}-{index}"),
                protocol,
            )
            .await;
            let authorizers = format!("/v2/apis/{api_id}/authorizers");

            // The CREATE leg.
            let (status, body) = call(
                &emulator,
                "POST",
                &authorizers,
                Some(authorizer_request("refused-auth", protocol, version)),
            )
            .await;
            assert_refused(&case, &expected, status, &body);

            // And the refused create stored nothing: the api holds no authorizer at all.
            let (status, listed) = call(&emulator, "GET", &authorizers, None).await;
            assert_eq!(
                (status, listed.get("items")),
                (200, Some(&json!([]))),
                "case {case:?}: expected the refused create to have stored no authorizer, got \
                 {status} {listed}"
            );

            // The UPDATE leg, patching an authorizer the api does hold. A WebSocket api's
            // authorizer carries no payload format of its own ("Required for HTTP API Lambda
            // authorizers"), so the record it is patched from is created without one there.
            let mut accepted = authorizer_request("patched-auth", protocol, SUPPORTED[1]);
            if protocol == "WEBSOCKET" {
                accepted
                    .as_object_mut()
                    .expect("the request is an object")
                    .remove("authorizerPayloadFormatVersion");
            }
            let (status, created) =
                call(&emulator, "POST", &authorizers, Some(accepted.clone())).await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 for the authorizer the patch is applied to, got \
                 {status} {created}"
            );
            let authorizer_id = as_str(&created, "authorizerId");
            let one = format!("{authorizers}/{authorizer_id}");
            let (status, body) = call(
                &emulator,
                "PATCH",
                &one,
                Some(json!({ "authorizerPayloadFormatVersion": version })),
            )
            .await;
            assert_refused(&format!("{case}, patched"), &expected, status, &body);

            // The refused patch wrote nothing: the stored authorizer still carries the version
            // it was created with.
            let (status, read) = call(&emulator, "GET", &one, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetAuthorizer, got {status} {read}"
            );
            assert_eq!(
                read.get("authorizerPayloadFormatVersion").cloned(),
                accepted
                    .get("authorizerPayloadFormatVersion")
                    .cloned(),
                "case {case:?}: expected the refused patch to leave the stored version, got \
                 {read}"
            );
        }
    }
}

#[tokio::test]
async fn both_published_versions_are_stored_and_read_back() {
    // The control the rule rests on: the two versions the member publishes are accepted, so the
    // refusals above are about the VALUE rather than about the member.
    let emulator = emulator();
    let api_id = create_api(&emulator, "the published versions", "payload-format-ok", "HTTP").await;
    for version in SUPPORTED {
        let case = format!("an authorizer at {version:?}");
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/authorizers"),
            Some(authorizer_request(
                &format!("auth-{}", version.replace('.', "-")),
                "HTTP",
                version,
            )),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAuthorizer, got {status} {created}"
        );
        let authorizer_id = as_str(&created, "authorizerId");
        let (status, read) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, as_str(&read, "authorizerPayloadFormatVersion")),
            (200, version.to_string()),
            "case {case:?}: expected the stored version to read back, got {status} {read}"
        );
    }
}

/// An OpenAPI document declaring ONE `REQUEST` authorizer at `version`, which is how `ImportApi`
/// is asked to build one.
fn definition_declaring(version: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": "payload-format-import", "version": "1.0" },
        "paths": {
            "/items": {
                "get": {
                    "security": [{ "lambda-auth": [] }],
                    "responses": { "200": { "description": "ok" } }
                }
            }
        },
        "components": {
            "securitySchemes": {
                "lambda-auth": {
                    "type": "apiKey",
                    "name": "Authorization",
                    "in": "header",
                    "x-amazon-apigateway-authorizer": {
                        "type": "request",
                        "identitySource": "$request.header.Authorization",
                        "authorizerUri": lambda_uri("import-auth"),
                        "authorizerPayloadFormatVersion": version
                    }
                }
            }
        }
    })
    .to_string()
}

#[tokio::test]
async fn an_imported_authorizer_reports_the_same_sentence_as_the_reason_it_was_not_built() {
    // RULE: the third writer of an authorizer is held to the same gate, so the version it
    // cannot build one for is reported in the same words — the import itself succeeds and the
    // authorizer is left out of it.
    let emulator = emulator();
    for version in UNSUPPORTED {
        let case = format!("an imported authorizer declared at {version:?}");
        let (status, imported) = import(&emulator, "", &definition_declaring(version)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ImportApi, got {status} {imported}"
        );
        let warnings = imported
            .get("warnings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let sentence = unsupported_message(version);
        assert!(
            warnings
                .iter()
                .filter_map(Value::as_str)
                .any(|warning| warning.contains(&sentence)),
            "case {case:?}: expected a warning carrying {sentence:?}, got {warnings:?}"
        );

        // And the api it did import holds no authorizer built from that declaration.
        let api_id = as_str(&imported, "apiId");
        let (status, listed) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/authorizers"),
            None,
        )
        .await;
        assert_eq!(
            (status, listed.get("items")),
            (200, Some(&json!([]))),
            "case {case:?}: expected no authorizer to have been built, got {status} {listed}"
        );
    }
}
