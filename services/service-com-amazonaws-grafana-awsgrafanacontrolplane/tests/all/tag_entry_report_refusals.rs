// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request whose TAG COLLECTION carries an entry outside the
//! window the model publishes for it, end to end over HTTP.
//!
//! The rule under test: a tag collection a request WRITES is weighed by the
//! request-validation layer in front of the handlers, which refuses a collection carrying a
//! key outside `TagKey`'s `@length` or a value outside `TagValue`'s with HTTP 400 in the
//! class it refuses a body with (`BadRequestException`, a shape this model declares nowhere)
//! and the framework's constraint-violation report — one clause stated at the member that
//! layer names the tags a call ADDS (`addedTags`), quoting the whole collection the request
//! carried and nesting every requirement the broken side has, inside AWS's validation
//! envelope. A collection breaking BOTH windows is one refusal carrying a clause for each.
//!
//! Both writers of a collection are weighed the same way — the create that carries one of its
//! own and the tag-plane write — and a refused request stores nothing: no workspace is minted
//! and no tag reaches a workspace that already exists.
//!
//! Every sentence here is written out literally rather than taken from the crate's own
//! builders: a test that asserts a handler's rendering back at it cannot catch the wording
//! drifting away from AWS's.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service; its region is the region the workspace ARN
/// below is built for.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// `TagMap`'s published bounds, from `smithy_query(query="shape", shape="TagMap")`: keys
/// target `TagKey` (`@length` 1..128) and values `TagValue` (`@length` 0..256). Spelled out
/// here rather than imported so a wrong bound in the implementation cannot make this pass.
const MIN_KEY_LEN: usize = 1;
const MAX_KEY_LEN: usize = 128;
const MIN_VALUE_LEN: usize = 0;
const MAX_VALUE_LEN: usize = 256;

/// The class the request-validation layer in front of this service refuses a collection with.
const BAD_REQUEST: &str = "BadRequestException";

/// The member that layer states the tags a call ADDS at — not the `tags` member the model
/// binds the collection to on the wire.
const ADDED_TAGS: &str = "addedTags";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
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

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:9297")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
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
    Answer { status, body }
}

/// The URI the tag plane is addressed at: `resourceArn` is a single, NON-greedy path segment,
/// so a client percent-encodes the ARN's `:` and `/` before putting it in the path.
fn tags_uri(arn: &str) -> String {
    let encoded: String = arn
        .chars()
        .map(|c| match c {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect();
    format!("/tags/{encoded}")
}

/// The ARN of a workspace in this account and the region the credential scope names.
fn workspace_arn(id: &str) -> String {
    format!(
        "arn:aws:grafana:eu-west-1:{}:/workspaces/{id}",
        ::engine::emulator_account_id()
    )
}

/// A `CreateWorkspace` body carrying `tags` and nothing else a bound could refuse.
fn create_body(tags: &BTreeMap<String, String>) -> Value {
    json!({
        "accountAccessType": "CURRENT_ACCOUNT",
        "permissionType": "SERVICE_MANAGED",
        "authenticationProviders": ["SAML"],
        "tags": tags,
    })
}

/// A workspace to write tags to, created with no tag of its own.
async fn host_workspace(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
        "POST",
        "/workspaces",
        Some(create_body(&BTreeMap::new())),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the workspace these cases write to must be created, got {} with {:?}",
        created.status, created.body
    );
    created.body["workspace"]["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string()
}

/// The tags a workspace carries, as `ListTagsForResource` reports them.
async fn reported_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let listed = call(router, "GET", &tags_uri(arn), None).await;
    assert_eq!(
        listed.status, 200,
        "ListTagsForResource must answer the stored set, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["tags"]
        .as_object()
        .map(|members| {
            members
                .iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `pairs` as a collection.
fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The clause a collection whose KEY broke its window earns, written out: the member the
/// layer states the added tags at, the collection it quotes, and both length requirements.
fn key_clause(quoted: &str) -> String {
    format!(
        "Value '{quoted}' at '{ADDED_TAGS}' failed to satisfy constraint: Map keys must satisfy \
         constraint: [Member must have length less than or equal to {MAX_KEY_LEN}, Member must \
         have length greater than or equal to {MIN_KEY_LEN}]"
    )
}

/// The clause a collection whose VALUE broke its window earns, written out the same way.
fn value_clause(quoted: &str) -> String {
    format!(
        "Value '{quoted}' at '{ADDED_TAGS}' failed to satisfy constraint: Map value must satisfy \
         constraint: [Member must have length less than or equal to {MAX_VALUE_LEN}, Member must \
         have length greater than or equal to {MIN_VALUE_LEN}]"
    )
}

/// AWS's validation envelope over `clauses`, written out: the count, INFLECTED, and the
/// semicolon the clauses are joined on.
fn report(clauses: &[String]) -> String {
    let counted = if clauses.len() == 1 {
        "1 validation error detected".to_string()
    } else {
        format!("{} validation errors detected", clauses.len())
    };
    format!("{counted}: {}", clauses.join("; "))
}

/// The collection as a clause quotes one: `{key=value, …}`, in KEY order.
fn quoted(collection: &BTreeMap<String, String>) -> String {
    let rendered: Vec<String> = collection
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// One refused row: what it exercises, the collection submitted, and which clauses the report
/// carries.
struct RefusedCase {
    name: &'static str,
    collection: BTreeMap<String, String>,
    /// Whether the report carries the key clause, and whether it carries the value clause.
    key_broken: bool,
    value_broken: bool,
}

impl RefusedCase {
    /// The whole report this collection earns.
    fn report(&self) -> String {
        let rendered = quoted(&self.collection);
        let clauses: Vec<String> = [
            self.key_broken.then(|| key_clause(&rendered)),
            self.value_broken.then(|| value_clause(&rendered)),
        ]
        .into_iter()
        .flatten()
        .collect();
        report(&clauses)
    }
}

/// The table: every way a collection can break a window, spanning which side of an entry broke
/// it, which bound of that side the entry crossed, how far past it the entry sits, whether its
/// characters are single- or multi-byte, how many entries the collection holds, and whether the
/// offending entry sits beside storable ones.
fn refused_cases() -> Vec<RefusedCase> {
    let key_one_past = "k".repeat(MAX_KEY_LEN + 1);
    let key_far_past = "k".repeat(MAX_KEY_LEN * 8);
    // `@length` on a string counts CHARACTERS, so one accented letter past the maximum is one
    // letter too many however many bytes it takes.
    let key_accented_past = "é".repeat(MAX_KEY_LEN + 1);
    let value_one_past = "v".repeat(MAX_VALUE_LEN + 1);
    let value_far_past = "v".repeat(MAX_VALUE_LEN * 4);
    let value_accented_past = "é".repeat(MAX_VALUE_LEN + 1);
    vec![
        RefusedCase {
            name: "the empty key, which the published minimum excludes",
            collection: tags(&[("", "dev")]),
            key_broken: true,
            value_broken: false,
        },
        RefusedCase {
            name: "a key one character past the maximum",
            collection: tags(&[(key_one_past.as_str(), "v")]),
            key_broken: true,
            value_broken: false,
        },
        RefusedCase {
            name: "a key far past the maximum",
            collection: tags(&[(key_far_past.as_str(), "v")]),
            key_broken: true,
            value_broken: false,
        },
        RefusedCase {
            name: "a multi-byte key one character past the maximum",
            collection: tags(&[(key_accented_past.as_str(), "v")]),
            key_broken: true,
            value_broken: false,
        },
        RefusedCase {
            name: "an offending key beside two storable entries",
            collection: tags(&[
                ("env", "dev"),
                (key_one_past.as_str(), "v"),
                ("team", "observability"),
            ]),
            key_broken: true,
            value_broken: false,
        },
        RefusedCase {
            name: "a value one character past the maximum",
            collection: tags(&[("team", value_one_past.as_str())]),
            key_broken: false,
            value_broken: true,
        },
        RefusedCase {
            name: "a value far past the maximum",
            collection: tags(&[("team", value_far_past.as_str())]),
            key_broken: false,
            value_broken: true,
        },
        RefusedCase {
            name: "a multi-byte value one character past the maximum",
            collection: tags(&[("team", value_accented_past.as_str())]),
            key_broken: false,
            value_broken: true,
        },
        RefusedCase {
            name: "an offending value beside a storable entry",
            collection: tags(&[("env", "dev"), ("team", value_one_past.as_str())]),
            key_broken: false,
            value_broken: true,
        },
        RefusedCase {
            name: "a key and a value both past their maximum, which is one refusal",
            collection: tags(&[(key_one_past.as_str(), value_one_past.as_str())]),
            key_broken: true,
            value_broken: true,
        },
    ]
}

/// RULE: the create that carries a collection of its own is refused with the layer's class and
/// its report, and mints nothing.
#[tokio::test]
async fn a_create_whose_collection_breaks_a_window_states_the_layers_report() {
    let router = emulator();
    for case in refused_cases() {
        let refused = call(
            &router,
            "POST",
            "/workspaces",
            Some(create_body(&case.collection)),
        )
        .await;
        let name = case.name;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, BAD_REQUEST),
            "case {name:?}: expected a 400 {BAD_REQUEST}, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            case.report(),
            "case {name:?}: expected the layer's report, got {:?}",
            refused.message()
        );
    }

    // Nothing was minted by any of them: the account holds no workspace at all.
    let listed = call(&router, "GET", "/workspaces", None).await;
    assert_eq!(
        listed.body["workspaces"],
        json!([]),
        "a refused create must mint no workspace, got {:?}",
        listed.body
    );
}

/// RULE, on the other writer: the tag-plane write is weighed the same way, with the same class
/// and the same report, and stores nothing.
#[tokio::test]
async fn a_tag_write_whose_collection_breaks_a_window_states_the_same_report() {
    let router = emulator();
    let id = host_workspace(&router).await;
    let arn = workspace_arn(&id);
    for case in refused_cases() {
        let refused = call(
            &router,
            "POST",
            &tags_uri(&arn),
            Some(json!({ "tags": case.collection })),
        )
        .await;
        let name = case.name;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, BAD_REQUEST),
            "case {name:?}: expected a 400 {BAD_REQUEST}, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            case.report(),
            "case {name:?}: expected the layer's report, got {:?}",
            refused.message()
        );
        let stored = reported_tags(&router, &arn).await;
        assert!(
            stored.is_empty(),
            "case {name:?}: a refused write must store nothing, got {stored:?}"
        );
    }
}

/// RULE's other half: a collection every entry of which is inside both windows — each published
/// bound included — is stored by both writers and read back verbatim.
///
/// The rows span each bound of each side: the shortest and longest key, the empty value and the
/// longest value, and each of those in multi-byte characters.
#[tokio::test]
async fn a_collection_inside_both_windows_is_stored_by_every_writer() {
    let shortest_key = "k".repeat(MIN_KEY_LEN);
    let longest_key = "k".repeat(MAX_KEY_LEN);
    let accented_key = "é".repeat(MAX_KEY_LEN);
    let longest_value = "v".repeat(MAX_VALUE_LEN);
    let accented_value = "é".repeat(MAX_VALUE_LEN);
    let rows: Vec<(&str, BTreeMap<String, String>)> = vec![
        (
            "the shortest key the window admits",
            tags(&[(shortest_key.as_str(), "v")]),
        ),
        (
            "the longest key the window admits",
            tags(&[(longest_key.as_str(), "v")]),
        ),
        (
            "the longest key the window admits, in multi-byte characters",
            tags(&[(accented_key.as_str(), "v")]),
        ),
        (
            "the shortest value the window admits, which is the empty one",
            tags(&[("note", "")]),
        ),
        (
            "the longest value the window admits",
            tags(&[("note", longest_value.as_str())]),
        ),
        (
            "the longest value the window admits, in multi-byte characters",
            tags(&[("note", accented_value.as_str())]),
        ),
    ];

    let router = emulator();
    for (name, collection) in rows {
        let created = call(
            &router,
            "POST",
            "/workspaces",
            Some(create_body(&collection)),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {name:?}: expected the create to be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.body["workspace"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: the create answered no id"))
            .to_string();
        let stored = reported_tags(&router, &workspace_arn(&id)).await;
        assert_eq!(
            stored, collection,
            "case {name:?}: the create must store the collection verbatim, got {stored:?}"
        );

        // The other writer admits exactly the same collection.
        let host = host_workspace(&router).await;
        let host_arn = workspace_arn(&host);
        let written = call(
            &router,
            "POST",
            &tags_uri(&host_arn),
            Some(json!({ "tags": collection })),
        )
        .await;
        assert_eq!(
            written.status, 204,
            "case {name:?}: expected the tag write to be served, got {} with {:?}",
            written.status, written.body
        );
        let on_host = reported_tags(&router, &host_arn).await;
        assert_eq!(
            on_host, collection,
            "case {name:?}: the tag write must store the collection verbatim, got {on_host:?}"
        );
    }
}
