// SPDX-License-Identifier: CC0-1.0

//! The requirement a refusal of this service states at a COLLECTION member when one of its
//! ELEMENTS broke a constraint: the element shape's WHOLE declared set, read off this
//! service's own model at whatever depth that collection sits.
//!
//! THE RULE this module serves is the one [`crate::service::constraint_clauses`] states for
//! every grouped clause: a constraint broken by the elements of a collection is ONE validation
//! error about the COLLECTION member — no element position and no `member` step — and the
//! requirement it states is every constraint the ELEMENT shape declares, not only the one the
//! submitted value happened to break.
//!
//! WHY THE MODEL AND NOT THE SCHEMA: the shared grouping reads an element set off the
//! operation's input SCHEMAS, and a member schema carries its member's name and type rather
//! than its target shape's members — so that reading answers for a collection held as a
//! top-level member of an input and for nothing below it. A group-configuring request of this
//! service carries its collections several structures deep (a mixed instances policy's launch
//! template, the overrides on it, the instance requirements of one override), and the reading
//! here resolves the reported path against the model's own shape graph
//! (`service_common::validation_message::modelled_element_requirements`, over
//! `service_common::member_path`, the tree's one reading of a member path against a model),
//! which is a traversal through structures, lists and map entries alike — so the set is found
//! at whatever depth the offending collection sits, for every collection of every operation,
//! rather than for the members one report happened to cite. What is this service's own is only
//! what a service decides: the model it reads, the rendering of a `@pattern`
//! ([`crate::service::constraint_clauses::quoted_expression`]) and the ORDER a value set is
//! listed in.
//!
//! `None` — a member the model places no constrained element shape at, or places several whose
//! declarations disagree — leaves the clause exactly as the layer behind it worded it, which is
//! the fail-safe direction. An ENUMERATED element shape states the values it admits: Smithy
//! declares those as the target shape's own members rather than as a trait on it, so they are
//! read separately (`service_common::member_path::ModelledPaths::declared_enum_values`) and
//! listed in the order this service states EVERY value set in — the front door's table order,
//! which is `service_common`'s derivation and not restated here
//! ([`crate::service::enum_value_sets`]).

use std::sync::LazyLock;

use ::aws_smithy_schema_server::constraints::path;
use service_common::member_path::ModelledPaths;
use service_common::validation_message::{
    element_set_requirement, hashed_enum_order, modelled_element_requirements, requirement,
};
use smithy_server_runtime::ViolationKind;

/// This service's Smithy model: the one source for the constraints an element shape declares.
///
/// Embedded from the copy this crate's build script writes out of that file: the model's WIRE
/// FACTS, without the entries nothing here reads, carried as one DEFLATE stream and inflated
/// on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-autoscaling-autoscaling-2011-01-01.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], which every element path is read against. Built once:
/// the model is a compile-time constant, so the answer cannot change while the process runs.
static MODELLED_PATHS: LazyLock<ModelledPaths> =
    LazyLock::new(|| ModelledPaths::from_model(MODEL_JSON.as_str()));

/// The requirement a clause states at the collection member `collection` for a constraint its
/// ELEMENTS broke, or `None` when this model declares no constrained element shape there.
///
/// `collection` is the dotted member path the validating walk reports a collection at, which is
/// the offending element's path without its position and `member` step
/// (`service_common::validation::list_of_element`).
#[must_use]
pub(crate) fn element_set(collection: &str) -> Option<String> {
    let requirements = element_requirements(collection)?;
    Some(element_set_requirement(&requirements))
}

/// Every requirement the ELEMENT shape of `collection` declares, in the order a clause states
/// them, or `None` when it declares none.
///
/// The ORDER, the defaulting of a `@length` that states only a maximum and every sentence are
/// the tree's shared ones ([`modelled_element_requirements`], which reads this model's shape
/// graph), so a set read here and one the shared grouping reads off a schema cannot drift.
/// What stays this service's own is the rendering of a `@pattern`
/// ([`crate::service::constraint_clauses::quoted_expression`]) and the value SET an enumerated
/// element shape states.
fn element_requirements(collection: &str) -> Option<Vec<String>> {
    let mut requirements = modelled_element_requirements(
        &MODELLED_PATHS,
        collection,
        crate::service::constraint_clauses::quoted_expression,
    );
    // An enumerated element shape admits a value SET, which the model declares as that shape's
    // own members: stated in the order this service lists every value set in, so a set nested
    // in a collection clause reads exactly like one a reported member's clause carries.
    let element = format!("{collection}.{}", path::element(1));
    if let Some(values) = MODELLED_PATHS.declared_enum_values(&element) {
        let stated: Vec<String> = hashed_enum_order(&values)
            .into_iter()
            .map(::std::string::ToString::to_string)
            .collect();
        requirements.push(requirement(ViolationKind::EnumValue(stated)));
    }
    (!requirements.is_empty()).then_some(requirements)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the set is the ELEMENT shape's whole declared set, read off this service's own
    /// model at whatever depth the collection sits.
    ///
    /// One row per shape of collection the model declares: a list on an input's own members, a
    /// list inside a structure nested under the element of a list, a list whose elements
    /// declare nothing of their own, and a member the model does not place at all. Each row's
    /// declaration is named beside it, from `smithy_query(query="shape", shape="<Shape>")`.
    #[test]
    fn the_set_is_the_element_shapes_whole_declared_set() {
        // `AvailabilityZoneIds$member` targets `XmlStringMaxLen255`: `@length(1, 255)` and the
        // printable-XML expression.
        let xml_string_set = "Member must satisfy constraint: [Member must have length less \
                              than or equal to 255, Member must have length greater than or \
                              equal to 1, Member must satisfy regular expression pattern: \
                              [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\
                              \\n\\t]*]";
        // `AllowedInstanceTypes$member` targets `AllowedInstanceType`: `@length(1, 30)` and the
        // instance-type expression. `ExcludedInstanceTypes$member` declares the same bounds
        // over `ExcludedInstance`.
        let instance_type_set = "Member must satisfy constraint: [Member must have length less \
                                 than or equal to 30, Member must have length greater than or \
                                 equal to 1, Member must satisfy regular expression pattern: \
                                 [a-zA-Z0-9\\.\\*\\-]+]";
        let overrides = "mixedInstancesPolicy.launchTemplate.overrides.1.member";
        for (case, collection, expected) in [
            (
                "a list on the input's own members",
                "availabilityZoneIds",
                xml_string_set,
            ),
            (
                "a list of the same element shape on another input",
                "loadBalancerNames",
                xml_string_set,
            ),
            (
                "a list inside a structure under a list element",
                &format!("{overrides}.instanceRequirements.allowedInstanceTypes") as &str,
                instance_type_set,
            ),
            (
                "the other instance-type list of that same structure",
                &format!("{overrides}.instanceRequirements.excludedInstanceTypes") as &str,
                instance_type_set,
            ),
        ] {
            let stated = element_set(collection);
            assert_eq!(
                stated.as_deref(),
                Some(expected),
                "case {case:?}: expected the element shape's whole set for {collection:?}, got \
                 {stated:?}"
            );
        }

        for (case, collection) in [
            ("a member this model does not place", "notAMemberOfThisModel"),
            (
                "a member path the model places no element shape at",
                "autoScalingGroupName",
            ),
        ] {
            let stated = element_set(collection);
            assert_eq!(
                stated, None,
                "case {case:?}: expected no stated set for {collection:?}, got {stated:?}"
            );
        }
    }

    /// RULE: an ENUMERATED element shape states the values it admits, in the order this
    /// service lists every value set in.
    ///
    /// The rows span the enumerated element lists one set of instance requirements carries.
    /// The expected set of the first is written out as this service's recorded refusals list
    /// it, so the row cannot pass by re-using the implementation's own derivation; the others
    /// state the values their target declares (`smithy_query(query="shape", shape="<Shape>")`)
    /// in that same order.
    #[test]
    fn an_enumerated_element_shape_states_its_value_set() {
        let overrides = "mixedInstancesPolicy.launchTemplate.overrides.1.member";
        for (case, member, expected) in [
            (
                "the CPU manufacturers",
                "cpuManufacturers",
                "amazon-web-services, intel, amd, apple".to_string(),
            ),
            (
                "the instance generations",
                "instanceGenerations",
                hashed_enum_order(&["current", "previous"]).join(", "),
            ),
            (
                "the accelerator types",
                "acceleratorTypes",
                hashed_enum_order(&["gpu", "fpga", "inference"]).join(", "),
            ),
        ] {
            let requirement =
                format!("Member must satisfy constraint: [Member must satisfy enum value set: [{expected}]]");
            let stated = element_set(&format!("{overrides}.instanceRequirements.{member}"));
            assert_eq!(
                stated.as_deref(),
                Some(requirement.as_str()),
                "case {case:?}: expected the element shape's value set, got {stated:?}"
            );
        }
    }
}
