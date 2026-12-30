// SPDX-License-Identifier: CC0-1.0

//! Wire probes of the lineage EVENT write's request boundary: what a post whose `Event`
//! member the boundary itself refuses answers, and what such a refusal leaves in the graph.
//!
//! `PostLineageEventRequest$Event` is a `@required` string of `@length 0..300000`
//! (`smithy_query(query="operation",operation="PostLineageEvent")`), so a request that
//! carries no value for it, or carries one of another JSON type, is refused by the shared
//! request boundary before this operation's handler runs — this surface words no requirement
//! of its own for the member. The rule this suite exists for is the consequence: a post the
//! boundary refuses contributes NOTHING to the lineage graph, so the nodes a read reaches are
//! exactly the ones the posts that were served built.
//!
//! The envelope of a boundary refusal (`N validation error detected: …` naming the member) is
//! asserted; the rendering of the rejected VALUE inside it belongs to the framework's
//! constraint checker, which every service shares, so it is not pinned here. The refusals this
//! operation words itself — a payload that is no OpenLineage event — are asserted in
//! `lineage_graph.rs`, beside the graph behaviour they belong to.

use serde_json::{json, Value};

use crate::wire::{call, constraint_message, emulator, ok};

/// One OpenLineage run event, the post that builds the graph this suite reads.
fn event() -> String {
    json!({
        "eventTime": "2024-05-06T07:08:09Z",
        "eventType": "COMPLETE",
        "producer": "https://github.com/OpenLineage/OpenLineage",
        "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent",
        "run": { "runId": "boundary-run" },
        "job": { "namespace": "etl.ns", "name": "boundary-job" },
        "inputs": [{ "namespace": "s3.ns", "name": "boundary-input" }],
        "outputs": [],
    })
    .to_string()
}

/// The ids of the nodes the served post built, keyed by the identifier each is addressed by.
async fn graph(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let mut held = Vec::new();
    for identifier in [
        "etl.ns.boundary-job",
        "etl.ns.boundary-job/boundary-run",
        "s3.ns/boundary-input",
    ] {
        let read = ok(router, "GetLineageNode", &json!({ "Identifier": identifier })).await;
        held.push(
            read.get("Id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("expected an Id for {identifier}, got {read}"))
                .to_string(),
        );
    }
    held
}

/// A post the request boundary refuses contributes no node, and the graph the served post
/// built is untouched.
///
/// The rows differ along how the member fails the boundary: it is absent, it is null, and it
/// carries each JSON type that is not a string.
#[tokio::test]
async fn a_post_the_boundary_refuses_leaves_the_graph_as_it_was() {
    let router = emulator();
    ok(&router, "PostLineageEvent", &json!({ "Event": event() })).await;
    let built = graph(&router).await;

    for (case, body) in [
        ("no Event member", json!({})),
        ("a null Event", json!({ "Event": null })),
        ("an Event that is an object", json!({ "Event": { "eventTime": "2024-05-06T07:08:09Z" } })),
        ("an Event that is a number", json!({ "Event": 7 })),
        ("an Event that is a list", json!({ "Event": [] })),
    ] {
        let (status, answered) = call(&router, "PostLineageEvent", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the boundary's refusal, got {status} {answered}"
        );
        assert_eq!(
            graph(&router).await,
            built,
            "case {case:?}: a refused post must leave the graph as it was, got {answered}"
        );
    }
}

/// A post carrying no value for the member keeps the boundary's constraint envelope, naming
/// the member as the model spells it: this surface words no requirement of its own for it.
#[tokio::test]
async fn a_post_without_an_event_keeps_the_constraint_envelope() {
    let router = emulator();
    let (status, answered) = call(&router, "PostLineageEvent", &json!({})).await;
    assert_eq!(
        status, 400,
        "expected the boundary's refusal, got {status} {answered}"
    );
    let message = constraint_message(&answered);
    assert!(
        message.contains("at 'event' failed to satisfy constraint:"),
        "expected the refusal to name the member it is about, got {message:?}"
    );
}
