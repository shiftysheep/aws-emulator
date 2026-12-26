// SPDX-License-Identifier: CC0-1.0

//! How this service words a constraint broken by one of a COLLECTION's elements.
//!
//! The rule under test: a constraint the model declares on the ELEMENT shape of a
//! collection — a list's member shape, a map's value shape — is reported at the
//! COLLECTION MEMBER, never at the element the walk found it on. The clause names that
//! member, states no element position, no key and no value at all, and lists the element
//! shape's WHOLE declared constraint set in brackets: after `Member must satisfy
//! constraint: ` for a list, after `Map value must satisfy constraint: ` for a map, and
//! closed by the presence requirement the elements of a collection that is not `@sparse`
//! carry. So one offending collection is ONE validation error, however many of its
//! elements — or of one element's constraints — were broken.
//!
//! The rows differ along what the rule generalises over: which KIND of collection it is
//! (the `tagKeys` list, the `tags` map), which operation carries it (the two creates,
//! `TagResource`, `UntagResource`), WHICH of the element shape's bounds the value broke
//! (the ceiling, the floor), and HOW MANY elements broke one. The bounds the clause
//! advertises come from the model and are pinned at their published values, and the
//! elements AT those bounds are accepted.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The endpoint an SDK addresses this service at (its `endpointPrefix`).
const BROKER_HOST: &str = "credentialbroker-control.us-east-1.amazonaws.com";

/// The longest `TagKey` the model admits
/// (`smithy_query(query="shape",shape="TagKey")`, `length 1..128`).
const TAG_KEY_MAX: usize = 128;

/// The shortest one it admits, from that same shape.
const TAG_KEY_MIN: usize = 1;

/// The longest `TagValue` the model admits
/// (`smithy_query(query="shape",shape="TagValue")`, `length 0..256`).
const TAG_VALUE_MAX: usize = 256;

/// The nested set a clause about the `tagKeys` LIST states: every constraint `TagKey`
/// declares, in the order a clause states them, closed by the presence requirement a
/// non-`@sparse` list's elements carry.
fn tag_key_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to \
         {TAG_KEY_MAX}, Member must have length greater than or equal to {TAG_KEY_MIN}, \
         Member must not be null]"
    )
}

/// The nested set a clause about the `tags` MAP states: every constraint `TagValue`
/// declares, closed by the same presence requirement.
fn tag_value_set() -> String {
    format!(
        "Map value must satisfy constraint: [Member must have length less than or equal to \
         {TAG_VALUE_MAX}, Member must have length greater than or equal to 0, Member must \
         not be null]"
    )
}

/// The whole refusal message one offending collection earns: ONE counted clause, naming
/// the collection member and the nested set, with no value between any quotes.
fn one_clause_at(member: &str, nested_set: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {nested_set}"
    )
}

/// A SigV4 credential scope naming this service, which is how the router resolves a
/// request to it. Request authentication is off in the fixture, so the signature itself
/// is never verified.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/credentialbroker/\
         aws4_request, SignedHeaders=host, Signature=00"
    )
}

/// One answered call: the HTTP status and the parsed body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The refusal message, or the empty string when the body carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// One emulator holding this service and the Secrets Manager a provider's secret material
/// lives in, over ONE shared engine — as `router/src/lib.rs` mounts them.
struct Broker {
    router: MultiServiceRouter,
}

impl Broker {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One `restJson1` call to this service.
    async fn post(&self, route: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{BROKER_HOST}{route}"))
            .header("host", BROKER_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization())
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }
}

/// A pool ARN of the modelled form, which the tagging operations address a resource by.
fn pool_arn(pool_id: &str) -> String {
    format!(
        "arn:aws:credentialbroker:{REGION}:{}:credentialproviderpool/{pool_id}",
        ::engine::emulator_account_id()
    )
}

/// A tag map of the given pairs, written in the order they are listed.
fn tags(pairs: &[(String, String)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.clone(), json!(value));
    }
    Value::Object(map)
}

/// A `CreateCredentialProvider` request body carrying `tag_set`, with every other member
/// the operation requires present so the only constraint in question is the tags'.
fn provider_create(name: &str, tag_set: Value) -> Value {
    json!({
        "credentialProviderPoolIdentifier": "cpp0000000000001",
        "name": name,
        "providerConfigurationInput": {
            "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "sk-live-0001"}}
        },
        "tags": tag_set,
    })
}

/// RULE: a constraint one of a collection's ELEMENTS broke is stated at the collection
/// member, with the element shape's whole declared set and no value at all — one clause for
/// one offending collection, whichever operation carries it and however many elements broke
/// it.
#[tokio::test]
async fn an_element_constraint_is_stated_at_the_collection_member() {
    let broker = Broker::new();
    let over_long_key = "k".repeat(TAG_KEY_MAX + 1);
    let other_over_long_key = "x".repeat(TAG_KEY_MAX + 7);
    let over_long_value = "v".repeat(TAG_VALUE_MAX + 1);

    // (case, route, body, the member the clause must name, the nested set it must state)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "one tag key past the element ceiling",
            "/UntagResource",
            json!({"resourceArn": pool_arn("cpp0000000000001"), "tagKeys": [over_long_key]}),
            "tagKeys",
            tag_key_element_set(),
        ),
        (
            "a tag key below the element floor, the other bound of the same shape",
            "/UntagResource",
            json!({"resourceArn": pool_arn("cpp0000000000001"), "tagKeys": [""]}),
            "tagKeys",
            tag_key_element_set(),
        ),
        (
            "two offending keys in one list, which is still one offending collection",
            "/UntagResource",
            json!({
                "resourceArn": pool_arn("cpp0000000000001"),
                "tagKeys": [over_long_key, other_over_long_key],
            }),
            "tagKeys",
            tag_key_element_set(),
        ),
        (
            "an offending key beside a well-formed one",
            "/UntagResource",
            json!({
                "resourceArn": pool_arn("cpp0000000000001"),
                "tagKeys": ["team", over_long_key],
            }),
            "tagKeys",
            tag_key_element_set(),
        ),
        (
            "one tag value past the map's value ceiling, on the tagging write",
            "/TagResource",
            json!({
                "resourceArn": pool_arn("cpp0000000000001"),
                "tags": tags(&[("team".to_string(), over_long_value.clone())]),
            }),
            "tags",
            tag_value_set(),
        ),
        (
            "the same map member on a pool create",
            "/CreateCredentialProviderPool",
            json!({
                "name": "element-clause-pool",
                "tags": tags(&[("team".to_string(), over_long_value.clone())]),
            }),
            "tags",
            tag_value_set(),
        ),
        (
            "the same map member on a provider create",
            "/CreateCredentialProvider",
            provider_create(
                "element-clause-provider",
                tags(&[("team".to_string(), over_long_value.clone())]),
            ),
            "tags",
            tag_value_set(),
        ),
        (
            "two offending values in one map, which is still one offending collection",
            "/TagResource",
            json!({
                "resourceArn": pool_arn("cpp0000000000001"),
                "tags": tags(&[
                    ("team".to_string(), over_long_value.clone()),
                    ("env".to_string(), over_long_value.clone()),
                ]),
            }),
            "tags",
            tag_value_set(),
        ),
    ];

    for (case, route, body, member, nested_set) in &rows {
        let answered = broker.post(route, body).await;
        assert_eq!(
            answered.status, 400,
            "case {case:?}: the refusal must be the modelled 400, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answered:?}"
        );
        let message = answered.message();
        assert_eq!(
            message,
            one_clause_at(member, nested_set),
            "case {case:?}: expected one clause at {member:?} stating {nested_set:?}, got \
             {message:?}"
        );
        assert!(
            !message.contains("Value '"),
            "case {case:?}: no clause of this service quotes a value, got {message:?}"
        );
        assert!(
            !message.contains(".member"),
            "case {case:?}: an element position never reaches the message, got {message:?}"
        );
    }
}

/// RULE: the bounds the nested set advertises are the ones the model declares — so an
/// element AT either published bound is admitted and never earns that clause, while the
/// collection's OWN `@length` keeps its own single-requirement clause.
#[tokio::test]
async fn the_published_bounds_are_admitted_and_the_collections_own_length_is_not_grouped() {
    let broker = Broker::new();
    let arn = pool_arn("cpp0000000000001");

    // An element exactly at each published bound: admitted, so the request is answered on
    // its merits (the ARN names no pool this account holds) rather than refused for the
    // element.
    let admitted: Vec<(&str, &str, Value)> = vec![
        (
            "a tag key at the published ceiling",
            "/UntagResource",
            json!({"resourceArn": arn, "tagKeys": ["k".repeat(TAG_KEY_MAX)]}),
        ),
        (
            "a tag key at the published floor",
            "/UntagResource",
            json!({"resourceArn": arn, "tagKeys": ["k".repeat(TAG_KEY_MIN)]}),
        ),
        (
            "a tag value at the published ceiling",
            "/TagResource",
            json!({
                "resourceArn": arn,
                "tags": tags(&[("team".to_string(), "v".repeat(TAG_VALUE_MAX))]),
            }),
        ),
        (
            "a tag value at the published floor, which is the empty string",
            "/TagResource",
            json!({"resourceArn": arn, "tags": tags(&[("team".to_string(), String::new())])}),
        ),
    ];

    for (case, route, body) in &admitted {
        let answered = broker.post(route, body).await;
        assert_eq!(
            answered.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: an element at a published bound must be admitted and the request \
             answered on its merits, got {answered:?}"
        );
    }

    // The COLLECTION's own `@length` is not an element constraint: it keeps its own clause,
    // naming the one requirement the collection broke.
    let over_long_list: Vec<String> = (0..51).map(|index| format!("key-{index}")).collect();
    let answered = broker
        .post(
            "/UntagResource",
            &json!({"resourceArn": arn, "tagKeys": over_long_list}),
        )
        .await;
    let message = answered.message();
    assert_eq!(
        message,
        "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member \
         must have length less than or equal to 50",
        "the list's own length bound keeps its own clause, got {message:?}"
    );
}
