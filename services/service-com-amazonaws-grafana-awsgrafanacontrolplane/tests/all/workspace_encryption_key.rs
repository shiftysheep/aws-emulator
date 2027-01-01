// SPDX-License-Identifier: CC0-1.0

//! How `CreateWorkspace` resolves the `kmsKeyId` a request names, end to end over HTTP, with
//! AWS KMS mounted beside this service over one engine — the shape the router mounts every
//! service in.
//!
//! The rule under test: `kmsKeyId` names "the Key Management Service key to use for encrypting
//! workspace data", in any of the forms KMS issues an identifier in, and whether that key
//! EXISTS is not something the member's `@length` and `@pattern` can say. So the value is
//! resolved against KMS — the component that owns keys — before a workspace is minted: a value
//! KMS answered for is stored and reported back, and one it holds no key under is refused with
//! HTTP 400 and the sentence that class carries, minting nothing.
//!
//! Every key and alias a case names is created through KMS's OWN API, so what the create
//! resolves against is the keys a client made rather than a second copy of them.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for, and the region the keys live in.
const REGION: &str = "eu-west-1";

/// Another region, for the row whose key ARN names an endpoint that holds no such key.
const ANOTHER_REGION: &str = "us-east-1";

/// The alias one case creates for the key KMS holds. `AliasNameType` is `^[a-zA-Z0-9:/_-]+$`
/// and an alias name begins `alias/` (`smithy_query(query="operation", operation="CreateAlias")`
/// of the KMS model) — which is also inside `KmsKeyId`'s own pattern.
const HELD_ALIAS: &str = "alias/grafana-dashboards";

/// The modelled class a refused member value is answered in (`@httpError 400`).
const VALIDATION: &str = "ValidationException";

/// One emulator carrying this service and AWS KMS over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// The status and the body of one answered request.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

/// One restJson1 call against this service, routed by its credential scope.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:9297")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/grafana/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        );
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    answered(router.dispatch(request).await).await
}

/// One `awsJson1_1` RPC against AWS KMS, the protocol that service speaks.
async fn kms(router: &MultiServiceRouter, operation: &str, body: Value) -> Answer {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kms/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    answered(router.dispatch(request).await).await
}

/// The status and the parsed body of one dispatched request.
async fn answered(response: ::http::Response<Bytes>) -> Answer {
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "a request answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The key KMS holds for the rows that name a held key, in every form `KmsKeyId` admits —
/// each read off what KMS itself answered rather than written as a literal.
struct HeldKey {
    key_id: String,
    key_arn: String,
    alias_arn: String,
}

/// One KMS key and one alias of it, created through that service's own API.
async fn given_a_kms_key(router: &MultiServiceRouter) -> HeldKey {
    let created = kms(router, "CreateKey", json!({})).await;
    assert_eq!(
        created.status, 200,
        "the key must be created in KMS first, got {} with {:?}",
        created.status, created.body
    );
    let key_id = created.body["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must answer a KeyId, got {:?}", created.body))
        .to_string();
    let key_arn = created.body["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must answer the key's ARN, got {:?}", created.body))
        .to_string();

    let aliased = kms(
        router,
        "CreateAlias",
        json!({"AliasName": HELD_ALIAS, "TargetKeyId": key_id}),
    )
    .await;
    assert_eq!(
        aliased.status, 200,
        "the alias must be created in KMS first, got {} with {:?}",
        aliased.status, aliased.body
    );
    // An alias ARN names the alias at one endpoint, so it is assembled from the account the
    // key ARN KMS minted carries.
    let alias_arn = format!("arn:aws:kms:{REGION}:{}:{HELD_ALIAS}", account_of(&key_arn));
    HeldKey {
        key_id,
        key_arn,
        alias_arn,
    }
}

/// The account field of an ARN: `arn:<partition>:<service>:<region>:<account>:<resource>`.
fn account_of(arn: &str) -> String {
    arn.split(':').nth(4).unwrap_or_default().to_string()
}

/// A `CreateWorkspace` body naming `kms_key_id` and nothing else a bound could refuse.
fn create_body(kms_key_id: &str) -> Value {
    json!({
        "accountAccessType": "CURRENT_ACCOUNT",
        "permissionType": "SERVICE_MANAGED",
        "authenticationProviders": ["SAML"],
        "kmsKeyId": kms_key_id,
    })
}

/// The sentence a value naming no key is refused with, written out here rather than taken from
/// the crate: fixed text around the one variable part, the identifier exactly as the request
/// supplied it.
fn key_not_found(identifier: &str) -> String {
    format!("KMS key {identifier} not found")
}

/// RULE: a `kmsKeyId` that names a key KMS answered for is stored and reported back, in every
/// form the member admits.
///
/// The rows span the forms KMS issues an identifier in — a key id, a key ARN, an alias and an
/// alias ARN — each one read off what KMS itself answered.
#[tokio::test]
async fn a_key_kms_answers_for_is_stored_and_reported_back() {
    let router = emulator();
    let held = given_a_kms_key(&router).await;
    let rows: Vec<(&str, String)> = vec![
        ("the key id of a key KMS holds", held.key_id.clone()),
        ("the ARN of that same key", held.key_arn.clone()),
        ("an alias of that same key", HELD_ALIAS.to_string()),
        ("the ARN of that same alias", held.alias_arn.clone()),
    ];

    for (case, identifier) in rows {
        let created = call(&router, "POST", "/workspaces", Some(create_body(&identifier))).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected the create to be accepted, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["workspace"]["kmsKeyId"].as_str(),
            Some(identifier.as_str()),
            "case {case:?}: the create must report the key it was given, got {:?}",
            created.body
        );
        let id = created.body["workspace"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answered no id"))
            .to_string();

        // And it is read back through the workspace's own reader, verbatim.
        let described = call(&router, "GET", &format!("/workspaces/{id}"), None).await;
        assert_eq!(
            described.body["workspace"]["kmsKeyId"].as_str(),
            Some(identifier.as_str()),
            "case {case:?}: DescribeWorkspace must report the stored key, got {:?}",
            described.body
        );
    }
}

/// RULE: a `kmsKeyId` KMS holds no key under is refused before anything is minted, with the
/// sentence that class carries naming the identifier the request supplied.
///
/// The rows span the forms such a value takes — an id of the right shape that was never
/// issued, an alias nothing created, a well-formed key ARN of this Region naming no key, and
/// the HELD key's id written as an ARN of another Region, whose endpoint holds no such key.
#[tokio::test]
async fn a_key_kms_holds_nothing_under_is_refused_and_mints_nothing() {
    let router = emulator();
    let held = given_a_kms_key(&router).await;
    let account = account_of(&held.key_arn);
    let rows: Vec<(&str, String)> = vec![
        (
            "a key id KMS holds nothing under",
            "12345678-1234-1234-1234-123456789012".to_string(),
        ),
        (
            "an alias nothing ever created",
            "alias/grafana-never-created".to_string(),
        ),
        (
            "a well-formed key ARN of this Region naming no key",
            format!("arn:aws:kms:{REGION}:{account}:key/absent-key"),
        ),
        (
            "the held key's id written as an ARN of another Region",
            format!("arn:aws:kms:{ANOTHER_REGION}:{account}:key/{}", held.key_id),
        ),
    ];

    let before = listed_ids(&router).await;
    for (case, identifier) in rows {
        let refused = call(&router, "POST", "/workspaces", Some(create_body(&identifier))).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, VALIDATION),
            "case {case:?}: expected a 400 {VALIDATION}, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            key_not_found(&identifier),
            "case {case:?}: expected {:?}, got {:?}",
            key_not_found(&identifier),
            refused.message()
        );
        let after = listed_ids(&router).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused create must mint no workspace, got {after:?}"
        );
    }
}

/// A create that names NO key at all resolves nothing and is accepted: the member is optional,
/// and a workspace created without one reports no key.
#[tokio::test]
async fn a_create_naming_no_key_resolves_nothing() {
    let router = emulator();
    let created = call(
        &router,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["SAML"],
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "a create naming no key must be accepted, got {} with {:?}",
        created.status, created.body
    );
    assert_eq!(
        created.body["workspace"]["kmsKeyId"],
        Value::Null,
        "a workspace created without a key must report none, got {:?}",
        created.body
    );
}

/// The ids `ListWorkspaces` reports, so a case can say that a refused create minted nothing.
async fn listed_ids(router: &MultiServiceRouter) -> Vec<String> {
    let listed = call(router, "GET", "/workspaces", None).await;
    assert_eq!(
        listed.status, 200,
        "ListWorkspaces must answer the stored set, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["workspaces"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .map(|summary| summary["id"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}
