// SPDX-License-Identifier: CC0-1.0

//! The ONE dispatch the `#[cfg(test)]` suites of [`crate::state`] drive this service
//! through: the service mounted behind the router that serves it, exactly as the production
//! front door assembles it, and the request each suite sends it.
//!
//! It lives here for the reason the refusal texts beside it do — a suite that built its own
//! request would be asserting against a front door this emulator does not serve, and three
//! copies of one harness drift apart — so every suite under `crate::state` calls this one.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call these suites make is signed for.
pub(super) const REGION: &str = "us-east-1";

/// This service mounted behind the router that serves it: one shared engine, one registered
/// service.
pub(super) fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's, not this service's.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// POST one restJson1 request and return its status, its wire error code and its body.
pub(super) async fn post(
    router: &MultiServiceRouter,
    path: &str,
    body: &Value,
) -> (u16, String, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTFIXTURE/20260101/{REGION}/codestar-notifications/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    );
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://codestar-notifications.{REGION}.amazonaws.com{path}"
        ))
        .header("content-type", "application/json")
        .header("authorization", authorization)
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<none>")
        .to_string();
    let parsed: Value = if response.body().is_empty() {
        Value::Object(::serde_json::Map::new())
    } else {
        ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, code, parsed)
}

/// POST one request that must succeed, and return its body.
pub(super) async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    path: &str,
    body: &Value,
) -> Value {
    let (status, code, parsed) = post(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {path}, got {status} ({code}) with {parsed}"
    );
    parsed
}

/// The `Message` member of an error body. restJson1 renders it under the modelled member
/// name; a client that lowercases it is served by the second lookup.
pub(super) fn message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
