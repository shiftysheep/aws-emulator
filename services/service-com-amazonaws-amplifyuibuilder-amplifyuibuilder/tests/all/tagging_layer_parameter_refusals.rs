// SPDX-License-Identifier: CC0-1.0

//! How the resource-tagging layer in front of this service reports the tag parameters it
//! weighs.
//!
//! The RULE under test: the `/tags/{resourceArn}` operations are answered by the tagging
//! layer AWS fronts every service's tag API with, and that layer weighs its OWN parameters
//! rather than the members the serving model binds on the wire. So a refusal of them
//!
//! * names the layer's parameter — `addedTags` for the tags a call installs, `removedTagKeys`
//!   for the keys it removes — and not the modelled `tags` / `tagKeys` member;
//! * quotes the whole COLLECTION the parameter carried, a map as `{<key>=<value>, …}` and a
//!   list as `[<element>, …]`, where the framework's own walk reports one entry's value or a
//!   summary of a collection's size;
//! * nests EVERY bound that layer holds a tag value to, rather than the one that failed; and
//! * names that layer's own bad-request class in `x-amzn-errortype`, which no model of this
//!   endpoint declares.
//!
//! The rows span what the rule generalises over: which of the two parameters was weighed, the
//! SIZE of the collection, and — for the boundary — the published limit of each bound, which
//! is itself accepted.
//!
//! Each suite in this crate carries its own request harness, so this one does too.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The region and account elements of the ARNs built here: the region the requests are
/// signed for, and the one account id a generated emulator presents.
const REGION: &str = "eu-west-1";
const ACCOUNT: &str = "000000000000";

/// The response header restJson1 resolves an error shape from, and the class the tagging
/// layer names a refused parameter with — the bad-request class of that shared layer, which
/// no model of this endpoint declares.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";
const TAGGING_LAYER_BAD_REQUEST: &str = "BadRequestException";

/// The bounds the tagging layer holds its parameters to: a tag value of at most 256
/// characters with no minimum of its own, and at most 200 keys in one removal
/// (`smithy_query(query="operation",operation="UntagResource")`: `TagKeyList` `@length` 0..200).
const TAG_VALUE_MAX_LENGTH: usize = 256;
const REMOVED_KEYS_MAX: usize = 200;

/// The status each tagging write answers on success: `TagResource` and `UntagResource` both
/// return no content
/// (`smithy_query(query="operation",operation="TagResource,UntagResource")` — neither
/// declares an output member).
const TAGGING_WRITE_STATUS: u16 = 204;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status, the JSON body and the error-type header.
struct Answer {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Answer {
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    fn message(&self) -> &str {
        ["message", "Message"]
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type_header = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer {
        status,
        body,
        error_type_header,
    }
}

/// Percent-encode one value the way an SDK encodes a non-greedy `@httpLabel`, so a whole ARN
/// is one path segment.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// A component to tag, and the ARN that addresses it.
async fn tagged_component(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
        "POST",
        &format!("/app/{APP_ID}/environment/{ENVIRONMENT}/components"),
        Some(json!({
            "name": "Tagged",
            "componentType": "View",
            "properties": {},
            "variants": [],
            "overrides": {},
            "bindingProperties": {},
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the component to tag must be created first, got {} with {:?}",
        created.status, created.body
    );
    format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{APP_ID}/environment/{ENVIRONMENT}\
         /components/{}",
        created.id()
    )
}

/// The envelope AWS states one validation finding in.
fn one_finding(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// RULE: a tag VALUE past the bound the tagging layer holds one to is reported at that
/// layer's `addedTags` parameter, quoting the whole map and nesting both of its bounds.
///
/// The rows differ along what the rule generalises over: how far past the bound the value
/// is, and how many entries the submitted map carried.
#[tokio::test]
async fn an_over_long_tag_value_is_reported_at_the_layers_added_tags() {
    let router = emulator();
    let resource_arn = tagged_component(&router).await;
    let tags_uri = format!("/tags/{}", encoded(&resource_arn));

    // (case, the map the request carried, the map as the clause quotes it)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "one entry, one character past the bound",
            one_entry("overflow", &"v".repeat(TAG_VALUE_MAX_LENGTH + 1)),
            format!("{{overflow={}}}", "v".repeat(TAG_VALUE_MAX_LENGTH + 1)),
        ),
        (
            "one entry, far past the bound",
            one_entry("overflow", &"v".repeat(TAG_VALUE_MAX_LENGTH * 2)),
            format!("{{overflow={}}}", "v".repeat(TAG_VALUE_MAX_LENGTH * 2)),
        ),
        (
            "a second entry inside the bound beside it",
            {
                let mut map = Map::new();
                map.insert("inside".to_string(), json!("short"));
                map.insert(
                    "overflow".to_string(),
                    json!("v".repeat(TAG_VALUE_MAX_LENGTH + 1)),
                );
                Value::Object(map)
            },
            format!(
                "{{inside=short, overflow={}}}",
                "v".repeat(TAG_VALUE_MAX_LENGTH + 1)
            ),
        ),
    ];

    for (case, tags, quoted) in rows {
        let answer = call(&router, "POST", &tags_uri, Some(json!({"tags": tags}))).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a tag value past the bound must be refused with HTTP 400, got {} \
             with {:?}",
            answer.status, answer.body
        );
        let expected = one_finding(&format!(
            "Value '{quoted}' at 'addedTags' failed to satisfy constraint: Map value must \
             satisfy constraint: [Member must have length less than or equal to \
             {TAG_VALUE_MAX_LENGTH}, Member must have length greater than or equal to 0]"
        ));
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        assert_eq!(
            answer.error_type_header.as_deref(),
            Some(TAGGING_LAYER_BAD_REQUEST),
            "case {case:?}: the refusal must name the tagging layer's class, got {:?}",
            answer.error_type_header
        );
    }

    // Nothing was installed: a tag set every value of which satisfies the bound is what the
    // resource carries, and the refused calls left it alone.
    let listed = call(&router, "GET", &tags_uri, None).await;
    assert_eq!(
        listed.body["tags"],
        json!({}),
        "a refused tagging call must install nothing, got {:?}",
        listed.body
    );
}

/// A one-entry tag map.
fn one_entry(key: &str, value: &str) -> Value {
    let mut map = Map::new();
    map.insert(key.to_string(), json!(value));
    Value::Object(map)
}

/// RULE: a key list past the bound the tagging layer holds one to is reported at that layer's
/// `removedTagKeys` parameter, quoting the whole list the request carried rather than a
/// summary of its size.
///
/// The rows differ along how far past the bound the list is.
#[tokio::test]
async fn an_over_long_key_list_is_reported_at_the_layers_removed_tag_keys() {
    let router = emulator();
    let resource_arn = tagged_component(&router).await;
    let tags_uri = format!("/tags/{}", encoded(&resource_arn));

    for over in [1usize, 5] {
        let case = format!("{over} key(s) past the bound");
        let keys: Vec<String> = (0..REMOVED_KEYS_MAX + over)
            .map(|index| format!("k{index:04}"))
            .collect();
        let query: Vec<String> = keys.iter().map(|key| format!("tagKeys={key}")).collect();
        let answer = call(
            &router,
            "DELETE",
            &format!("{tags_uri}?{}", query.join("&")),
            None,
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a key list past the bound must be refused with HTTP 400, got {} \
             with {:?}",
            answer.status, answer.body
        );
        let expected = one_finding(&format!(
            "Value '[{}]' at 'removedTagKeys' failed to satisfy constraint: Member must have \
             length less than or equal to {REMOVED_KEYS_MAX}",
            keys.join(", ")
        ));
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected the whole list quoted at the layer's parameter, got {:?}",
            answer.message()
        );
        assert_eq!(
            answer.error_type_header.as_deref(),
            Some(TAGGING_LAYER_BAD_REQUEST),
            "case {case:?}: the refusal must name the tagging layer's class, got {:?}",
            answer.error_type_header
        );
    }
}

/// The boundary: the published limit of each bound is itself ACCEPTED, so each row above is
/// refused for its value and not for the parameter it sat at.
#[tokio::test]
async fn each_published_bound_is_itself_accepted() {
    let router = emulator();
    let resource_arn = tagged_component(&router).await;
    let tags_uri = format!("/tags/{}", encoded(&resource_arn));

    let at_the_bound = "v".repeat(TAG_VALUE_MAX_LENGTH);
    let installed = call(
        &router,
        "POST",
        &tags_uri,
        Some(json!({"tags": one_entry("edge", &at_the_bound)})),
    )
    .await;
    assert_eq!(
        installed.status, TAGGING_WRITE_STATUS,
        "a tag value at the published maximum must be accepted, got {} with {:?}",
        installed.status, installed.body
    );

    let keys: Vec<String> = (0..REMOVED_KEYS_MAX)
        .map(|index| format!("k{index:04}"))
        .collect();
    let query: Vec<String> = keys.iter().map(|key| format!("tagKeys={key}")).collect();
    let removed = call(
        &router,
        "DELETE",
        &format!("{tags_uri}?{}", query.join("&")),
        None,
    )
    .await;
    assert_eq!(
        removed.status, TAGGING_WRITE_STATUS,
        "a key list at the published maximum must be accepted, got {} with {:?}",
        removed.status, removed.body
    );

    // The accepted tag survived the removal of keys it is not among.
    let listed = call(&router, "GET", &tags_uri, None).await;
    assert_eq!(
        listed.body["tags"]["edge"],
        json!(at_the_bound),
        "the installed tag must still be reported, got {:?}",
        listed.body
    );
}
