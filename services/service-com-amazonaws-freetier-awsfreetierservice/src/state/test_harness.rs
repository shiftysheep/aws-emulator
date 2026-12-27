// SPDX-License-Identifier: CC0-1.0

//! The one in-process emulator the test modules beside this one drive, and the one call they
//! drive it with.
//!
//! Every `#[cfg(test)]` module of this store asks the same two things of the service — a router
//! with it mounted over a single shared engine, exactly as `core/router` assembles it, and one
//! `awsJson1_0` request against that router — so both live HERE once instead of being spelled
//! again per module.

use std::sync::Arc;

use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.freetier#AWSFreeTierService`.
pub(super) const TARGET_PREFIX: &str = "AWSFreeTierService";

/// One emulator: the router with this service mounted over a single shared engine, with the
/// engine handed back so a test can stage what the store holds.
pub(super) fn harness() -> (MultiServiceRouter, Arc<::engine::InMemoryEngine>) {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one awsJson1_0 request, requiring success, and answer its body.
pub(super) async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {operation} {body}: expected HTTP 200, got {status} with {payload}"
    );
    payload
}

/// Send one awsJson1_0 request and answer its status and body, whatever they are — the
/// request a module about a REFUSAL drives, built and dispatched exactly as [`ok`]'s is.
pub(super) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDTESTHARNESS/20260101/us-east-1/freetier/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0",
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let payload: Value = if bytes.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, payload)
}

/// The `message` of one request refused `400 ValidationException` — the refusal every module
/// about this service's clause wording reads, so none of them spells that reading twice.
pub(super) async fn refusal_message(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> String {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400 from {operation}, got {status} with {payload}"
    );
    let code = payload["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        code, "ValidationException",
        "case {case}: expected a ValidationException from {operation}, got {payload}"
    );
    payload["message"].as_str().unwrap_or_default().to_string()
}

/// One stored activity's id, read off the listing, so a module probing a member of the detail
/// reader carries an id satisfying `activityId`'s own constraints.
pub(super) async fn one_activity_id(router: &MultiServiceRouter) -> String {
    let listing = ok(router, "ListAccountActivities", &json!({"maxResults": 1})).await;
    listing["activities"][0]["activityId"]
        .as_str()
        .unwrap_or_else(|| panic!("case harness: the account holds activities, got {listing}"))
        .to_string()
}

/// One `Dimensions` comparison as a `GetFreeTierUsage` filter expression.
pub(super) fn comparison(key: &str, values: &[&str], match_options: &[&str]) -> Value {
    json!({"Dimensions": {"Key": key, "Values": values, "MatchOptions": match_options}})
}
