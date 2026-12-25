// SPDX-License-Identifier: CC0-1.0

//! Where this front door states a constraint one ELEMENT of a list broke, and what that
//! clause says.
//!
//! The framework's validating walk checks a list's element shape on each element and reports
//! the violation AT that element — `<list>.<1-based position>.member` — naming the one
//! requirement that failed. This service's recorded refusals state such a violation at the
//! LIST the element belongs to: the member path carries no position and no collection step,
//! the value is the whole collection the request carried rendered in brackets, and the
//! requirement is EVERY constraint the element shape declares, nested inside
//! `Member must satisfy constraint: [ … ]`. So one offending element and two are one
//! validation error about one member, and a caller reading the path is pointed at the field
//! it sent.
//!
//! Nothing of the sentence is spelled here. The grouping, the element sets, each clause and
//! the envelope come from the shared home for boundary-refusal wording
//! ([`::service_common::validation_message`]); the collection a grouped clause quotes is read
//! off the request by the wrapper that holds it
//! ([`::service_common::quoted_refusals::QuotedRefusals`], through
//! [`super::submitted_values`]), because no violation carries it and the framework's wording
//! seam is handed the violations alone. This module only answers two questions that are this
//! service's own: WHICH constraint set a collection of this model declares
//! ([`stated_element_set`]), and the ORDER an enumerated type's admissible values are listed
//! in wherever one appears ([`super::enum_value_sets`], applied to a grouped clause's nested
//! set as well, because that order belongs to the enumerated TYPE and not to a member, an
//! operation, a binding or a depth).

use ::aws_smithy_schema::Schema;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations,
    element_constraint_set, element_set_requirement, hashed_enum_order, in_hashed_enum_order,
    requirement,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// Every operation input shape of this service, which the element constraint sets of its
/// TOP-LEVEL collection members are read off: codegen attaches a collection member's element
/// constraints to that member's own schema, and a refusal carries only the constraints that
/// FAILED, so a set read off the violations would be missing the ones the value satisfied.
///
/// Every input, rather than the ones whose refusals a recording covers, because the rule is
/// the service's and not one operation's: a member path no shape here declares a collection
/// of constrained scalars at keeps the framework's own clause.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::ASSOCIATE_FIREWALL_RULE_GROUP_INPUT_SCHEMA,
    crate::ops::types::ASSOCIATE_RESOLVER_ENDPOINT_IP_ADDRESS_INPUT_SCHEMA,
    crate::ops::types::ASSOCIATE_RESOLVER_QUERY_LOG_CONFIG_INPUT_SCHEMA,
    crate::ops::types::ASSOCIATE_RESOLVER_RULE_INPUT_SCHEMA,
    crate::ops::types::BATCH_CREATE_FIREWALL_RULE_INPUT_SCHEMA,
    crate::ops::types::BATCH_DELETE_FIREWALL_RULE_INPUT_SCHEMA,
    crate::ops::types::BATCH_UPDATE_FIREWALL_RULE_INPUT_SCHEMA,
    crate::ops::types::CREATE_FIREWALL_DOMAIN_LIST_INPUT_SCHEMA,
    crate::ops::types::CREATE_FIREWALL_RULE_INPUT_SCHEMA,
    crate::ops::types::CREATE_FIREWALL_RULE_GROUP_INPUT_SCHEMA,
    crate::ops::types::CREATE_OUTPOST_RESOLVER_INPUT_SCHEMA,
    crate::ops::types::CREATE_RESOLVER_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::CREATE_RESOLVER_QUERY_LOG_CONFIG_INPUT_SCHEMA,
    crate::ops::types::CREATE_RESOLVER_RULE_INPUT_SCHEMA,
    crate::ops::types::DELETE_FIREWALL_DOMAIN_LIST_INPUT_SCHEMA,
    crate::ops::types::DELETE_FIREWALL_RULE_INPUT_SCHEMA,
    crate::ops::types::DELETE_FIREWALL_RULE_GROUP_INPUT_SCHEMA,
    crate::ops::types::DELETE_OUTPOST_RESOLVER_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOLVER_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOLVER_QUERY_LOG_CONFIG_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOLVER_RULE_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_FIREWALL_RULE_GROUP_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_RESOLVER_ENDPOINT_IP_ADDRESS_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_RESOLVER_QUERY_LOG_CONFIG_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_RESOLVER_RULE_INPUT_SCHEMA,
    crate::ops::types::GET_FIREWALL_CONFIG_INPUT_SCHEMA,
    crate::ops::types::GET_FIREWALL_DOMAIN_LIST_INPUT_SCHEMA,
    crate::ops::types::GET_FIREWALL_RULE_GROUP_INPUT_SCHEMA,
    crate::ops::types::GET_FIREWALL_RULE_GROUP_ASSOCIATION_INPUT_SCHEMA,
    crate::ops::types::GET_FIREWALL_RULE_GROUP_POLICY_INPUT_SCHEMA,
    crate::ops::types::GET_OUTPOST_RESOLVER_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_CONFIG_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_DNSSEC_CONFIG_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_QUERY_LOG_CONFIG_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_QUERY_LOG_CONFIG_ASSOCIATION_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_QUERY_LOG_CONFIG_POLICY_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_RULE_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_RULE_ASSOCIATION_INPUT_SCHEMA,
    crate::ops::types::GET_RESOLVER_RULE_POLICY_INPUT_SCHEMA,
    crate::ops::types::IMPORT_FIREWALL_DOMAINS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_CONFIGS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_DOMAIN_LISTS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_DOMAINS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_RULE_DOMAINS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_RULE_GROUP_ASSOCIATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_RULE_GROUPS_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_RULE_TYPES_INPUT_SCHEMA,
    crate::ops::types::LIST_FIREWALL_RULES_INPUT_SCHEMA,
    crate::ops::types::LIST_OUTPOST_RESOLVERS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_CONFIGS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_DNSSEC_CONFIGS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_ENDPOINT_IP_ADDRESSES_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_ENDPOINTS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_QUERY_LOG_CONFIG_ASSOCIATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_QUERY_LOG_CONFIGS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_RULE_ASSOCIATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOLVER_RULES_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::PUT_FIREWALL_RULE_GROUP_POLICY_INPUT_SCHEMA,
    crate::ops::types::PUT_RESOLVER_QUERY_LOG_CONFIG_POLICY_INPUT_SCHEMA,
    crate::ops::types::PUT_RESOLVER_RULE_POLICY_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_FIREWALL_CONFIG_INPUT_SCHEMA,
    crate::ops::types::UPDATE_FIREWALL_DOMAINS_INPUT_SCHEMA,
    crate::ops::types::UPDATE_FIREWALL_RULE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_FIREWALL_RULE_GROUP_ASSOCIATION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_OUTPOST_RESOLVER_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOLVER_CONFIG_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOLVER_DNSSEC_CONFIG_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOLVER_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOLVER_RULE_INPUT_SCHEMA,
];

/// The shapes this service's inputs carry as the ELEMENTS of a collection member, by the
/// member path the validating walk reports that collection at.
///
/// A member schema carries its own target shape's TYPE and not the members of the shape it
/// targets ([`::aws_smithy_schema::Schema::member_name`]), so a collection nested INSIDE a
/// structure element — `Filter$Values`, reported at `filters.<position>.member.values` — is
/// not reachable from the input shapes above and is read off the element shape's own schema
/// instead. One entry per structure a collection member of this model holds.
const ELEMENT_SHAPES: &[(&str, &Schema)] = &[("filters", crate::ops::types::FILTER_SCHEMA)];

/// `refusal` as this front door states it, asking `quoted_collection` for the collection a
/// grouped clause quotes — or `None` for anything that is not a constraint refusal (an
/// unauthenticated caller keeps the framework's 403 code and wording) and for one with no
/// clause to state.
pub(super) fn as_stated(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The one thing restated on a clause that is NOT grouped, applied before the grouping so
    // the two cannot disagree: the order an enumerated type's values are listed in.
    let restated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &Refusal::Invalid(restated),
        INPUT_SCHEMAS,
        // The `@pattern` of this service's clauses is the expression the MODEL writes, anchors
        // included, which is what the framework's own clause quotes.
        str::to_string,
        quoted_collection,
        // No member's value is withheld beyond the ones the validating walk itself withholds,
        // whose clause the framework already states without a value.
        |_| false,
        stated_element_set,
    )
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its ELEMENT shape declares, in the order AWS's element-constraint clauses state
/// them, with any enumerated value set listed in the order this front door lists one.
///
/// `None` for a member no shape of this model declares a collection of constrained scalars at,
/// which keeps the framework's own clause — the fail-safe direction.
fn stated_element_set(collection: &str) -> Option<String> {
    let declared = element_constraint_set(INPUT_SCHEMAS, collection)
        .or_else(|| nested_element_constraint_set(collection))?;
    let requirements: Vec<String> = declared.into_iter().map(as_this_front_door_states_it).collect();
    Some(element_set_requirement(&requirements))
}

/// One constraint of such a set as this front door states it: the framework's own sentence
/// for it ([`requirement`]), with an enumerated type's admissible values in the order the
/// table of those values is walked ([`::service_common::validation_message::hashed_enum_order`],
/// the same derivation [`super::enum_value_sets`] states a reported member's set in).
fn as_this_front_door_states_it(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::EnumValue(declared) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        )),
        other => requirement(other),
    }
}

/// The constraint set the ELEMENT shape of a collection nested inside a structure element
/// declares — the collection `filters.<position>.member.values` names, and any other this
/// model grows ([`ELEMENT_SHAPES`]).
fn nested_element_constraint_set(collection: &str) -> Option<Vec<ViolationKind>> {
    let (element, member) = collection.rsplit_once('.')?;
    let holding = ::service_common::validation::list_of_element(element)?;
    let shape = ELEMENT_SHAPES
        .iter()
        .find_map(|(named, shape)| (*named == holding).then_some(*shape))?;
    element_constraint_set(&[shape], member)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The violation the framework's walk hands over for a value at `path` that broke the
    /// `@length` maximum `max`.
    fn too_long(path: &str, max: i64, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(max),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: a constraint broken by a scalar ELEMENT of a list is stated at the LIST, quoting
    /// the collection the request carried and nesting every requirement the element shape
    /// declares.
    ///
    /// The rows span what the rule generalises over: a list at a TOP-LEVEL member and one
    /// nested inside a structure element, each at the first element position and at a later
    /// one, and the element shape's own declared bounds, which differ between the two.
    #[test]
    fn an_element_constraint_is_stated_at_its_own_collection() {
        // (case, the path the walk reported, the collection the request carried, the clause)
        let rows = [
            (
                "the first element of a top-level list",
                "domains.1.member",
                "[over.example.test]",
                "Value '[over.example.test]' at 'domains' failed to satisfy constraint: Member \
                 must satisfy constraint: [Member must have length less than or equal to 255, \
                 Member must have length greater than or equal to 1]",
            ),
            (
                "a later element of that list",
                "domains.3.member",
                "[a.example.test, b.example.test, over.example.test]",
                "Value '[a.example.test, b.example.test, over.example.test]' at 'domains' failed \
                 to satisfy constraint: Member must satisfy constraint: [Member must have length \
                 less than or equal to 255, Member must have length greater than or equal to 1]",
            ),
            (
                "an element of a list inside a structure element",
                "filters.1.member.values.1.member",
                "[vpc-over]",
                "Value '[vpc-over]' at 'filters.1.member.values' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must have length less than or equal to \
                 600, Member must have length greater than or equal to 1]",
            ),
            (
                "an element of that list under a later structure element",
                "filters.2.member.values.2.member",
                "[vpc-kept, vpc-over]",
                "Value '[vpc-kept, vpc-over]' at 'filters.2.member.values' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less than \
                 or equal to 600, Member must have length greater than or equal to 1]",
            ),
        ];

        for (case, path, collection, expected) in rows {
            let stated = as_stated(
                &Refusal::Invalid(vec![too_long(path, 255, "over.example.test")]),
                &|member| {
                    path.starts_with(member)
                        .then(|| collection.to_string())
                },
            )
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.message,
                format!("1 validation error detected: {expected}"),
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: two elements of ONE collection are ONE validation error — the clause names the
    /// member, the collection and the whole set, however many of its elements were at fault.
    #[test]
    fn two_offending_elements_of_one_list_are_one_error() {
        let stated = as_stated(
            &Refusal::Invalid(vec![
                too_long("domains.1.member", 255, "first.example.test"),
                too_long("domains.2.member", 255, "second.example.test"),
            ]),
            &|member| (member == "domains").then(|| "[first, second]".to_string()),
        )
        .expect("a constraint refusal must be stated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value '[first, second]' at 'domains' failed to satisfy \
             constraint: Member must satisfy constraint: [Member must have length less than or \
             equal to 255, Member must have length greater than or equal to 1]",
            "two offending elements of one list are one clause, got {:?}",
            stated.message
        );
    }

    /// RULE: a violation that is not a scalar element's keeps the framework's own clause, and
    /// a refusal that is not a constraint refusal keeps the framework's own answer.
    #[test]
    fn only_a_collection_element_is_restated() {
        let member = too_long("name", 64, "a-name");
        let stated = as_stated(&Refusal::Invalid(vec![member.clone()]), &|_| None)
            .expect("a constraint refusal must be stated");
        assert_eq!(
            stated.message,
            format!("1 validation error detected: {}", member.message()),
            "a top-level member keeps the framework's clause, got {:?}",
            stated.message
        );
        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "an unauthenticated caller keeps the framework's own refusal"
        );
    }
}
