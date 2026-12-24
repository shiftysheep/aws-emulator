// SPDX-License-Identifier: CC0-1.0

//! The `StaticIp` this crate declares, checked against the two models it is
//! declared from.
//!
//! The rule under test: this service reports a resource through the shape the
//! model declares — and where AWS answers with a member the published snapshot
//! does not declare, through the overlay model beside it
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`),
//! which RESTATES what the snapshot says and adds only that member. So anything
//! the overlay restates must still BE what the snapshot says, and the declaration
//! must cover the snapshot's own member list in full: a refreshed snapshot that
//! renames a member, changes a target, widens a value set or finally declares the
//! member itself has to fail here rather than leave the wire narrower or wider than
//! the model.
//!
//! The member the overlay adds is `StaticIp$tags`, which every recorded read of a
//! static IP carries as the empty list (`tests/all/static_ip_tag_list.rs` pins it
//! on the wire); the shape it targets, `TagList`, the snapshot does declare.
//!
//! The last test pins the ARRANGEMENT that makes the member reach the wire at all:
//! the shape is ONE Rust type whichever module path resolves it — the generated
//! namespace every module rendered from the snapshot imports, and the module the
//! one declaration lives in.

use std::any::TypeId;

use serde_json::{json, Map, Value};

// `StaticIp` under two names, reached by the two module paths this crate resolves
// the shape by: the generated namespace every module rendered from the snapshot
// imports (`use super::types::*` in the operation type modules), and the module the
// one declaration lives in. They must be ONE type — see
// `the_static_ip_shape_is_one_type_whichever_module_path_reaches_it`.
use service_com_amazonaws_lightsail_lightsail_20161128::ops::types::StaticIp as StaticIpThroughTypes;
use service_com_amazonaws_lightsail_lightsail_20161128::service::types_local::static_ip_types::StaticIp as StaticIpAsDeclared;

use crate::instance_lifecycle::Emulator;

/// The published model snapshot this crate is generated from, embedded at compile
/// time so the local declaration is checked against the model rather than against a
/// copy of it.
const SNAPSHOT: &str =
    include_str!("../../smithy-model/com-amazonaws-lightsail-lightsail-20161128.json");

/// The overlay model the local `StaticIp` declaration is generated from, embedded
/// for the same reason: what it restates of the snapshot must still match it.
const OVERLAY: &str = include_str!("../../smithy-model/local-additions.json");

/// The shape the local declaration is of.
const STATIC_IP_SHAPE: &str = "com.amazonaws.lightsail#StaticIp";

/// The member this crate declares locally, which the snapshot does not.
const LOCAL_MEMBER: &str = "tags";

/// The shapes the overlay restates for their TYPE alone, declaring no members:
/// codegen resolves a STRUCTURE a member targets through the Rust field's type (the
/// modelled type in `shared_types`), reading only the shape's type from the model.
const STRUCTURE_TARGETS: [&str; 2] = [
    "com.amazonaws.lightsail#ResourceLocation",
    "com.amazonaws.lightsail#Tag",
];

/// The `shapes` object of one model document.
fn model_shapes(model: &str) -> Value {
    let parsed: Value = serde_json::from_str(model).expect("a model document must be JSON");
    let shapes = parsed["shapes"]
        .as_object()
        .expect("a model document must carry a shapes object")
        .clone();
    Value::Object(shapes)
}

/// `declaration` with every documentation trait dropped, recursively — and with a
/// traits object left empty by that dropped too, so a member the snapshot documents
/// and nothing else compares equal to the same member restated with no traits at
/// all.
///
/// Documentation is prose: the overlay restates what codegen READS — targets,
/// types, enum values and constraint traits — so comparing declarations has to
/// ignore the one trait that carries no behaviour.
fn without_docs(declaration: &Value) -> Value {
    match declaration {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, value)| (key.clone(), without_docs(value)))
                .filter(|(key, value)| {
                    key.as_str() != "traits" || !value.as_object().is_some_and(Map::is_empty)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

/// RULE: everything the overlay restates of the snapshot is what the snapshot says,
/// and the one shape it declares differently adds exactly the member AWS carries and
/// the snapshot does not.
#[test]
fn the_overlay_restates_the_snapshot_exactly_but_for_the_member_it_adds() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);
    let restated = overlay
        .as_object()
        .expect("the overlay carries a shapes object");
    assert!(
        !restated.is_empty(),
        "expected the overlay to restate the shapes the local declaration reads"
    );

    for (shape_id, declared) in restated {
        let modelled = &snapshot[shape_id];
        assert!(
            !modelled.is_null(),
            "case {shape_id}: the overlay restates a shape the snapshot no longer declares"
        );

        if shape_id == STATIC_IP_SHAPE {
            // The one shape that differs on purpose: the snapshot's members, restated
            // as the snapshot declares them, plus the member AWS carries and it does
            // not.
            let declared_members = declared["members"]
                .as_object()
                .expect("the overlay declares the static IP members");
            let modelled_members = modelled["members"]
                .as_object()
                .expect("the snapshot declares the static IP members");
            for (member, modelled_member) in modelled_members {
                assert_eq!(
                    without_docs(&declared_members[member]),
                    without_docs(modelled_member),
                    "case {shape_id}${member}: expected it restated as the snapshot declares \
                     it, got {:?}",
                    declared_members.get(member)
                );
            }
            let added: Vec<&String> = declared_members
                .keys()
                .filter(|member| !modelled_members.contains_key(*member))
                .collect();
            assert_eq!(
                added,
                vec![LOCAL_MEMBER],
                "case {shape_id}: it may add {LOCAL_MEMBER} and nothing else, added {added:?}"
            );
            continue;
        }

        if STRUCTURE_TARGETS.contains(&shape_id.as_str()) {
            // Declared without its members on purpose (see the constant): only the
            // type is read from the model, and the modelled Rust type carries the
            // members.
            assert_eq!(
                declared["type"], modelled["type"],
                "case {shape_id}: expected the type the snapshot gives it, got {:?}",
                declared["type"]
            );
            assert!(
                declared["members"].as_object().is_some_and(Map::is_empty),
                "case {shape_id}: restated for its type alone, so it must declare no members, \
                 got {:?}",
                declared["members"]
            );
            continue;
        }

        assert_eq!(
            without_docs(declared),
            without_docs(modelled),
            "case {shape_id}: expected it restated exactly as the snapshot declares it, got \
             {declared:?}"
        );
    }
}

/// RULE: the snapshot still lacks the member the overlay adds — once it declares it,
/// the local declaration should give way to the modelled shape.
#[test]
fn the_snapshot_still_lacks_the_member_the_overlay_adds() {
    let snapshot = model_shapes(SNAPSHOT);
    let members = snapshot[STATIC_IP_SHAPE]["members"]
        .as_object()
        .expect("the snapshot declares the static IP members");
    assert!(
        !members.contains_key(LOCAL_MEMBER),
        "the snapshot now declares {STATIC_IP_SHAPE}${LOCAL_MEMBER}, so the local declaration \
         should give way to the modelled shape, got {members:?}"
    );
}

/// RULE (end to end): a read of a static IP reports every member the two models
/// declare between them — the snapshot's own list and the one the overlay adds.
///
/// The member list is taken from the models rather than written out here, so a
/// refreshed snapshot with another member is driven as it stands. The static IP is
/// ATTACHED, because `attachedTo` is the one member an unattached address has
/// nothing to report for.
#[tokio::test]
async fn an_attached_static_ip_reports_every_member_the_two_models_declare() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);
    let mut declared: Vec<String> = snapshot[STATIC_IP_SHAPE]["members"]
        .as_object()
        .expect("the snapshot declares the static IP members")
        .keys()
        .chain(
            overlay[STATIC_IP_SHAPE]["members"]
                .as_object()
                .expect("the overlay declares the static IP members")
                .keys(),
        )
        .cloned()
        .collect();
    declared.sort();
    declared.dedup();

    let emulator = Emulator::new();
    let name = "every-member-ip";
    let host = "every-member-host";
    emulator
        .ok("AllocateStaticIp", json!({"staticIpName": name}))
        .await;
    crate::disk_attachment::create_running_instance(&emulator, host, "us-east-1a").await;
    emulator
        .ok(
            "AttachStaticIp",
            json!({"staticIpName": name, "instanceName": host}),
        )
        .await;

    let read = emulator
        .ok("GetStaticIp", json!({"staticIpName": name}))
        .await["staticIp"]
        .clone();
    for member in &declared {
        assert!(
            !read[member].is_null(),
            "case {member}: expected the read to report every declared member, got {read:?}"
        );
    }
    assert!(
        read[LOCAL_MEMBER].is_array(),
        "case {LOCAL_MEMBER}: expected the member the overlay adds as a list, got {read:?}"
    );
}

/// RULE: the shape is ONE Rust type whichever module path reaches it, so the
/// member the overlay adds is on the type every rendered module reports a static IP
/// through.
#[test]
fn the_static_ip_shape_is_one_type_whichever_module_path_reaches_it() {
    assert_eq!(
        TypeId::of::<StaticIpThroughTypes>(),
        TypeId::of::<StaticIpAsDeclared>(),
        "expected the generated namespace and the module the declaration lives in to resolve \
         one type"
    );
    // And the member really is on it: a value built through the generated namespace
    // carries the list the overlay declares.
    let built = StaticIpThroughTypes {
        tags: Some(Vec::new()),
        ..Default::default()
    };
    assert_eq!(
        built.tags.map(|tags| tags.len()),
        Some(0),
        "expected the declared tag list on the type the rendered modules reach"
    );
}
