// SPDX-License-Identifier: CC0-1.0

//! The two version tokens one key value store carries, end to end over the wire of both
//! services.
//!
//! CloudFront's control plane and the CloudFront KeyValueStore data plane are mounted on ONE
//! shared engine here, because the rule is about one store seen from both: the store is created
//! and re-configured through `CreateKeyValueStore` / `UpdateKeyValueStore`, and its pairs are
//! written through `PutKey`.
//!
//! RULE: each plane publishes a version token for the store and accepts only its OWN. The
//! control plane's `ETag` is the version `UpdateKeyValueStore`'s `If-Match` is matched against,
//! and the data plane's is the version `PutKey`'s is — the two are different values, and a
//! request carrying the other plane's token is refused by the plane it was sent to, under that
//! plane's own refusal: `ValidationException` (HTTP 400) and the sentence this data plane states
//! for a broken precondition, and `InvalidIfMatchVersion` (HTTP 400) and the sentence CloudFront
//! states for a version that is not valid for the resource. Neither refusal writes anything, and
//! each plane still accepts the token it published.
//!
//! The rows span the two directions of the rule (each plane handed the other's token, and each
//! handed its own) over the one store, which is what makes the tokens comparable at all.
//!
//! The control-plane calls are [`crate::key_value_store_lifecycle`]'s and
//! [`crate::key_value_store_update`]'s and the path encoding is
//! [`crate::key_value_store_import`]'s, each reused rather than copied; the data-plane calls are
//! this suite's own, because they are the only requests in this crate addressed to that
//! service's routes.

use std::sync::Arc;

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::Answer;
use crate::key_value_store_import::segment;
use crate::key_value_store_lifecycle::{create_key_value_store, Create};
use crate::key_value_store_update::update_key_value_store;

/// The host this emulator is reached at, as a client pinned to its endpoint addresses it.
const ENDPOINT_HOST: &str = "127.0.0.1";

/// The sentence the KeyValueStore DATA plane refuses a mutation whose `If-Match` is not the
/// store's current version with. Written out as the literal that service answers: fixed text,
/// naming neither version.
const DATA_PLANE_PRECONDITION_SENTENCE: &str =
    "Pre-Condition failed during update of Key-Value-Store";

/// The sentence CloudFront's CONTROL plane refuses the same kind of request with — its own
/// modelled `InvalidIfMatchVersion`, which is a different error and a different sentence.
const CONTROL_PLANE_PRECONDITION_SENTENCE: &str =
    "The If-Match version is missing or not valid for the resource.";

/// CloudFront beside the key value store data plane, over ONE shared engine: the store one
/// creates is the store the other writes.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_cloudfrontkeyvaluestore_cloudfrontkeyvaluestore::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// What one data-plane call answered: the status, the `ETag` it reported, the `Message` its body
/// carries and the raw body.
struct DataPlaneReply {
    status: u16,
    etag: String,
    message: String,
    error_type: String,
    raw: String,
}

/// One call of the key value store data plane.
async fn data_plane(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    if_match: Option<&str>,
    body: &str,
) -> DataPlaneReply {
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/json");
    if let Some(version) = if_match {
        request = request.header("if-match", version);
    }
    let request = request
        .body(::bytes::Bytes::from(body.to_string()))
        .expect("a well-formed data-plane request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let etag = response
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = String::from_utf8_lossy(response.body()).to_string();
    let message = ::serde_json::from_str::<::serde_json::Value>(&raw)
        .ok()
        .and_then(|body| body["Message"].as_str().map(str::to_string))
        .unwrap_or_default();
    DataPlaneReply {
        status,
        etag,
        message,
        error_type,
        raw,
    }
}

/// `GET /key-value-stores/{KvsARN}` — the data plane's own read of the store, which is where its
/// version token is published.
async fn describe_store(router: &MultiServiceRouter, arn: &str) -> DataPlaneReply {
    data_plane(
        router,
        "GET",
        &format!("/key-value-stores/{}", segment(arn)),
        None,
        "",
    )
    .await
}

/// `PUT /key-value-stores/{KvsARN}/keys/{Key}` conditional on `if_match`.
async fn put_key(
    router: &MultiServiceRouter,
    arn: &str,
    key: &str,
    value: &str,
    if_match: &str,
) -> DataPlaneReply {
    data_plane(
        router,
        "PUT",
        &format!("/key-value-stores/{}/keys/{}", segment(arn), segment(key)),
        Some(if_match),
        &::serde_json::json!({ "Value": value }).to_string(),
    )
    .await
}

/// The `<Message>` of a control-plane refusal.
fn message(answer: &Answer) -> String {
    answer
        .root()
        .find_text("Message")
        .unwrap_or_default()
        .to_string()
}

/// Each plane accepts the version token it published for the store and refuses the other's,
/// under its own refusal, writing nothing on the way.
#[tokio::test]
async fn each_plane_accepts_its_own_version_token_for_one_store() {
    let router = emulator();
    let create = Create {
        case: "the store both planes see",
        name: "cross-plane-tokens".to_string(),
        comment: Some("the store both planes see".to_string()),
        tags: Vec::new(),
    };
    let created = create_key_value_store(&router, &create.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected the store to be created, got {} with {}",
        created.status, created.raw
    );
    let control_token = created.header("etag").to_string();
    let arn = created
        .root()
        .find_text("ARN")
        .unwrap_or_else(|| panic!("the create reports the store's ARN: {}", created.raw))
        .to_string();

    let described = describe_store(&router, &arn).await;
    assert_eq!(
        described.status, 200,
        "expected the data plane to report the store, got {} with {}",
        described.status, described.raw
    );
    let data_token = described.etag.clone();
    assert!(
        !control_token.is_empty() && !data_token.is_empty(),
        "case the two tokens: expected both planes to publish a version, got control \
         {control_token:?} and data {data_token:?}"
    );
    assert_ne!(
        control_token, data_token,
        "case the two tokens: expected the planes to publish versions of their own, got \
         {control_token:?} twice"
    );

    // The DATA plane handed the CONTROL plane's token: its own refusal, and nothing written.
    let refused = put_key(&router, &arn, "color", "blue", &control_token).await;
    assert_eq!(
        refused.status, 400,
        "case PutKey with the control-plane token: expected HTTP 400, got {} with {}",
        refused.status, refused.raw
    );
    assert_eq!(
        refused.error_type, "ValidationException",
        "case PutKey with the control-plane token: expected ValidationException, got {}",
        refused.raw
    );
    assert_eq!(
        refused.message, DATA_PLANE_PRECONDITION_SENTENCE,
        "case PutKey with the control-plane token: expected the sentence \
         {DATA_PLANE_PRECONDITION_SENTENCE:?}, got {:?}",
        refused.message
    );
    let unchanged = describe_store(&router, &arn).await;
    assert_eq!(
        unchanged.etag, data_token,
        "case PutKey with the control-plane token: a refused write must not advance the \
         data-plane version, got {:?}",
        unchanged.etag
    );

    // And its OWN token is accepted, which advances only that plane's version.
    let written = put_key(&router, &arn, "color", "blue", &data_token).await;
    assert_eq!(
        written.status, 200,
        "case PutKey with the data-plane token: expected HTTP 200, got {} with {}",
        written.status, written.raw
    );
    assert_ne!(
        written.etag, data_token,
        "case PutKey with the data-plane token: expected the write to advance the data-plane \
         version"
    );

    // The CONTROL plane handed the DATA plane's token: its own refusal, under the error this
    // model declares for a version that is not valid for the resource.
    let rejected =
        update_key_value_store(&router, &create.name, "rewritten", Some(&data_token)).await;
    assert_eq!(
        rejected.status, 400,
        "case UpdateKeyValueStore with the data-plane token: expected HTTP 400, got {} with {}",
        rejected.status, rejected.raw
    );
    assert_eq!(
        rejected.error_code(),
        "InvalidIfMatchVersion",
        "case UpdateKeyValueStore with the data-plane token: expected InvalidIfMatchVersion, got \
         {}",
        rejected.raw
    );
    assert_eq!(
        message(&rejected),
        CONTROL_PLANE_PRECONDITION_SENTENCE,
        "case UpdateKeyValueStore with the data-plane token: expected the sentence \
         {CONTROL_PLANE_PRECONDITION_SENTENCE:?}, got {:?}",
        message(&rejected)
    );

    // And the control plane accepts the token IT published, which the refusal above did not
    // spend.
    let accepted =
        update_key_value_store(&router, &create.name, "rewritten", Some(&control_token)).await;
    assert_eq!(
        accepted.status, 200,
        "case UpdateKeyValueStore with the control-plane token: expected HTTP 200, got {} with {}",
        accepted.status, accepted.raw
    );
}
