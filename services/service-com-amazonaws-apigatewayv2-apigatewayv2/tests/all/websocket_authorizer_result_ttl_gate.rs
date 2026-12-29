// SPDX-License-Identifier: CC0-1.0

//! `AuthorizerResultTtlInSeconds` on an api whose protocol caches no authorizer result.
//!
//! RULE: the member is "the time to live (TTL) for cached authorizer results, in seconds. If
//! it equals 0, authorization caching is disabled. If it is greater than 0, API Gateway caches
//! authorizer responses … Supported only for HTTP API Lambda authorizers"
//! (`smithy_query(query="doc",shape="CreateAuthorizerRequest",member="AuthorizerResultTtlInSeconds")`).
//! So a value GREATER THAN ZERO asks for caching an api of the other protocol has no
//! implementation of, and is refused `400 BadRequestException` with nothing stored; a value of
//! ZERO asks for no caching at all, which is what such an api does anyway, so it configures
//! nothing and is accepted.
//!
//! The rows differ along what the rule generalises over: the owning api's PROTOCOL, the value
//! the request carries (each published bound of the modelled window, the smallest value that
//! enables caching, the documented default, and the member left out), and WHICH WRITER carries
//! it — `CreateAuthorizer` and `UpdateAuthorizer` share the one gate, so a value refused at the
//! create is refused at the patch and an authorizer created without one cannot be patched to
//! carry one.
//!
//! What the member's own WINDOW is (0..3600, refused past either bound by the boundary
//! validator) belongs to `authorizer_ttl_and_export_output_type_wording.rs` and is not
//! restated here.

use serde_json::{json, Value};

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// A well-formed Lambda authorizer URI, the form `AuthorizerUri` documents.
fn lambda_uri(function: &str) -> String {
    format!(
        "arn:aws:apigateway:us-east-1:lambda:path/2015-03-31/functions/\
         arn:aws:lambda:us-east-1:123456789012:function:{function}/invocations"
    )
}

/// The sentence API Gateway refuses the member with, for an api of `protocol`.
fn refusal(protocol: &str) -> String {
    format!("AuthorizerResultTtlInSeconds cannot be set for {protocol} protocol Apis.")
}

/// Create one api of `protocol` and answer its `ApiId`.
async fn create_api(
    emulator: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    protocol: &str,
) -> String {
    let mut request = json!({ "name": format!("ttl-gate-{protocol}"), "protocolType": protocol });
    if protocol == "WEBSOCKET" {
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// The `REQUEST` authorizer request an api of `protocol` takes, carrying `ttl` when the row
/// names one: `AuthorizerPayloadFormatVersion` is "required for HTTP API Lambda authorizers",
/// so only the HTTP api's request carries one.
fn authorizer_request(protocol: &str, ttl: Option<i64>) -> Value {
    let mut request = json!({
        "name": "ttl-gate-authorizer",
        "authorizerType": "REQUEST",
        "authorizerUri": lambda_uri("ttl-gate"),
        // Each protocol spells its identity sources its own way
        // (`crate::websocket_identity_source_grammar`).
        "identitySource": [if protocol == "WEBSOCKET" {
            "route.request.header.Authorization"
        } else {
            "$request.header.Authorization"
        }]
    });
    if protocol == "HTTP" {
        request["authorizerPayloadFormatVersion"] = json!("2.0");
    }
    if let Some(ttl) = ttl {
        request["authorizerResultTtlInSeconds"] = json!(ttl);
    }
    request
}

/// How many authorizers the api holds, so a refused write can be shown to have stored none.
async fn authorizer_count(
    emulator: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    api_id: &str,
) -> usize {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/authorizers"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetAuthorizers, got {status} {listed}"
    );
    listed["items"].as_array().map_or(0, Vec::len)
}

/// RULE: a TTL that enables caching is refused on a WebSocket api and accepted on an HTTP one,
/// while a TTL of zero — and the member left out — is accepted by either.
#[tokio::test]
async fn a_result_ttl_that_enables_caching_is_refused_on_a_websocket_api() {
    let emulator = emulator();
    // (case, the value the request carries, whether a WebSocket api takes it)
    let rows: &[(&str, Option<i64>, bool)] = &[
        ("the member left out", None, true),
        ("a TTL of zero, which caches nothing", Some(0), true),
        ("the smallest TTL that enables caching", Some(1), false),
        ("the documented default, stated", Some(300), false),
        ("the published ceiling", Some(3600), false),
    ];
    for (case, ttl, websocket_takes_it) in rows {
        for protocol in ["HTTP", "WEBSOCKET"] {
            let case = format!("{case} on a {protocol} api");
            let api_id = create_api(&emulator, &case, protocol).await;
            let (status, answered) = call(
                &emulator,
                "POST",
                &format!("/v2/apis/{api_id}/authorizers"),
                Some(authorizer_request(protocol, *ttl)),
            )
            .await;
            let accepted = protocol == "HTTP" || *websocket_takes_it;
            if accepted {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 from CreateAuthorizer, got {status} {answered}"
                );
                assert_eq!(
                    answered.get("authorizerResultTtlInSeconds"),
                    ttl.map(|ttl| json!(ttl)).as_ref(),
                    "case {case:?}: expected the stored TTL to be the one sent, got {answered}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from CreateAuthorizer, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "BadRequestException",
                "case {case:?}: wrong error type, got {answered}"
            );
            assert_eq!(
                as_str(&answered, "message"),
                refusal(protocol),
                "case {case:?}: wrong refusal sentence, got {answered}"
            );
            assert_eq!(
                authorizer_count(&emulator, &case, &api_id).await,
                0,
                "case {case:?}: a refused create must store no authorizer"
            );
        }
    }
}

/// RULE: the patch is held to the same gate — the create and the update share it — so an
/// authorizer of a WebSocket api cannot be patched to carry a TTL that enables caching, and
/// one patched to zero is accepted.
#[tokio::test]
async fn the_patch_is_held_to_the_same_gate_as_the_create() {
    let emulator = emulator();
    // (case, the value the patch carries, whether the patch is accepted)
    let rows: &[(&str, i64, bool)] = &[
        ("patched to zero, which caches nothing", 0, true),
        ("patched to the smallest TTL that caches", 1, false),
        ("patched to the published ceiling", 3600, false),
    ];
    for (case, ttl, accepted) in rows {
        let api_id = create_api(&emulator, case, "WEBSOCKET").await;
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/authorizers"),
            Some(authorizer_request("WEBSOCKET", None)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAuthorizer, got {status} {created}"
        );
        let authorizer_id = as_str(&created, "authorizerId");
        let (status, patched) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
            Some(json!({ "authorizerResultTtlInSeconds": ttl })),
        )
        .await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from UpdateAuthorizer, got {status} {patched}"
            );
            assert_eq!(
                patched.get("authorizerResultTtlInSeconds"),
                Some(&json!(ttl)),
                "case {case:?}: expected the patched TTL reported, got {patched}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from UpdateAuthorizer, got {status} {patched}"
        );
        assert_eq!(
            as_str(&patched, "message"),
            refusal("WEBSOCKET"),
            "case {case:?}: wrong refusal sentence, got {patched}"
        );
        // And the record is untouched: a refused patch leaves the authorizer as it was.
        let (status, read) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAuthorizer, got {status} {read}"
        );
        assert_eq!(
            read.get("authorizerResultTtlInSeconds"),
            None,
            "case {case:?}: a refused patch must leave the record as it was, got {read}"
        );
    }
}
