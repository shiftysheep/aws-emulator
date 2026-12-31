// SPDX-License-Identifier: CC0-1.0

//! What a REQUEST interceptor's transformed request hands a target the gateway reaches BY AN
//! HTTP REQUEST.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A REQUEST-point interceptor may add or rewrite headers on the transformed gateway
//! > request, and the target the call then reaches observes them — that is what an interceptor
//! > minting, rewriting or forwarding a credential for the target hands over. Every target a
//! > gateway reaches by making a REQUEST observes them as request headers, whichever target
//! > shape serves the call and whichever surface of the gateway it arrived on; the one header
//! > that does not travel is the CREDENTIAL of a call the gateway signs as its own role, which
//! > is the credential that call presents and the only one in it.
//!
//! The rows differ along what the rule generalises over: the target configuration shape
//! (`mcp.openApiSchema`, reached by a `tools/call`, and `http.passthrough`, reached on the
//! target's own path), whether the gateway presents a credential of its own for that target
//! (an `API_KEY` provider this emulator holds nothing for, so the request carries none, against
//! `GATEWAY_IAM_ROLE` with an `iamCredentialProvider`, which signs it), and the header's own
//! part in the request (a credential header against an ordinary one).
//!
//! Lambda is mounted beside this service through the suite that stands this pair up
//! ([`crate::gateway_http_target_interceptors`]), so every row reaches a real function URL of a
//! real function, and what is asserted on is the headers THAT FUNCTION reports off the request
//! it was handed — never a value this suite composed.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_http_target_interceptors::{
    call, create_function, create_function_url, create_gateway_configured, dispatch, router,
    settled, text, Answer,
};

/// The path at the target every row reaches.
const TARGET_PATH: &str = "/echo";

/// The separator a gateway qualifies an aggregated tool name with.
const SEPARATOR: &str = "___";

/// The operation the schema declares, and so the tool name the gateway advertises for it.
const OPERATION: &str = "echoHeaders";

/// The note every row sends, which the interceptor derives its header values from: the value is
/// the CALL's, so a row could not pass on a header the gateway invented.
const NOTE: &str = "gatewaynote";

/// The TARGET: it answers the headers of the request it was reached with, lower-cased as the
/// function-URL event carries them, so one call shows exactly what the gateway handed over.
const TARGET_HANDLER: &str = r#"
import json


def handler(event, context):
    headers = event.get("headers") or {}
    seen = {str(name).lower(): value for name, value in headers.items()}
    return {
        "statusCode": 200,
        "headers": {"content-type": "application/json"},
        "body": json.dumps({"headers": seen}),
    }
"#;

/// The INTERCEPTOR: it derives both headers from the note the CALL carried — the credential one
/// from the note reversed, the ordinary one from the note itself — and states them on the
/// transformed request, under the member that names the call it was handed.
const INTERCEPTOR_HANDLER: &str = r#"
import base64
import json


def _body(request):
    body = request.get("body")
    if isinstance(body, str):
        try:
            return json.loads(base64.b64decode(body).decode())
        except Exception:
            return {}
    return body or {}


def handler(event, context):
    member = "mcp" if event.get("mcp") else "http"
    transformed = "transformedGatewayRequest" if member == "mcp" else "transformedHttpRequest"
    request = (event.get(member) or {}).get("gatewayRequest") or {}
    body = _body(request)
    arguments = (body.get("params") or {}).get("arguments") or {}
    note = arguments.get("note") or body.get("note") or ""
    return {"interceptorOutputVersion": "1.0", member: {transformed: {"headers": {
        "authorization": "Bearer " + note[::-1],
        "x-tenant": note,
    }}}}
"#;

/// The OpenAPI document a schema target carries: one `POST` operation carrying the note in its
/// JSON request body, at [`TARGET_PATH`] of the api `server` publishes.
fn api_document(server: &str) -> Value {
    json!({
        "openapi": "3.0.0",
        "info": {"title": "header echo", "version": "1.0.0"},
        "servers": [{"url": server}],
        "paths": {TARGET_PATH: {"post": {
            "operationId": OPERATION,
            "requestBody": {"required": true, "content": {"application/json": {"schema": {
                "type": "object",
                "properties": {"note": {"type": "string"}},
                "required": ["note"],
            }}}},
        }}},
    })
}

/// Create the target `name` on `gateway_id` with `configuration` and `credentials`, and answer
/// the path its record is read at.
async fn create_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    configuration: Value,
    credentials: Value,
) -> String {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "targetConfiguration": configuration,
            "credentialProviderConfigurations": [credentials],
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGatewayTarget({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    let target_id = text(&created.body, "targetId");
    format!("/gateways/{gateway_id}/targets/{target_id}/")
}

/// Which surface of the gateway a row reaches the target through.
#[derive(Debug, Clone, Copy)]
enum Surface {
    /// A `tools/call` on a tool an `mcp.openApiSchema` target contributes.
    Tool,
    /// A request on an `http.passthrough` target's own path.
    TargetPath,
}

/// One call through `surface` at the gateway publishing `url`, naming `target`.
async fn reach(
    router: &MultiServiceRouter,
    url: &str,
    surface: Surface,
    target: &str,
) -> Answer {
    let (host, path) = crate::gateway_mcp_endpoint::split_url("the published gateway URL", url);
    match surface {
        Surface::Tool => {
            dispatch(
                router,
                "bedrock-agentcore",
                "POST",
                &host,
                &path,
                json!({
                    "jsonrpc": "2.0",
                    "id": 7,
                    "method": "tools/call",
                    "params": {
                        "name": format!("{target}{SEPARATOR}{OPERATION}"),
                        "arguments": {"note": NOTE},
                    },
                }),
                &[],
            )
            .await
        }
        Surface::TargetPath => {
            let at_target = format!("{}/{target}{TARGET_PATH}", path.trim_end_matches("/mcp"));
            dispatch(
                router,
                "bedrock-agentcore",
                "POST",
                &host,
                &at_target,
                json!({"note": NOTE}),
                &[],
            )
            .await
        }
    }
}

/// The headers the TARGET reported, for a call made through either surface: read out of the one
/// text item of a tool result, and out of a relayed answer's own body.
fn observed_headers(case: &str, surface: Surface, answer: &Answer) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the call to be served, got {} with {}",
        answer.status, answer.text
    );
    let reported = match surface {
        Surface::Tool => {
            assert_eq!(
                answer
                    .body
                    .pointer("/result/isError")
                    .and_then(Value::as_bool),
                Some(false),
                "case {case:?}: expected the tool call to report no error, got {}",
                answer.text
            );
            let text = answer
                .body
                .pointer("/result/content/0/text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            serde_json::from_str::<Value>(text).unwrap_or(Value::Null)
        }
        Surface::TargetPath => answer.body.clone(),
    };
    reported
        .get("headers")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the target reported no headers: {reported}"))
}

/// What a row requires of the `authorization` header the target observed.
#[derive(Debug, Clone, Copy)]
enum Credential {
    /// The one the interceptor minted: `Bearer` plus the note reversed.
    Interceptor,
    /// The gateway's own, which a call it signs presents instead — a SigV4 credential, and the
    /// only one in that request.
    GatewaySignature,
}

/// RULE: the headers a REQUEST interceptor sets on the transformed request are the headers the
/// target reached by a request observes, for every target shape and every surface — while a
/// call the gateway signs as its own role still presents that signature as its credential.
#[tokio::test]
async fn the_headers_a_request_interceptor_sets_reach_a_target_reached_by_a_request() {
    let router = router();
    let function = "interceptorheaderecho";
    create_function(&router, function, TARGET_HANDLER).await;
    let endpoint = create_function_url(&router, function).await;
    let interceptor =
        create_function(&router, "interceptorheaderhook", INTERCEPTOR_HANDLER).await;
    let (gateway_id, url) = create_gateway_configured(
        &router,
        "interceptorheadergw",
        &interceptor,
        json!(["REQUEST"]),
        json!({"passRequestHeaders": false}),
    )
    .await;

    // A provider this emulator holds no credential for: the gateway presents none, so what the
    // target observes in `authorization` is what the interceptor handed over.
    let no_credential = json!({"credentialProviderType": "API_KEY"});
    // The gateway's own role, signed for the service answering at the endpoint: that signature
    // is the credential the call presents.
    let gateway_role = json!({
        "credentialProviderType": "GATEWAY_IAM_ROLE",
        "credentialProvider": {"iamCredentialProvider": {"service": "lambda"}},
    });
    let schema = json!({"mcp": {"openApiSchema": {
        "inlinePayload": api_document(&endpoint).to_string(),
    }}});
    let passthrough = json!({"http": {"passthrough": {
        "endpoint": endpoint,
        "protocolType": "CUSTOM",
    }}});

    // The targets are created together and settled together, so the clock-owed transitions of
    // all of them run down at once rather than one after the other.
    let settling = vec![
        create_target(&router, &gateway_id, "openschema", schema.clone(), no_credential.clone())
            .await,
        create_target(&router, &gateway_id, "openpass", passthrough, no_credential).await,
        create_target(&router, &gateway_id, "signedschema", schema, gateway_role).await,
    ];
    for uri in &settling {
        settled(&router, uri).await;
    }

    /// One row: the case, the surface the call reaches the target through, the target it names
    /// and what the observed credential header has to be.
    type Row = (&'static str, Surface, &'static str, Credential);
    let rows: &[Row] = &[
        (
            "an openApiSchema tool the gateway presents no credential for",
            Surface::Tool,
            "openschema",
            Credential::Interceptor,
        ),
        (
            "a passthrough target reached on its own path",
            Surface::TargetPath,
            "openpass",
            Credential::Interceptor,
        ),
        (
            "an openApiSchema tool the gateway signs as its own role",
            Surface::Tool,
            "signedschema",
            Credential::GatewaySignature,
        ),
    ];

    for (case, surface, target, credential) in rows {
        let answer = reach(&router, &url, *surface, target).await;
        let headers = observed_headers(case, *surface, &answer);
        // The ORDINARY header the interceptor set travels on every row, credential or not.
        assert_eq!(
            headers.get("x-tenant").and_then(Value::as_str),
            Some(NOTE),
            "case {case:?}: the target must observe the header the interceptor set, it observed \
             {headers}"
        );
        let observed = headers
            .get("authorization")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match credential {
            Credential::Interceptor => assert_eq!(
                observed,
                format!("Bearer {}", NOTE.chars().rev().collect::<String>()),
                "case {case:?}: the target must observe the credential the interceptor minted, \
                 it observed {observed:?} among {headers}"
            ),
            Credential::GatewaySignature => assert!(
                observed.starts_with("AWS4-HMAC-SHA256"),
                "case {case:?}: a call the gateway signs presents that signature as its \
                 credential, the target observed {observed:?} among {headers}"
            ),
        }
    }
}
