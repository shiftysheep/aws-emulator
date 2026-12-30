// SPDX-License-Identifier: CC0-1.0

//! What this crate's OVERLAY model says about the two graph-minting requests, measured
//! against the published snapshot beside it, and what the boundary built from it accepts.
//!
//! RULE under test: **a request that mints a graph may name the graph's compute through
//! either of the two members that name it, so the request boundary reads
//! `computeConfiguration` as a member the caller may omit — and the overlay the boundary is
//! built from is otherwise the snapshot's own declaration of those requests, shape for shape
//! and trait for trait.**
//!
//! Why the overlay exists: the snapshot marks `computeConfiguration` `@required` AND
//! `@clientOptional` on both requests, while `provisionedMemory` beside it is `@deprecated`
//! rather than removed and still documents the memory "to use for the graph". A member that
//! no generated client may be made to send, standing beside a deprecated spelling of the
//! same quantity, is a member a request may omit — so a boundary built from the snapshot's
//! `@required` alone would refuse, with the framework's absent-member envelope, every
//! request that names the compute the deprecated way, and the rule that pairs the two
//! members would never be reached (`src/ops/types/graph_compute_boundary.rs`,
//! `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! Why it is worth asserting: a request read against the overlay is read against EVERY trait
//! the overlay declares. A member dropped from it, or a `@length`, `@pattern` or `@range`
//! left off one of its targets, would silently relax what these two requests accept while
//! every suite beside this one still passed. So the overlay is checked shape by shape
//! against the model it was taken from, with the ONE intended difference stated here and
//! nowhere else — and the difference itself is driven over the wire, for each operation and
//! each spelling of the compute.
//!
//! Documentation is not part of the comparison: the overlay carries none, because no
//! behaviour reads it and a sentence copied out of the snapshot would go stale on the next
//! refresh of it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_neptunegraph_amazonneptunegraph::state::PROVISIONING_SPAN;
use service_com_amazonaws_neptunegraph_amazonneptunegraph::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The overlay model the two graph-minting requests are read against.
const OVERLAY_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
);

/// The published model snapshot, kept exactly as shipped.
const SNAPSHOT_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-neptunegraph-amazonneptunegraph.json"
);

/// The member the overlay reads differently from the snapshot, and the trait it leaves off
/// it.
const FREED_MEMBER: &str = "computeConfiguration";

/// The trait the snapshot carries on that member and the overlay does not.
const REQUIRED_TRAIT: &str = "smithy.api#required";

/// The trait the snapshot carries on it beside `@required`, which is why the overlay may
/// leave `@required` off: no generated client may be made to send the member.
const CLIENT_OPTIONAL_TRAIT: &str = "smithy.api#clientOptional";

/// The trait a model carries prose for a human reader under — left out of the comparison.
const DOCUMENTATION_TRAIT: &str = "smithy.api#documentation";

/// The two request shapes the overlay restates with that member freed.
const RESTATED_REQUESTS: &[&str] = &[
    "com.amazonaws.neptunegraph#CreateGraphInput",
    "com.amazonaws.neptunegraph#RestoreGraphFromSnapshotInput",
];

/// The region the test's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The smallest memory a provisioned graph may be asked for, from the member's own
/// documentation: "Min = 16"
/// (`smithy_query(query="doc",shape="CreateGraphInput",member="provisionedMemory")`).
const MIN_PROVISIONED_MEMORY: i64 = 16;

/// The `shapes` map of one model file, by shape id.
fn shapes_of(path: &str) -> BTreeMap<String, Value> {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("expected to read {path}: {e}"));
    let model: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("expected {path} to parse: {e}"));
    model
        .get("shapes")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("expected a shapes map in {path}"))
        .iter()
        .map(|(id, shape)| (id.clone(), shape.clone()))
        .collect()
}

/// `value` with every documentation trait removed, wherever it sits, and every trait map
/// left empty by that removal dropped with it — so two declarations that differ only in the
/// prose written around them compare equal.
fn without_documentation(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut stripped = Map::new();
            for (key, held) in fields {
                if key == DOCUMENTATION_TRAIT {
                    continue;
                }
                let held = without_documentation(held);
                if key == "traits" && held.as_object().is_some_and(Map::is_empty) {
                    continue;
                }
                stripped.insert(key.clone(), held);
            }
            Value::Object(stripped)
        }
        Value::Array(items) => Value::Array(items.iter().map(without_documentation).collect()),
        other => other.clone(),
    }
}

/// The traits one member of a structure carries, in `shape`.
fn member_traits<'a>(shape: &'a Value, member: &str) -> &'a Map<String, Value> {
    shape
        .get("members")
        .and_then(|members| members.get(member))
        .and_then(|held| held.get("traits"))
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("expected {member} to carry traits in {shape}"))
}

/// `shape` with the `@required` trait taken off its `computeConfiguration` member — the one
/// difference the overlay is allowed to carry, applied to the snapshot's declaration so the
/// rest of it can be compared.
fn with_the_member_freed(shape: &Value) -> Value {
    let mut freed = shape.clone();
    let traits = freed
        .get_mut("members")
        .and_then(|members| members.get_mut(FREED_MEMBER))
        .and_then(|member| member.get_mut("traits"))
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("expected {FREED_MEMBER} to carry traits in {shape}"));
    traits.remove(REQUIRED_TRAIT);
    freed
}

#[test]
fn the_overlay_restates_the_snapshot_and_frees_one_required_member() {
    let overlay = shapes_of(OVERLAY_MODEL);
    let snapshot = shapes_of(SNAPSHOT_MODEL);
    assert!(
        !overlay.is_empty(),
        "expected the overlay to declare the boundary requests, got no shapes"
    );

    for (id, shape) in &overlay {
        let declared = snapshot.get(id).unwrap_or_else(|| {
            panic!("case {id}: expected the snapshot to declare every shape the overlay restates")
        });
        // An operation is restated for ONE fact the request schema reads off it — the
        // method and URI its `@http` binding carries, which is what fills the request's
        // `@httpLabel` members — so that is what is compared for it, rather than the
        // errors and examples the snapshot states beside it and nothing here reads.
        if shape.get("type").and_then(Value::as_str) == Some("operation") {
            assert_eq!(
                shape.get("traits").and_then(|t| t.get("smithy.api#http")),
                declared.get("traits").and_then(|t| t.get("smithy.api#http")),
                "case {id}: expected the overlay to restate the snapshot's own HTTP binding"
            );
            assert_eq!(
                shape.get("input"),
                declared.get("input"),
                "case {id}: expected the overlay's operation to name the snapshot's own input"
            );
            continue;
        }
        let expected = if RESTATED_REQUESTS.contains(&id.as_str()) {
            with_the_member_freed(declared)
        } else {
            declared.clone()
        };
        assert_eq!(
            without_documentation(shape),
            without_documentation(&expected),
            "case {id}: expected the overlay to restate the snapshot's own declaration"
        );
    }
}

#[test]
fn the_freed_member_is_the_one_the_snapshot_also_marks_client_optional() {
    let overlay = shapes_of(OVERLAY_MODEL);
    let snapshot = shapes_of(SNAPSHOT_MODEL);

    for id in RESTATED_REQUESTS {
        let declared = snapshot
            .get(*id)
            .unwrap_or_else(|| panic!("case {id}: expected the snapshot to declare it"));
        let restated = overlay
            .get(*id)
            .unwrap_or_else(|| panic!("case {id}: expected the overlay to restate it"));
        let declared_traits = member_traits(declared, FREED_MEMBER);
        assert!(
            declared_traits.contains_key(REQUIRED_TRAIT),
            "case {id}: expected the snapshot to mark {FREED_MEMBER} required — the overlay \
             exists only to free a required member, got {declared_traits:?}"
        );
        assert!(
            declared_traits.contains_key(CLIENT_OPTIONAL_TRAIT),
            "case {id}: expected the snapshot to mark {FREED_MEMBER} client-optional, which \
             is why it may be omitted, got {declared_traits:?}"
        );
        let restated_traits = member_traits(restated, FREED_MEMBER);
        assert!(
            !restated_traits.contains_key(REQUIRED_TRAIT),
            "case {id}: expected the overlay to read {FREED_MEMBER} as an optional member, \
             got {restated_traits:?}"
        );
    }
}

/// An emulator holding only this service, on its own engine, so each test starts from an
/// empty store.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one `restJson1` request and return its status and parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Vec::new, |value| {
        serde_json::to_vec(&value).expect("a JSON request body serializes")
    });
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/neptune-graph/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Poll one resource until it reports `AVAILABLE`, which the clock makes due on its own.
async fn wait_until_available(router: &MultiServiceRouter, path: &str) {
    for _ in 0..40 {
        let (status, body) = call(router, "GET", path, None).await;
        assert_eq!(
            status, 200,
            "case {path}: expected 200 from the read, got {status}: {body}"
        );
        if body["status"] == json!("AVAILABLE") {
            return;
        }
        tokio::time::sleep(PROVISIONING_SPAN / 4).await;
    }
    let (_, body) = call(router, "GET", path, None).await;
    panic!(
        "case {path}: never became AVAILABLE, last status {}",
        body["status"]
    );
}

/// A graph and a snapshot of it, both in service: the fixture a restore needs.
async fn graph_and_snapshot(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        "/graphs",
        Some(json!({"graphName": name, "provisionedMemory": MIN_PROVISIONED_MEMORY})),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture graph must be created, got {status}: {created}"
    );
    let graph_id = created["id"].as_str().unwrap_or_default().to_string();
    wait_until_available(router, &format!("/graphs/{graph_id}")).await;
    let (status, snapshot) = call(
        router,
        "POST",
        "/snapshots",
        Some(json!({"graphIdentifier": graph_id, "snapshotName": format!("{name}-snap")})),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture snapshot must be created, got {status}: {snapshot}"
    );
    let snapshot_id = snapshot["id"].as_str().unwrap_or_default().to_string();
    wait_until_available(router, &format!("/snapshots/{snapshot_id}")).await;
    snapshot_id
}

#[tokio::test]
async fn a_minting_request_may_name_the_compute_through_either_member() {
    let router = emulator();
    let snapshot_id = graph_and_snapshot(&router, "overlay-fixture").await;
    let restore_path = format!("/snapshots/{snapshot_id}/restore");

    // Each row: the case, the operation's path, the request body, and the
    // `computeConfiguration` the minted graph must report. The rows span both operations
    // the overlay restates, both spellings of the compute, and — for the restore, where an
    // omitted compute means "the one the snapshot captured" — a request naming NEITHER.
    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "CreateGraph naming the compute the deprecated way",
            "/graphs",
            json!({"graphName": "created-deprecated", "provisionedMemory": 32}),
            json!({"provisionedGraph": {"memory": 32}}),
        ),
        (
            "CreateGraph naming the compute the current way",
            "/graphs",
            json!({
                "graphName": "created-current",
                "computeConfiguration": {"graphSession": {"minMemory": 4}},
            }),
            json!({"graphSession": {"minMemory": 4}}),
        ),
        (
            "RestoreGraphFromSnapshot naming the compute the deprecated way",
            restore_path.as_str(),
            json!({"graphName": "restored-deprecated", "provisionedMemory": 64}),
            json!({"provisionedGraph": {"memory": 64}}),
        ),
        (
            "RestoreGraphFromSnapshot naming no compute at all",
            restore_path.as_str(),
            json!({"graphName": "restored-captured"}),
            json!({"provisionedGraph": {"memory": MIN_PROVISIONED_MEMORY}}),
        ),
    ];

    for (case, path, body, configuration) in rows {
        let (status, minted) = call(&router, "POST", path, Some(body)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 — the member the snapshot marks required may be \
             omitted — got {status}: {minted}"
        );
        assert_eq!(
            minted["computeConfiguration"], configuration,
            "case {case:?}: expected the minted graph to report {configuration}, got {minted}"
        );
    }
}

#[tokio::test]
async fn a_create_naming_no_compute_at_all_is_refused_by_the_service_not_the_boundary() {
    let router = emulator();

    // A create has nothing to size the graph from when it names neither member, so it is
    // refused — but by the rule that pairs the two members, which names the member it
    // needs AND the member standing in for it, not by the framework's absent-member
    // envelope, which would name only `computeConfiguration`.
    let (status, answer) = call(
        &router,
        "POST",
        "/graphs",
        Some(json!({"graphName": "no-compute-at-all"})),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a create naming neither member: expected 400, got {status}: {answer}"
    );
    let text = answer["message"].as_str().unwrap_or_default().to_string();
    let clause = "Value null at 'computeConfiguration' failed to satisfy constraint: Member \
                  must be provided when provisionedMemory is not provided";
    assert!(
        text.contains(clause),
        "case a create naming neither member: expected the message to carry {clause:?}, got \
         {text:?}"
    );
}
