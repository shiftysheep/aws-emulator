// SPDX-License-Identifier: CC0-1.0

//! The tag set of a customer-managed RUNTIME, over the `/2017-03-31/tags/{Resource}`
//! operations this service binds.
//!
//! RULE: the `Resource` label of the three tag operations addresses every taggable Lambda
//! resource class, the customer-managed RUNTIME among them, and all three address the ONE tag
//! set the emulator holds for the resource it names — so a write merges into that set, a read
//! reports what the writes left, and a removal takes out exactly the keys it names. A runtime's
//! set belongs to the service that MINTS runtimes, so it is held on that runtime's own record
//! there and the three operations of this service read and write it where it lives.
//!
//! The rows span what the rule generalises over: the resource CLASS the ARN names (a function
//! and a layer, which this service's own store holds, and a runtime, which another service's
//! does), and what a write states about a set that already carries keys (a key it replaces, a
//! key it adds, and the keys it leaves alone). Beside the served side, the refusals: a runtime
//! ARN this account holds no runtime for, and a value whose runtime name lies outside the
//! grammar the label's predicate admits, which is refused quoting the expression the service
//! publishes for that member.
//!
//! The three call helpers and the tag-set readers below are `pub(crate)` so the sibling suite
//! that drives a runtime MINTED through the owning service's own create
//! ([`crate::runtime_tags_created_with_the_runtime`]) reads the same wire rather than a second
//! harness that could disagree with this one.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_lambdacore_lambdacoreapiservice::state as runtimes;

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, send, zip_file, Answer, ACCOUNT, REGION,
    ROLE,
};
use crate::taggable_resource_alternation::RESOURCE_EXPRESSION;

/// Where the three tagging operations are bound (`/2017-03-31/tags/{Resource}`).
const TAGS_URI: &str = "/2017-03-31/tags";

/// The `RuntimeName` of the runtime the served rows are about, inside the grammar that
/// member declares (`smithy_query(query="operation", operation="CreateRuntime")` on the Lambda
/// Core model: `^[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$`).
const RUNTIME: &str = "custom-base";

/// The ARN of one customer-managed runtime, as the service that mints one writes it.
pub(crate) fn runtime_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:runtime/{name}")
}

/// Put one customer-managed runtime into the store of the service that OWNS runtimes, which is
/// where its tag set lives and where that service's own reads of it answer from.
fn hold_a_runtime(engine: &Arc<engine::InMemoryEngine>, name: &str) {
    let now = SystemTime::now();
    let state = runtimes::service_state(&**engine).expect("the runtime store is on this engine");
    let mut store = state.lock();
    let id = store.mint_runtime_id();
    store.runtimes.insert(
        name.to_string(),
        runtimes::runtime::Runtime {
            name: name.to_string(),
            id,
            arn: runtimes::runtime::runtime_arn(REGION, name),
            description: None,
            license_info: None,
            release_lifecycle: None,
            state: runtimes::runtime::STATE_ACTIVE.to_string(),
            pending: None,
            pending_deletion_at: None,
            tags: BTreeMap::new(),
            created: now,
            last_modified: now,
            versions: BTreeMap::new(),
            aliases: BTreeMap::new(),
        },
    );
}

/// The tag set the OWNING service holds for `name`, which is where a runtime's tags live.
fn held_runtime_tags(engine: &Arc<engine::InMemoryEngine>, name: &str) -> BTreeMap<String, String> {
    let state = runtimes::service_state(&**engine).expect("the runtime store is on this engine");
    let store = state.lock();
    store
        .runtimes
        .get(name)
        .map(|runtime| runtime.tags.clone())
        .unwrap_or_default()
}

/// A `Resource` label as a client sends it: a non-greedy path label carries its separators
/// percent-encoded, which is how a runtime ARN's `/` reaches the endpoint.
fn label(resource: &str) -> String {
    resource.replace('/', "%2F")
}

/// `TagResource` on one resource with the tags stated.
pub(crate) async fn tag_resource(
    router: &smithy_server_runtime::MultiServiceRouter,
    resource: &str,
    tags: &Value,
) -> Answer {
    let uri = format!("{TAGS_URI}/{}", label(resource));
    json_call(router, "POST", &uri, &json!({ "Tags": tags })).await
}

/// `ListTags` on one resource.
pub(crate) async fn list_tags(
    router: &smithy_server_runtime::MultiServiceRouter,
    resource: &str,
) -> Answer {
    let uri = format!("{TAGS_URI}/{}", label(resource));
    json_call(router, "GET", &uri, &Value::Null).await
}

/// `UntagResource` on one resource, naming the keys to remove.
pub(crate) async fn untag_resource(
    router: &smithy_server_runtime::MultiServiceRouter,
    resource: &str,
    keys: &[&str],
) -> Answer {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={key}"))
        .collect::<Vec<String>>()
        .join("&");
    let uri = format!("{TAGS_URI}/{}?{query}", label(resource));
    send(router, "DELETE", &uri, "application/json", Vec::new(), &[]).await
}

/// The `Tags` map a read reported, as a sorted map.
pub(crate) fn reported_tags(case: &str, answer: &Answer) -> BTreeMap<String, String> {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected 200 from ListTags, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Tags")
        .and_then(Value::as_object)
        .map(|held| {
            held.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The expected tag set, written the way a row states it.
pub(crate) fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// RULE: every taggable resource class — a runtime among them — carries ONE tag set the three
/// operations share: a write merges into it (replacing the keys it names and keeping the rest),
/// a read reports what the writes left, and a removal takes out exactly the keys it lists.
#[tokio::test]
async fn a_runtime_carries_the_one_tag_set_the_three_operations_share() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // One resource per class the label addresses: a function and a layer, whose records this
    // service's own store holds, and a runtime, whose record the service that mints one holds.
    let package = package_bytes(64);
    let created = create_function(
        &router,
        &json!({
            "FunctionName": "tagged-function",
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction must succeed, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let layer = json_call(
        &router,
        "POST",
        "/2018-10-31/layers",
        &json!({ "LayerName": "tagged-layer" }),
    )
    .await;
    assert_eq!(
        layer.status,
        202,
        "CreateLayer must succeed, got {} {}",
        layer.status,
        String::from_utf8_lossy(&layer.body)
    );
    hold_a_runtime(&engine, RUNTIME);

    let rows: &[(&str, String)] = &[
        (
            "a function",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:tagged-function"),
        ),
        (
            "a layer",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:layer:tagged-layer"),
        ),
        ("a customer-managed runtime", runtime_arn(RUNTIME)),
    ];

    for (case, resource) in rows {
        // A write on a resource carrying no tag yet stores exactly what it names.
        let written = tag_resource(&router, resource, &json!({ "env": "prod", "team": "core" })).await;
        assert_eq!(
            written.status,
            204,
            "case {case:?}: expected 204 from TagResource, got {} {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        let read = reported_tags(case, &list_tags(&router, resource).await);
        assert_eq!(
            read,
            expected(&[("env", "prod"), ("team", "core")]),
            "case {case:?}: expected the tags the write stated, got {read:?}"
        );

        // A second write REPLACES the key it names, ADDS the one it introduces and leaves
        // every other key the resource carries alone.
        let merged =
            tag_resource(&router, resource, &json!({ "env": "staging", "owner": "api" })).await;
        assert_eq!(
            merged.status,
            204,
            "case {case:?}: expected 204 from the merging TagResource, got {} {}",
            merged.status,
            String::from_utf8_lossy(&merged.body)
        );
        let read = reported_tags(case, &list_tags(&router, resource).await);
        assert_eq!(
            read,
            expected(&[("env", "staging"), ("owner", "api"), ("team", "core")]),
            "case {case:?}: expected the merged tag set, got {read:?}"
        );

        // A removal takes out exactly the keys it names; a key the resource does not carry
        // leaves the set as it is.
        let removed = untag_resource(&router, resource, &["team", "never-set"]).await;
        assert_eq!(
            removed.status,
            204,
            "case {case:?}: expected 204 from UntagResource, got {} {}",
            removed.status,
            String::from_utf8_lossy(&removed.body)
        );
        let read = reported_tags(case, &list_tags(&router, resource).await);
        assert_eq!(
            read,
            expected(&[("env", "staging"), ("owner", "api")]),
            "case {case:?}: expected the remaining tag set, got {read:?}"
        );
    }

    // The runtime's tags are the ones the OWNING service holds on its record — the same map,
    // not a second copy kept by this service.
    let held = held_runtime_tags(&engine, RUNTIME);
    assert_eq!(
        held,
        expected(&[("env", "staging"), ("owner", "api")]),
        "case \"the owning store\": expected the runtime's own record to carry the tags the \
         tagging operations left, got {held:?}"
    );
}

/// RULE: a runtime ARN this account holds no runtime for names no tag set — the modelled
/// not-found on all three operations — while a value whose runtime name lies outside the
/// grammar the label admits is refused for its FORM, quoting the expression the service
/// publishes for that member.
#[tokio::test]
async fn a_runtime_arn_names_no_tag_set_until_the_account_holds_the_runtime() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    hold_a_runtime(&engine, RUNTIME);

    let absent = runtime_arn("no-such-runtime");
    for (case, answer) in [
        ("ListTags", list_tags(&router, &absent).await),
        (
            "TagResource",
            tag_resource(&router, &absent, &json!({ "env": "prod" })).await,
        ),
        (
            "UntagResource",
            untag_resource(&router, &absent, &["env"]).await,
        ),
    ] {
        assert_eq!(
            (answer.status, answer.error_code()),
            (404, "ResourceNotFoundException".to_string()),
            "case {case:?}: expected the modelled not-found for a runtime this account does not \
             hold, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.string("message").or_else(|| answer.string("Message")),
            Some("The resource you requested does not exist.".to_string()),
            "case {case:?}: expected the sentence for an absent resource, got {}",
            String::from_utf8_lossy(&answer.body)
        );
    }

    // Outside the predicate: the runtime name's own grammar admits neither an upper-case name
    // nor a version qualified under the runtime, so each is refused for its form — stating the
    // alternation the service publishes for the member, which names no runtime at all.
    let rows: &[(&str, String)] = &[
        (
            "a runtime name carrying a character its grammar admits nowhere",
            runtime_arn("Custom-Base"),
        ),
        (
            "a runtime VERSION, which is not the runtime resource",
            format!("{}/version/1", runtime_arn(RUNTIME)),
        ),
    ];
    for (case, resource) in rows {
        let answer = list_tags(&router, resource).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected the constraint refusal, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let stated = answer
            .string("message")
            .or_else(|| answer.string("Message"))
            .unwrap_or_default();
        assert_eq!(
            stated,
            format!(
                "1 validation error detected: Value '{resource}' at 'resource' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 {RESOURCE_EXPRESSION}"
            ),
            "case {case:?}: expected the published expression to be quoted, got {stated:?}"
        );
    }
}
