// SPDX-License-Identifier: CC0-1.0

//! The wire form of this API's two tag writes, driven over HTTP against one running
//! emulator.
//!
//! The rule under test: an operation whose output shape carries no members answers with no
//! entity — HTTP 204, an empty body, and none of the headers that describe a
//! representation — rather than with a 200 promising one.
//!
//! Where it comes from: `smithy_query(query="operation",operation="TagResource")` and the
//! same for `UntagResource` give both an output shape of `Unit`, so there is nothing for a
//! body to carry; a `@http` trait that states no `code` defaults to 200, which is the
//! status of a response that DOES carry an entity, so the status is the service's and the
//! recorded wire is what fixes it.
//!
//! The write itself is the subject of `network_tagging`; what this suite pins is the form
//! the acknowledgement takes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The status `CreateNetwork` answers a create it carried out with.
const CREATE_NETWORK_STATUS: u16 = 201;

/// The status a write that answers with no entity takes.
const NO_CONTENT_STATUS: u16 = 204;

/// `value` percent-encoded for one path segment: every byte outside the unreserved set is
/// escaped, which is what a client does for an `@httpLabel` that is not greedy (the ARN's
/// own `/` must not read as a path separator).
fn escaped(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// A fresh emulator holding only this service, over its own engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; the acknowledgement is.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// What one round trip answered: the status, the raw body, and the entity tag the response
/// carries, if any.
struct Answer {
    status: u16,
    body: Vec<u8>,
    entity_tag: Option<String>,
}

/// One request/response round trip.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let entity_tag = response
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    Answer {
        status,
        body: response.into_body().to_vec(),
        entity_tag,
    }
}

/// Create a network and return the ARN that names it.
async fn create_network(router: &MultiServiceRouter, name: &str) -> String {
    let answered = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert_eq!(
        answered.status, CREATE_NETWORK_STATUS,
        "CreateNetwork {name:?}: expected {CREATE_NETWORK_STATUS}, got {}",
        answered.status
    );
    let body: Value = serde_json::from_slice(&answered.body).expect("a JSON create answer");
    let network_id = body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {body}"))
        .to_string();
    let read = call(router, "GET", &format!("/networks/{network_id}"), None).await;
    assert_eq!(
        read.status, 200,
        "GetNetwork {network_id}: expected 200, got {}",
        read.status
    );
    let network: Value = serde_json::from_slice(&read.body).expect("a JSON network");
    network["networkArn"]
        .as_str()
        .unwrap_or_else(|| panic!("GetNetwork {network_id}: no networkArn in {network}"))
        .to_string()
}

/// Both tag writes acknowledge the write with no entity at all, whatever the write did.
///
/// The rows differ along what the rule generalises over: which write it is, how many keys
/// it carries, whether the keys were already on the network (a replace) or not (an add),
/// and whether a removal names a key the network holds or one it never held.
#[tokio::test]
async fn a_tag_write_answers_no_content_with_no_entity() {
    let router = emulator();
    let arn = create_network(&router, "tag-writes").await;
    let tags = format!("/tags/{}", escaped(&arn));

    type Case = (&'static str, &'static str, String, Option<Value>);
    let rows: Vec<Case> = vec![
        (
            "one tag added",
            "POST",
            tags.clone(),
            Some(json!({ "tags": { "team": "platform" } })),
        ),
        (
            "two tags added",
            "POST",
            tags.clone(),
            Some(json!({ "tags": { "env": "test", "owner": "ops" } })),
        ),
        (
            "a key replaced",
            "POST",
            tags.clone(),
            Some(json!({ "tags": { "team": "security" } })),
        ),
        (
            "no tag at all",
            "POST",
            tags.clone(),
            Some(json!({ "tags": {} })),
        ),
        (
            "one key removed",
            "DELETE",
            format!("{tags}?tagKeys=team"),
            None,
        ),
        (
            "two keys removed",
            "DELETE",
            format!("{tags}?tagKeys=env&tagKeys=owner"),
            None,
        ),
        (
            "a key the network never held",
            "DELETE",
            format!("{tags}?tagKeys=absent"),
            None,
        ),
    ];

    for (case, method, uri, body) in rows {
        let answered = call(&router, method, &uri, body).await;
        assert_eq!(
            answered.status, NO_CONTENT_STATUS,
            "case {case:?}: expected {NO_CONTENT_STATUS}, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        assert!(
            answered.body.is_empty(),
            "case {case:?}: a response carrying no entity has an empty body, got {:?}",
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            answered.entity_tag, None,
            "case {case:?}: a response carrying no entity carries no entity tag, got {:?}",
            answered.entity_tag
        );
    }

    // The writes did happen: the tag set a read reports is the one the rows left behind.
    let listed = call(&router, "GET", &tags, None).await;
    assert_eq!(
        listed.status, 200,
        "ListTagsForResource: expected 200, got {}",
        listed.status
    );
    let body: Value = serde_json::from_slice(&listed.body).expect("a JSON tag listing");
    assert_eq!(
        body["tags"],
        json!({}),
        "after the rows: every key the writes added was removed again, got {body}"
    );
}

/// A refusal of a tag write still carries its entity: the no-content rule is about what the
/// SUCCESS carries, not about the operation.
#[tokio::test]
async fn a_refused_tag_write_still_carries_its_error() {
    let router = emulator();
    // A well-formed ARN of this partition and account that names no network of this
    // store: the tag surface answers it as the resource it was asked about.
    let arn = format!(
        "arn:aws:wickr:us-east-1:{}:network/99999999",
        engine::emulator_account_id()
    );
    let answered = call(
        &router,
        "POST",
        &format!("/tags/{}", escaped(&arn)),
        Some(json!({ "tags": { "team": "platform" } })),
    )
    .await;
    assert_eq!(
        answered.status, 404,
        "case \"an ARN naming no network\": expected 404, got {} with body {:?}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    assert!(
        !answered.body.is_empty(),
        "case \"an ARN naming no network\": a refusal carries the error document, got an \
         empty body"
    );
    assert!(
        answered.entity_tag.is_some(),
        "case \"an ARN naming no network\": a response carrying an entity carries its \
         entity tag, got none"
    );
}
