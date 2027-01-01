// SPDX-License-Identifier: CC0-1.0

//! The specification members this service serves a request that states nothing under, held
//! against the model's own declaration of them.
//!
//! An ec2Query request states its input as a flat list of `<key>=<value>` pairs keyed by the
//! dotted path of the member each value belongs to, so a STRUCTURE has no key of its own on that
//! wire: a specification carrying no member puts nothing in the list, and a request that states
//! an empty specification and one that omits the member are the same bytes. Which operations
//! SERVE such a request is a fact of the operation recorded by its callers, which this service
//! holds as a table
//! ([`ec2::service::empty_specifications::SERVED_EMPTY_SPECIFICATION_MEMBERS`]) because the
//! schemas this crate is generated with carry neither requiredness nor the model's target for a
//! member.
//!
//! THE RULE this suite pins: every entry of that table names a member the MODEL declares
//! `@required` with a STRUCTURE target — so an entry cannot name a member that does not exist, is
//! optional (and so needs no such reading), or targets something an empty specification is not a
//! reading of. A refreshed model that drops such a member, makes it optional or re-targets it
//! fails here, which is the signal to drop the entry.

use serde_json::Value;

use service_com_amazonaws_ec2_amazonec2 as ec2;

/// The shipped model snapshot, parsed — the same file the overlay suite beside this one reads.
fn snapshot() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-ec2-amazonec2.json"
    ))
    .expect("the shipped model snapshot is readable");
    serde_json::from_str(&text).expect("the snapshot is a JSON document")
}

/// The local name of a shape id: `com.amazonaws.ec2#CreateVpcRequest` is `CreateVpcRequest`,
/// which is how a generated schema names the shape it is of.
fn local_name(shape_id: &str) -> &str {
    shape_id.rsplit('#').next().unwrap_or(shape_id)
}

#[tokio::test]
async fn every_served_empty_specification_is_a_required_structure_member_of_the_model() {
    let model = snapshot();
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model declares shapes");

    assert!(
        !ec2::service::empty_specifications::SERVED_EMPTY_SPECIFICATION_MEMBERS.is_empty(),
        "case \"the recorded table\": the service records at least one such member"
    );

    for (shape_name, member_name) in ec2::service::empty_specifications::SERVED_EMPTY_SPECIFICATION_MEMBERS
    {
        let case = format!("{shape_name}${member_name}");
        let shape = shapes
            .iter()
            .find(|(shape_id, _)| local_name(shape_id) == *shape_name)
            .map(|(_, shape)| shape)
            .unwrap_or_else(|| panic!("case {case:?}: the model declares no such shape"));
        let member = shape
            .get("members")
            .and_then(Value::as_object)
            .and_then(|members| members.get(*member_name))
            .unwrap_or_else(|| panic!("case {case:?}: that shape declares no such member"));

        let is_required = member
            .get("traits")
            .and_then(Value::as_object)
            .is_some_and(|traits| traits.contains_key("smithy.api#required"));
        assert!(
            is_required,
            "case {case:?}: expected the model to declare the member @required, got \
             {member}"
        );

        let target = member
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the member names no target"));
        let target_kind = shapes
            .get(target)
            .and_then(|shape| shape.get("type"))
            .and_then(Value::as_str);
        assert_eq!(
            target_kind,
            Some("structure"),
            "case {case:?}: expected the member to target a structure, got {target} declared \
             as {target_kind:?}"
        );
    }
}
