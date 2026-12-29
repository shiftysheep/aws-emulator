// SPDX-License-Identifier: CC0-1.0

//! WHICH members of this model declare a constraint at a UNION member, re-derived from the
//! model file.
//!
//! The rule under test: a member's `@length` and `@pattern` are rules about the REQUEST, and
//! the framework's validating walk applies neither at a union member — the schema generated for
//! one carries no constraint traits at all — so the service applies them itself from a table of
//! what the model declares there
//! (`crate::service::union_member_constraints::DECLARED_AT_UNION_MEMBERS`).
//!
//! That table is a transcription of the model, so this suite re-derives it FROM the model file
//! rather than trusting it: a union member the model constrains later, one whose bounds or
//! expression change, and one dropped from the table all fail here instead of silently reaching
//! a handler with the requirement unapplied.
//!
//! The derivation resolves each member's constraints the way Smithy states them — the traits on
//! the member itself, and otherwise those of the shape it targets — and reaches, besides a
//! union's own members, the ELEMENT shape of a collection-typed union member, whose
//! requirements go unapplied for the same reason: the walk reads an element's constraints off
//! the collection member it descended from, which under a union carries none.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::service::union_member_constraints::DECLARED_AT_UNION_MEMBERS;

/// This service's Smithy model, the same file the build reads its schemas from.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-agentregistrycontrol-agentregistrycontrol.json");

/// The Smithy trait ids of the two constraint traits a string or collection member carries.
const LENGTH_TRAIT: &str = "smithy.api#length";
const PATTERN_TRAIT: &str = "smithy.api#pattern";

/// What the model declares at one member, reduced to what the table states: the `@length`
/// bounds and the `@pattern` expression, exactly as the model writes them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Constraints {
    min_length: Option<i64>,
    max_length: Option<i64>,
    pattern: Option<String>,
}

impl Constraints {
    /// Whether the model states no requirement at all here.
    fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// The constraints `traits` states.
fn stated(traits: Option<&Value>) -> Constraints {
    let Some(traits) = traits else {
        return Constraints::default();
    };
    Constraints {
        min_length: traits[LENGTH_TRAIT]["min"].as_i64(),
        max_length: traits[LENGTH_TRAIT]["max"].as_i64(),
        pattern: traits[PATTERN_TRAIT].as_str().map(str::to_string),
    }
}

/// The constraints that apply to `member`: the ones stated on the member itself where it states
/// any, and otherwise the ones stated by the shape it targets — the resolution Smithy states for
/// a constraint trait, which a member may restate and override.
fn resolved(shapes: &serde_json::Map<String, Value>, member: &Value) -> Constraints {
    let own = stated(member.get("traits"));
    if !own.is_empty() {
        return own;
    }
    let target = member["target"].as_str().unwrap_or_default();
    stated(shapes.get(target).and_then(|shape| shape.get("traits")))
}

/// Every member of `model` whose requirements the framework's walk cannot reach because the
/// member sits at a UNION, by the absolute member id (`"ns#Shape$member"`) the model names it
/// with: a union's own constrained members, and the element shape of a collection-typed one.
fn unreachable_members(model: &Value) -> BTreeMap<String, Constraints> {
    let shapes = model["shapes"]
        .as_object()
        .expect("the model carries a shape map");
    let mut found = BTreeMap::new();
    for (shape_id, shape) in shapes {
        if shape["type"] != *"union" {
            continue;
        }
        let Some(members) = shape["members"].as_object() else {
            continue;
        };
        for (member_name, member) in members {
            let constraints = resolved(shapes, member);
            if constraints.is_empty() {
                continue;
            }
            found.insert(format!("{shape_id}${member_name}"), constraints);
            // A collection-typed union member also carries its element shape's requirements
            // past the walk, so the element's own member is part of the same table.
            let target = member["target"].as_str().unwrap_or_default();
            let Some(element) = shapes.get(target).and_then(|shape| shape.get("member")) else {
                continue;
            };
            let element_constraints = resolved(shapes, element);
            if !element_constraints.is_empty() {
                found.insert(format!("{target}$member"), element_constraints);
            }
        }
    }
    found
}

/// RULE: the table the service applies is exactly what this model declares at its union
/// members — no constrained member left out of it, none named that the model does not
/// constrain, and every bound and expression as the model writes it.
#[test]
fn the_applied_table_is_the_models_own_union_member_constraints() {
    let model: Value = serde_json::from_str(MODEL).expect("the model parses as JSON");
    let derived = unreachable_members(&model);
    let applied: BTreeSet<&str> = DECLARED_AT_UNION_MEMBERS
        .iter()
        .map(|(member, _)| *member)
        .collect();
    let declared: BTreeSet<&str> = derived.keys().map(String::as_str).collect();

    let missing: Vec<&&str> = declared.difference(&applied).collect();
    let extra: Vec<&&str> = applied.difference(&declared).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "case {:?}: the applied table must be the model's constrained union members; applied for \
         none of {missing:?}, applied for {extra:?} which the model does not constrain",
        "every constrained union member of the model"
    );
    assert!(
        !declared.is_empty(),
        "case {:?}: this model declares constraints at union members, got none derived",
        "the derivation itself"
    );

    for (member, applied) in DECLARED_AT_UNION_MEMBERS {
        let model_states = derived
            .get(*member)
            .unwrap_or_else(|| panic!("case {member:?}: the model states constraints for it"));
        assert_eq!(
            (
                applied.min_length,
                applied.max_length,
                applied.pattern.map(str::to_string)
            ),
            (
                model_states.min_length,
                model_states.max_length,
                model_states.pattern.clone()
            ),
            "case {member:?}: the applied requirements must be the model's own"
        );
    }
}
