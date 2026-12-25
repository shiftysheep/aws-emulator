// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT a clause states at a COLLECTION member for a constraint one of its
//! ELEMENTS broke: every requirement that member's element shape carries, and not only the
//! one the offending value happened to break.
//!
//! # The rule
//!
//! The framework's constraint walk checks a collection's element shape ON EACH ELEMENT and
//! reports the one constraint that failed at that element's own path
//! (`<collection>.<position>.member`). AWS reports such a failure ONCE, at the COLLECTION
//! member, with the element shape's WHOLE requirement set bracketed inside
//! `Member must satisfy constraint: [ … ]` — so a caller is told what every element of that
//! member has to satisfy rather than only what one value broke, and a request breaking two
//! of one element shape's constraints is still ONE validation error about one member. The
//! order inside the bracket is AWS's: the `@length` maximum, then its minimum, then the
//! numeric bounds the same way, then the expression, then an enumerated value set.
//!
//! The set cannot be read off the violations, which carry only the constraints that FAILED,
//! so it is read off the MODEL: codegen attaches a collection member's element constraints
//! to that member's own schema, and [`INPUT_SCHEMAS`] is where this service's operation
//! inputs are looked up. The reading, the order and the bracket itself are
//! `service_common`'s ([`element_constraint_set`], [`element_set_requirement`]), shared with
//! every other emulated service whose refusals show this form, so neither a requirement
//! sentence nor the bracket around it can drift per crate. The clause BUILT around the
//! requirement — which elements it quotes, and the envelope the clauses are counted in — is
//! this service's own dialect and stays in [`crate::service`].
//!
//! A member no handed-over shape declares an element constraint set for resolves nothing
//! here, and so does one TWO inputs declare with different element shapes — a refusal does
//! not say which operation it came from, so a guessed set would not be known to be true of
//! the request. Either way the clause states the one requirement the walk reported for the
//! operation that was called: the fallback is a clause with less in it, never a wrong one.
//!
//! # The requirement the model does not declare
//!
//! A refusal of one of this service's NAME members states an expression the model declares
//! no `@pattern` for ([`APPLICATION_NAME_PATTERN`]), beside that member's modelled bounds —
//! so the set of a collection carrying such a name states it too, last, where AWS states it
//! ([`MEMBERS_STATING_THE_EXPRESSION`]).
//!
//! # Why the member path is enough
//!
//! This model declares NO map shape (pinned by [`tests::this_model_declares_no_map_member`]),
//! so a path step `<member>.<position>.member` is a list's position and never an entry key a
//! caller chose: the member a set is read for is the path's own member, and nothing of the
//! request reaches this lookup.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;
use service_common::validation_message::{
    element_constraint_set, element_set_requirement, hashed_enum_order, requirement,
};
use smithy_server_runtime::ViolationKind;

use super::constraint_clauses::APPLICATION_NAME_PATTERN;

/// Every operation INPUT shape of this service, as the generated schema statics: the shapes
/// a collection member's element constraints are read off.
///
/// ALL of them, not the ones one refusal happened to cite: an element constraint set is a
/// property of an input shape, so leaving an operation out would word its collection clauses
/// with less than the model declares. Regenerate with
/// `grep -h 'types::[A-Z_]*_INPUT_SCHEMA' src/ops/*.rs`, which names exactly these statics;
/// [`tests::every_constrained_list_member_resolves_its_element_set`] fails when a list
/// member of this model resolves no set through them.
///
/// `ListAvailableSolutionStacks` is absent on purpose: its modelled input is
/// `smithy.api#Unit`, which declares no member at all and so can carry no collection.
const INPUT_SCHEMAS: &[&Schema] = {
    use crate::ops::types as t;
    &[
        t::ABORT_ENVIRONMENT_UPDATE_INPUT_SCHEMA,
        t::APPLY_ENVIRONMENT_MANAGED_ACTION_INPUT_SCHEMA,
        t::ASSOCIATE_ENVIRONMENT_OPERATIONS_ROLE_INPUT_SCHEMA,
        t::CHECK_DNS_AVAILABILITY_INPUT_SCHEMA,
        t::COMPOSE_ENVIRONMENTS_INPUT_SCHEMA,
        t::CREATE_APPLICATION_INPUT_SCHEMA,
        t::CREATE_APPLICATION_VERSION_INPUT_SCHEMA,
        t::CREATE_CONFIGURATION_TEMPLATE_INPUT_SCHEMA,
        t::CREATE_ENVIRONMENT_INPUT_SCHEMA,
        t::CREATE_PLATFORM_VERSION_INPUT_SCHEMA,
        t::CREATE_STORAGE_LOCATION_INPUT_SCHEMA,
        t::DELETE_APPLICATION_INPUT_SCHEMA,
        t::DELETE_APPLICATION_VERSION_INPUT_SCHEMA,
        t::DELETE_CONFIGURATION_TEMPLATE_INPUT_SCHEMA,
        t::DELETE_ENVIRONMENT_CONFIGURATION_INPUT_SCHEMA,
        t::DELETE_PLATFORM_VERSION_INPUT_SCHEMA,
        t::DESCRIBE_ACCOUNT_ATTRIBUTES_INPUT_SCHEMA,
        t::DESCRIBE_APPLICATIONS_INPUT_SCHEMA,
        t::DESCRIBE_APPLICATION_VERSIONS_INPUT_SCHEMA,
        t::DESCRIBE_CONFIGURATION_OPTIONS_INPUT_SCHEMA,
        t::DESCRIBE_CONFIGURATION_SETTINGS_INPUT_SCHEMA,
        t::DESCRIBE_ENVIRONMENTS_INPUT_SCHEMA,
        t::DESCRIBE_ENVIRONMENT_HEALTH_INPUT_SCHEMA,
        t::DESCRIBE_ENVIRONMENT_MANAGED_ACTIONS_INPUT_SCHEMA,
        t::DESCRIBE_ENVIRONMENT_MANAGED_ACTION_HISTORY_INPUT_SCHEMA,
        t::DESCRIBE_ENVIRONMENT_RESOURCES_INPUT_SCHEMA,
        t::DESCRIBE_EVENTS_INPUT_SCHEMA,
        t::DESCRIBE_INSTANCES_HEALTH_INPUT_SCHEMA,
        t::DESCRIBE_PLATFORM_VERSION_INPUT_SCHEMA,
        t::DISASSOCIATE_ENVIRONMENT_OPERATIONS_ROLE_INPUT_SCHEMA,
        t::LIST_PLATFORM_BRANCHES_INPUT_SCHEMA,
        t::LIST_PLATFORM_VERSIONS_INPUT_SCHEMA,
        t::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        t::REBUILD_ENVIRONMENT_INPUT_SCHEMA,
        t::REQUEST_ENVIRONMENT_INFO_INPUT_SCHEMA,
        t::RESTART_APP_SERVER_INPUT_SCHEMA,
        t::RETRIEVE_ENVIRONMENT_INFO_INPUT_SCHEMA,
        t::SWAP_ENVIRONMENT_CNAM_ES_INPUT_SCHEMA,
        t::TERMINATE_ENVIRONMENT_INPUT_SCHEMA,
        t::UPDATE_APPLICATION_INPUT_SCHEMA,
        t::UPDATE_APPLICATION_RESOURCE_LIFECYCLE_INPUT_SCHEMA,
        t::UPDATE_APPLICATION_VERSION_INPUT_SCHEMA,
        t::UPDATE_CONFIGURATION_TEMPLATE_INPUT_SCHEMA,
        t::UPDATE_ENVIRONMENT_INPUT_SCHEMA,
        t::UPDATE_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        t::VALIDATE_CONFIGURATION_SETTINGS_INPUT_SCHEMA,
    ]
};

/// The COLLECTION members whose requirement set states [`APPLICATION_NAME_PATTERN`] beside
/// the bounds the model declares, as the MODEL spells them.
///
/// OBSERVED, exactly as the expression itself is: the requirements a refusal of one of these
/// members brackets. Each carries a NAME this service composes a stored object's path out of
/// — an application's name, and the label of one of that application's versions — and a path
/// segment is the one place the separator cannot appear; the model carries the length bounds
/// alone, which is why the expression is listed here rather than read off the member.
///
/// Keyed by the member name rather than by the operation, so the expression is stated
/// wherever that member is carried.
const MEMBERS_STATING_THE_EXPRESSION: [&str; 2] = ["ApplicationNames", "VersionLabels"];

/// Whether the set stated at `collection` carries the expression beside its modelled bounds.
fn states_the_expression(collection: &str) -> bool {
    MEMBERS_STATING_THE_EXPRESSION
        .iter()
        // The member paths a clause is stated at are the spelling the framework's walk
        // builds ([`path::member`]), which is what `collection` arrives as.
        .any(|member| path::member(member) == collection)
}

/// The requirement a clause stated at the collection member `collection` nests — the element
/// shape's whole requirement set, bracketed — or `None` when no input shape of this service
/// declares an element constraint set for that member.
///
/// An enumerated element type's value set is listed in the order THIS front door lists one
/// ([`hashed_enum_order`]), the same order a clause about a scalar member of that type
/// states, so one type's values cannot be published two ways.
pub fn stated_element_set(collection: &str) -> Option<String> {
    let declared = element_constraint_set(INPUT_SCHEMAS, collection)?;
    let mut requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| match kind {
            ViolationKind::EnumValue(values) => requirement(ViolationKind::EnumValue(
                hashed_enum_order(&values)
                    .into_iter()
                    .map(::std::string::ToString::to_string)
                    .collect(),
            )),
            other => requirement(other),
        })
        .collect();
    if states_the_expression(collection) {
        requirements.push(requirement(ViolationKind::Pattern(
            APPLICATION_NAME_PATTERN.to_string(),
        )));
    }
    Some(element_set_requirement(&requirements))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's own Smithy model, as the shape map a member's target is read from.
    /// Read at test time rather than embedded: no non-test build needs the JSON.
    fn model() -> ::serde_json::Value {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        ::serde_json::from_str(&text).expect("a Smithy JSON AST model")
    }

    /// RULE: the set a clause nests is the element shape's WHOLE declared set, in AWS's
    /// order, and not the constraint one value happened to break.
    ///
    /// The rows span what the rule generalises over: the constraint CLASS the element shape
    /// declares (a `@length` pair, an enumerated value set), the bounds themselves, the two
    /// kinds of member a set is stated at (one whose set is the model's alone, and one that
    /// also states the expression), and the members this model declares no set for.
    #[test]
    fn a_collection_members_set_states_every_requirement_its_element_shape_carries() {
        // (case, the member path a clause is stated at, the set it nests)
        //
        // Source for every bound: the element shape's own `@length`
        // (smithy_query shape="VersionLabel,EnvironmentName,TagKey,ApplicationName").
        let rows: [(&str, &str, Option<&str>); 8] = [
            (
                "a list of version labels, which also states the expression",
                "versionLabels",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 100, Member must have length greater than or equal to 1, Member must \
                     satisfy regular expression pattern: [^/]+]",
                ),
            ),
            (
                "a list of environment names",
                "environmentNames",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 40, Member must have length greater than or equal to 4]",
                ),
            ),
            (
                "a list of tag keys",
                "tagsToRemove",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 128, Member must have length greater than or equal to 1]",
                ),
            ),
            (
                "a list of application names, which also states the expression",
                "applicationNames",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 100, Member must have length greater than or equal to 1, Member must \
                     satisfy regular expression pattern: [^/]+]",
                ),
            ),
            ("a scalar member", "versionLabel", None),
            ("a list of unconstrained strings", "environmentIds", None),
            // Two inputs of this model declare `AttributeNames`, each targeting a list of a
            // DIFFERENT enumerated type (`EnvironmentHealthAttributes`,
            // `InstancesHealthAttributes`), so no one set is true of every request carrying
            // that member and the clause keeps the requirement the walk reported for the
            // operation that was called.
            ("a member two inputs declare differently", "attributeNames", None),
            ("a member no shape of this model declares", "nonesuch", None),
        ];
        for (case, collection, expected) in rows {
            let stated = stated_element_set(collection);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected the set {expected:?} at {collection:?}, got {stated:?}"
            );
        }
    }

    /// GUARD on [`INPUT_SCHEMAS`]: every list member an operation INPUT of this model
    /// declares whose ELEMENT shape carries a constraint of its own resolves a set — unless
    /// two inputs declare that member name with DIFFERENT element shapes, where the set is
    /// not a property of the member path at all and the clause keeps the requirement the
    /// walk reported for the operation that was actually called.
    ///
    /// The members come from the MODEL rather than from a second hand-written list, so an
    /// input left out of [`INPUT_SCHEMAS`] fails here instead of silently falling back to the
    /// one constraint a request happened to break.
    #[test]
    fn every_constrained_list_member_resolves_its_element_set() {
        let model = model();
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let inputs: Vec<&str> = shapes
            .values()
            .filter(|shape| shape["type"] == "operation")
            .filter_map(|operation| operation["input"]["target"].as_str())
            .collect();

        // The member path a clause is stated at -> the element shapes the inputs declaring
        // that member name carry.
        let mut constrained: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
            std::collections::BTreeMap::new();
        for input in inputs {
            let Some(members) = shapes.get(input).and_then(|shape| shape["members"].as_object())
            else {
                continue;
            };
            for (name, member) in members {
                let Some(list) = shapes.get(member["target"].as_str().unwrap_or_default()) else {
                    continue;
                };
                if list["type"] != "list" {
                    continue;
                }
                let element = list["member"]["target"].as_str().unwrap_or_default();
                if shapes.get(element).is_some_and(declares_a_constraint) {
                    constrained
                        .entry(path::member(name))
                        .or_default()
                        .insert(element.to_string());
                }
            }
        }
        assert!(
            constrained.len() >= 5,
            "expected the model's lists of constrained elements, got {constrained:?}"
        );
        for (member, elements) in constrained {
            let stated = stated_element_set(&member);
            if elements.len() == 1 {
                assert!(
                    stated.is_some(),
                    "case {member:?}: expected its element constraint set to resolve — add the \
                     operation input declaring it to INPUT_SCHEMAS"
                );
                continue;
            }
            assert!(
                stated.is_none(),
                "case {member:?}: two inputs declare it with the element shapes {elements:?}, so \
                 no one set is true of every request carrying it, got {stated:?}"
            );
        }
    }

    /// Whether `shape` is one a request's element value is checked against: an enumerated
    /// type, whose admissible values are the constraint, or a shape carrying a constraint
    /// trait of its own.
    fn declares_a_constraint(shape: &::serde_json::Value) -> bool {
        if shape["type"] == "enum" {
            return true;
        }
        let Some(traits) = shape["traits"].as_object() else {
            return false;
        };
        [
            "smithy.api#length",
            "smithy.api#pattern",
            "smithy.api#range",
            "smithy.api#enum",
        ]
        .iter()
        .any(|id| traits.contains_key(*id))
    }

    /// GUARD on the reading above: this model declares no MAP, so a `<member>.<step>.member`
    /// path is a list POSITION and never an entry key a caller chose — which is what lets a
    /// set be looked up by the member path alone.
    #[test]
    fn this_model_declares_no_map_member() {
        let model = model();
        let maps: Vec<&String> = model["shapes"]
            .as_object()
            .expect("the model's shapes")
            .iter()
            .filter(|(_, shape)| shape["type"] == "map")
            .map(|(id, _)| id)
            .collect();
        assert!(
            maps.is_empty(),
            "expected no map shape in this model, got {maps:?}: a map member's VALUE set is \
             stated with its own sentence, so the lookup above would have to tell the two apart"
        );
    }
}
