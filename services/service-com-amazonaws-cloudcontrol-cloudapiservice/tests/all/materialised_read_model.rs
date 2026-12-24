// SPDX-License-Identifier: CC0-1.0

//! The properties a read reports for a resource whose create named none of them.
//!
//! RULE: a read of a resource reports every property of the type's schema the handler
//! MATERIALISES — the collections the owning service holds for the resource from the moment it
//! exists — as the empty collection, rather than leaving a property the resource really has out
//! of the model. A caller can then tell "this resource has no entries" from "this property is
//! not part of the model": code that reads one of those properties finds it, and a drift
//! comparison between a desired state and the read-back model reports no difference on a
//! collection the request left unset.
//!
//! `AWS::SecurityAgent::AgentSpace` is the type driven here: an agent space is created under a
//! name, and the instants the service stamps on it and the collections it holds — the resources
//! it integrates, the domains it targets and the tags it carries — are the handler's to report.
//!
//! The rows differ along what the rule generalises over: how much of the model the create
//! states (a name alone, a name and a description, a name with one entry in one of the
//! collections, a name with entries in two of them), which collection the request fills, and
//! whether the model is read after a create or after a patch — so a materialised default never
//! stands in for a value the resource holds.

use serde_json::{json, Value};

use super::emulator::{text, Emulator};

/// The type under test.
const AGENT_SPACE: &str = "AWS::SecurityAgent::AgentSpace";

/// The collections the type's handler materialises, each of which a read reports empty for a
/// space holding no entry of it.
const INTEGRATED_RESOURCES: &str = "IntegratedResources";
const TARGET_DOMAIN_IDS: &str = "TargetDomainIds";
const TAGS: &str = "Tags";

/// The properties a read of a space created under a NAME ALONE reports: the id the service
/// minted, the name, the two instants it stamped and each collection it holds, empty.
fn read_back_properties() -> Vec<&'static str> {
    let mut properties = vec![
        "AgentSpaceId",
        "CreatedAt",
        "Name",
        "UpdatedAt",
        INTEGRATED_RESOURCES,
        TARGET_DOMAIN_IDS,
        TAGS,
    ];
    properties.sort_unstable();
    properties
}

/// The property names `model` carries, in order, so a case can state the whole set.
fn property_names(model: &Value) -> Vec<String> {
    let mut names: Vec<String> = model
        .as_object()
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// One tag entry, as the schema's tag list carries one.
fn tag(key: &str, value: &str) -> Value {
    json!({ "Key": key, "Value": value })
}

#[tokio::test]
async fn a_collection_the_create_left_unset_reads_back_as_the_empty_collection() {
    let emulator = Emulator::new();
    // (case, the desired state, what each collection must read back as)
    let rows: Vec<(&str, Value, Value, Value, Value)> = vec![
        (
            "a name alone",
            json!({ "Name": "materialised-plain" }),
            json!([]),
            json!([]),
            json!([]),
        ),
        (
            "a name and a description",
            json!({ "Name": "materialised-described", "Description": "a described space" }),
            json!([]),
            json!([]),
            json!([]),
        ),
        (
            "a name and one tag",
            json!({ "Name": "materialised-tagged", TAGS: [tag("team", "orders")] }),
            json!([]),
            json!([]),
            json!([tag("team", "orders")]),
        ),
        (
            "a name and one target domain",
            json!({ "Name": "materialised-targeted", TARGET_DOMAIN_IDS: ["d-0123456789"] }),
            json!([]),
            json!(["d-0123456789"]),
            json!([]),
        ),
        (
            "a name with entries in two of the collections",
            json!({
                "Name": "materialised-integrated",
                INTEGRATED_RESOURCES: ["arn:aws:s3:::audited-bucket"],
                TAGS: [tag("team", "security"), tag("tier", "gold")],
            }),
            json!(["arn:aws:s3:::audited-bucket"]),
            json!([]),
            json!([tag("team", "security"), tag("tier", "gold")]),
        ),
    ];

    for (case, desired, integrated, domains, tags) in rows {
        let identifier = emulator.provision(AGENT_SPACE, &desired).await;
        let model = emulator.properties(AGENT_SPACE, &identifier).await;
        for (property, expected) in [
            (INTEGRATED_RESOURCES, integrated),
            (TARGET_DOMAIN_IDS, domains),
            (TAGS, tags),
        ] {
            assert_eq!(
                model.get(property),
                Some(&expected),
                "case {case:?}: expected the read to report {property} as {expected:?}, got \
                 {:?} in {model:?}",
                model.get(property)
            );
        }
        // The name the create stated and the id the service minted are still the model's, so
        // the materialised collections stand beside the rest of the record rather than in
        // place of it.
        assert_eq!(
            (
                model.get("Name").and_then(Value::as_str),
                model.get("AgentSpaceId").and_then(Value::as_str),
            ),
            (
                desired.get("Name").and_then(Value::as_str),
                Some(identifier.as_str()),
            ),
            "case {case:?}: expected the model to carry the space's own identity, got {model:?}"
        );
        // A read changes nothing a later caller sees: the same model comes back a second time.
        let again = emulator.properties(AGENT_SPACE, &identifier).await;
        assert_eq!(
            again, model,
            "case {case:?}: expected a second read to report the same model, got {again:?}"
        );
    }
}

#[tokio::test]
async fn the_read_model_of_a_name_only_create_carries_every_property_the_handler_materialises() {
    let emulator = Emulator::new();
    let identifier = emulator
        .provision(AGENT_SPACE, &json!({ "Name": "materialised-whole-model" }))
        .await;
    let model = emulator.properties(AGENT_SPACE, &identifier).await;
    assert_eq!(
        property_names(&model),
        read_back_properties(),
        "expected the whole read-back model of a name-only create, got {model:?}"
    );

    // ...and it keeps them across a CHANGE: a patch that fills one collection leaves the other
    // two reported empty, so the model follows the resource rather than the create.
    let settled = emulator
        .update_and_settle(
            AGENT_SPACE,
            &identifier,
            &json!([{ "op": "add", "path": "/TargetDomainIds/-", "value": "d-9876543210" }]),
        )
        .await;
    assert_eq!(
        text(&settled, "Identifier"),
        identifier,
        "expected the patch to apply to the space it addressed, got {settled:?}"
    );
    let patched = emulator.properties(AGENT_SPACE, &identifier).await;
    assert_eq!(
        property_names(&patched),
        read_back_properties(),
        "expected the patched model to carry the same properties, got {patched:?}"
    );
    assert_eq!(
        (
            patched.get(TARGET_DOMAIN_IDS),
            patched.get(INTEGRATED_RESOURCES),
            patched.get(TAGS),
        ),
        (
            Some(&json!(["d-9876543210"])),
            Some(&json!([])),
            Some(&json!([])),
        ),
        "expected the patch to fill one collection and leave the others empty, got {patched:?}"
    );
}
