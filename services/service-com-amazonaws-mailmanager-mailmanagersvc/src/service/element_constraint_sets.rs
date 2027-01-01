// SPDX-License-Identifier: CC0-1.0

//! The requirement a refusal of this service states at a COLLECTION member when one of its
//! ELEMENTS broke a constraint: the element shape's WHOLE declared set, read off this service's
//! own model at whatever depth that collection sits.
//!
//! RULE: a constraint broken by the elements of a collection is ONE clause about the COLLECTION
//! member, and the requirement it states is EVERY constraint the element shape declares — not only
//! the one the submitted value happened to break.
//!
//! WHY THE MODEL AND NOT THE SCHEMA: the shared grouping reads an element set off the operation's
//! input SCHEMAS, and a member schema carries its member's own name and type rather than its target
//! shape's members — so that reading answers for a collection held as a TOP-LEVEL member of an
//! input and for nothing below it. Every constrained collection of this service sits inside
//! structures the request nests (a rule condition's values, a policy statement's condition values),
//! so the reading here resolves the reported path against the model's own shape graph
//! (`service_common::validation_message::modelled_element_requirements`, over
//! `service_common::member_path`, the tree's one reading of a member path against a model), a
//! traversal through structures, unions, lists and map entries alike — so the set is found at
//! whatever depth the offending collection sits, for every collection of every operation, rather
//! than for the members one report happened to cite.
//!
//! What is this service's own is only what a service decides: the model it reads, the rendering of
//! a `@pattern` (`::service_common::validation::unanchored`) and the ORDER a value set is stated in
//! (`::service_common::validation_message::hashed_enum_order`, the walk
//! [`super::constraint_refusal`] states every value set of this service through). The ORDER the
//! requirements are stated in, the defaulting of a `@length` that declares only a maximum and every
//! requirement sentence are the tree's shared ones, so a set read here and one the shared grouping
//! reads off a schema cannot drift.
//!
//! `None` — a member the model places no constrained element shape at, or places several whose
//! declarations disagree — leaves the clause exactly as the layer behind it worded it, which is the
//! fail-safe direction. An ENUMERATED element shape states the values it admits: Smithy declares
//! those as the target shape's own members rather than as a trait on it, so they are read
//! separately (`service_common::member_path::ModelledPaths::declared_enum_values`) and stated in
//! that same order.

use std::sync::LazyLock;

use ::aws_smithy_schema_server::constraints::path;
use ::service_common::member_path::ModelledPaths;
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    element_set_requirement, hashed_enum_order, modelled_element_requirements, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// This service's Smithy model: the one source for the constraints an element shape declares.
///
/// Embedded from the copy this crate's build script writes out of that file: the model's WIRE
/// FACTS, without the entries nothing here reads, carried as one DEFLATE stream and inflated on the
/// first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-mailmanager-mailmanagersvc.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], which every element path is read against. Built once: the
/// model is a compile-time constant, so the answer cannot change while the process runs.
static MODELLED_PATHS: LazyLock<ModelledPaths> =
    LazyLock::new(|| ModelledPaths::from_model(MODEL_JSON.as_str()));

/// The requirement a clause states at the collection member `collection` for a constraint its
/// ELEMENTS broke, or `None` when this model declares no constrained element shape there.
///
/// `collection` is the dotted member path the validating walk reports a collection at, which is the
/// offending element's path without its position and `member` step
/// (`service_common::validation::list_of_element`).
pub(super) fn element_set(collection: &str) -> Option<String> {
    let requirements = element_requirements(collection)?;
    Some(element_set_requirement(&requirements))
}

/// Every requirement the ELEMENT shape of `collection` declares, in the order a clause states them,
/// or `None` when it declares none.
fn element_requirements(collection: &str) -> Option<Vec<String>> {
    let mut requirements = modelled_element_requirements(&MODELLED_PATHS, collection, unanchored);
    // An enumerated element shape admits a value SET, which the model declares as that shape's own
    // members: stated in the order this service states EVERY value set in, so a set nested in a
    // collection clause reads exactly like one a reported member's clause carries.
    let element = path::join(&[collection.to_string(), path::element(1)]);
    if let Some(declared) = MODELLED_PATHS.declared_enum_values(&element) {
        let stated: Vec<String> = hashed_enum_order(&declared)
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

    /// The expression `Ipv6Cidr` declares, as the MODEL writes it
    /// (`smithy_query(query="shape", shape="Ipv6Cidr")`) — anchored, which is how every `@pattern`
    /// of this model is written and not how a clause quotes one.
    const IPV6_CIDR_PATTERN: &str = "^(([0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,7}:|([0-9a-fA-F]{1,4}:){1,6}:[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,5}(:[0-9a-fA-F]{1,4}){1,2}|([0-9a-fA-F]{1,4}:){1,4}(:[0-9a-fA-F]{1,4}){1,3}|([0-9a-fA-F]{1,4}:){1,3}(:[0-9a-fA-F]{1,4}){1,4}|([0-9a-fA-F]{1,4}:){1,2}(:[0-9a-fA-F]{1,4}){1,5}|[0-9a-fA-F]{1,4}:((:[0-9a-fA-F]{1,4}){1,6})|:((:[0-9a-fA-F]{1,4}){1,7}|:))\\/(12[0-8]|1[0-1][0-9]|[1-9][0-9]|[0-9])$";

    /// The expression `Ipv4Cidr` declares, from the same reading of the model.
    const IPV4_CIDR_PATTERN: &str = "^((25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\\.){3}(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)/([0-9]|[12][0-9]|3[0-2])$";

    /// The expression `RuleIpValueList$member` declares, from the same reading.
    const RULE_IP_VALUE_PATTERN: &str = "^(([0-9]|.|:|/)*)$";

    /// RULE: the set is the ELEMENT shape's whole declared set, read off this service's own model
    /// at whatever depth the collection sits.
    ///
    /// The rows span the shapes of collection this model declares a constrained element shape for:
    /// one whose `@length` states only a maximum, one that declares both bounds, one that declares
    /// a `@pattern` alone, and each reached through a different structure — a traffic policy's
    /// statement conditions and a rule set's rule conditions, both nested under two lists and a
    /// union. Each row's declaration is named beside it, from
    /// `smithy_query(query="shape", shape="<Shape>")`.
    #[test]
    fn the_set_is_the_element_shapes_whole_declared_set() {
        let statement = "policyStatements.1.member.conditions.1.member";
        let rule = "rules.1.member.conditions.1.member";
        for (case, collection, expected) in [
            (
                // `Ipv6Cidrs$member` targets `Ipv6Cidr`: `@length(max 49)` — a `@length` with no
                // declared minimum bounds the value at `0` — and the CIDR expression.
                "an IPv6 CIDR list two lists and a union deep",
                format!("{statement}.ipv6Expression.values"),
                format!(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 49, Member must have length greater than or equal to 0, Member must \
                     satisfy regular expression pattern: {}]",
                    unanchored(IPV6_CIDR_PATTERN)
                ),
            ),
            (
                // `Ipv4Cidrs$member` targets `Ipv4Cidr`, which declares the expression alone.
                "an IPv4 CIDR list, whose element shape declares a pattern and no bound",
                format!("{statement}.ipExpression.values"),
                format!(
                    "Member must satisfy constraint: [Member must satisfy regular expression \
                     pattern: {}]",
                    unanchored(IPV4_CIDR_PATTERN)
                ),
            ),
            (
                // `RuleIpValueList$member` declares `@length(1, 43)` and its own expression.
                "a rule's IP value list, whose element shape declares both length bounds",
                format!("{rule}.ipExpression.values"),
                format!(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 43, Member must have length greater than or equal to 1, Member must \
                     satisfy regular expression pattern: {}]",
                    unanchored(RULE_IP_VALUE_PATTERN)
                ),
            ),
        ] {
            let stated = element_set(&collection);
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the element shape's whole set for {collection:?}, got \
                 {stated:?}"
            );
        }

        for (case, collection) in [
            ("a member this model does not place", "notAMemberOfThisModel"),
            (
                "a member path the model places no collection at",
                "trafficPolicyName",
            ),
        ] {
            let stated = element_set(collection);
            assert_eq!(
                stated, None,
                "case {case:?}: expected no stated set for {collection:?}, got {stated:?}"
            );
        }
    }

    /// RULE: an ENUMERATED element shape states the values it admits, in the order this service
    /// states every value set in.
    ///
    /// The DMARC row states the set as this service's recorded refusal of a value outside it lists
    /// it, written out rather than derived, so the row cannot pass by re-using the implementation's
    /// own derivation; the other row states the values its target declares
    /// (`smithy_query(query="shape", shape="RuleVerdict")`) in that same order.
    #[test]
    fn an_enumerated_element_shape_states_its_value_set() {
        let condition = "rules.1.member.conditions.1.member";
        for (case, collection, expected) in [
            (
                "the DMARC policies, as the recorded refusal of one outside the set lists them",
                format!("{condition}.dmarcExpression.values"),
                "Member must satisfy constraint: [Member must satisfy enum value set: \
                 [QUARANTINE, NONE, REJECT]]"
                    .to_string(),
            ),
            (
                "the verdicts, in that same order",
                format!("{condition}.verdictExpression.values"),
                format!(
                    "Member must satisfy constraint: [Member must satisfy enum value set: [{}]]",
                    hashed_enum_order(&["PASS", "FAIL", "GRAY", "PROCESSING_FAILED"]).join(", ")
                ),
            ),
        ] {
            let stated = element_set(&collection);
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the element shape's value set for {collection:?}, got \
                 {stated:?}"
            );
        }
    }
}
