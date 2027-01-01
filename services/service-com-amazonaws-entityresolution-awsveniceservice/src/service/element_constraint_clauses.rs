// SPDX-License-Identifier: CC0-1.0

//! Where this service states a constraint one ELEMENT of a collection broke, and what that
//! clause says.
//!
//! The framework's validating walk checks a list's element shape on each element and reports
//! the violation AT that element — `<list>.<1-based position>.member` — naming the one
//! requirement that failed. This service's recorded refusals state such a violation at the
//! COLLECTION the element belongs to: the member path carries no position and no collection
//! step, the value is the whole collection the request carried rendered in brackets, and the
//! requirement is EVERY constraint the element shape declares, nested inside
//! `Member must satisfy constraint: [ … ]`. So one offending element and two are one
//! validation error about one member, and a caller reading the path is pointed at the field
//! it sent.
//!
//! Nothing of the sentence is spelled here. The grouping, the element sets, each clause and
//! the envelope come from the shared home for boundary-refusal wording
//! ([`::service_common::validation_message`]); the collection a grouped clause quotes is read
//! off the request by the wrapper that holds it
//! ([`::service_common::quoted_refusals::QuotedRefusals`], through [`super::quoted_values`]),
//! because no violation carries it and the framework's wording seam is handed the violations
//! alone. This module answers only what is this service's own: WHICH constraint set a
//! collection of this model declares ([`stated_element_set`]), the expression a `@pattern`
//! requirement quotes (the model's without its `^`…`$` pair, the same rendering
//! [`super::as_this_service_states_it`] applies to a clause stated at the member itself), and
//! the ORDER an enumerated type's admissible values are listed in — applied to a grouped
//! clause's nested set as well, because that order belongs to the enumerated TYPE and not to
//! a member, an operation, a binding or a depth.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::unanchored;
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
    crate::ops::types::ADD_POLICY_STATEMENT_INPUT_SCHEMA,
    crate::ops::types::BATCH_DELETE_UNIQUE_ID_INPUT_SCHEMA,
    crate::ops::types::CREATE_ID_MAPPING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::CREATE_ID_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::CREATE_MATCHING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::CREATE_SCHEMA_MAPPING_INPUT_SCHEMA,
    crate::ops::types::DELETE_ID_MAPPING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::DELETE_ID_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::DELETE_MATCHING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::DELETE_POLICY_STATEMENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_SCHEMA_MAPPING_INPUT_SCHEMA,
    crate::ops::types::GENERATE_MATCH_ID_INPUT_SCHEMA,
    crate::ops::types::GET_ID_MAPPING_JOB_INPUT_SCHEMA,
    crate::ops::types::GET_ID_MAPPING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::GET_ID_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::GET_MATCH_ID_INPUT_SCHEMA,
    crate::ops::types::GET_MATCHING_JOB_INPUT_SCHEMA,
    crate::ops::types::GET_MATCHING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::GET_POLICY_INPUT_SCHEMA,
    crate::ops::types::GET_PROVIDER_SERVICE_INPUT_SCHEMA,
    crate::ops::types::GET_SCHEMA_MAPPING_INPUT_SCHEMA,
    crate::ops::types::LIST_ID_MAPPING_JOBS_INPUT_SCHEMA,
    crate::ops::types::LIST_ID_MAPPING_WORKFLOWS_INPUT_SCHEMA,
    crate::ops::types::LIST_ID_NAMESPACES_INPUT_SCHEMA,
    crate::ops::types::LIST_MATCHING_JOBS_INPUT_SCHEMA,
    crate::ops::types::LIST_MATCHING_WORKFLOWS_INPUT_SCHEMA,
    crate::ops::types::LIST_PROVIDER_SERVICES_INPUT_SCHEMA,
    crate::ops::types::LIST_SCHEMA_MAPPINGS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::PUT_POLICY_INPUT_SCHEMA,
    crate::ops::types::START_ID_MAPPING_JOB_INPUT_SCHEMA,
    crate::ops::types::START_MATCHING_JOB_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ID_MAPPING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ID_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_MATCHING_WORKFLOW_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SCHEMA_MAPPING_INPUT_SCHEMA,
];

/// The shapes this service's inputs carry as the ELEMENTS of a collection member, by the name
/// of the member that holds them.
///
/// A member schema carries its own target shape's TYPE and not the members of the shape it
/// targets ([`::aws_smithy_schema::Schema::member_name`]), so a collection nested INSIDE a
/// structure element — `Rule$matchingKeys`, reported under
/// `<…>.rules.<position>.member.matchingKeys` — is not reachable from the input shapes above
/// and is read off the element shape's own schema instead. One entry per structure that a
/// collection member of this model holds and that declares a collection of its own; the
/// holding member is matched by its NAME, because the same `rules` list is reached at four
/// different paths (a matching workflow's, an ID mapping workflow's, an ID namespace's and
/// an update of each) and the element shape is the same at every one of them.
const ELEMENT_SHAPES: &[(&str, &Schema)] = &[("rules", crate::ops::types::RULE_SCHEMA)];

/// `refusal` as this service states it, asking `quoted_collection` for the collection a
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
        // The expression a `@pattern` requirement of this service quotes: the model's text
        // without the `^`…`$` pair it wraps the published expression in.
        unanchored,
        quoted_collection,
        // No member's value is withheld beyond the ones the validating walk itself withholds,
        // whose clause the framework already states without a value.
        |_| false,
        stated_element_set,
    )
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its ELEMENT shape declares, in the order AWS's element-constraint clauses
/// state them, with a `@pattern` quoted and any enumerated value set listed as this service
/// states them at a member of its own, and the element's PRESENCE stated last — an element of
/// a list the model does not mark `@sparse` cannot be null, so the set a clause nests states
/// that requirement beside the constraints on the value.
///
/// `None` for a member no shape of this model declares a collection of constrained scalars at,
/// which keeps the framework's own clause — the fail-safe direction.
fn stated_element_set(collection: &str) -> Option<String> {
    let declared = element_constraint_set(INPUT_SCHEMAS, collection)
        .or_else(|| nested_element_constraint_set(collection))?;
    let requirements: Vec<String> = declared
        .into_iter()
        .chain([ViolationKind::MissingRequiredMember])
        .map(as_this_service_states_it)
        .collect();
    Some(element_set_requirement(&requirements))
}

/// One constraint of such a set as this service states it: the framework's own sentence for it
/// ([`requirement`]), with a `@pattern`'s expression unanchored and an enumerated type's
/// admissible values in the order the table of those values is walked — the same two
/// renderings [`super::as_this_service_states_it`] applies to a clause stated at the member
/// itself, so a nested set and a reported member cannot state one constraint two ways.
fn as_this_service_states_it(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::EnumValue(declared) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        )),
        ViolationKind::Pattern(declared) => {
            requirement(ViolationKind::Pattern(unanchored(&declared)))
        }
        other => requirement(other),
    }
}

/// The constraint set the ELEMENT shape of a collection nested inside a structure element
/// declares — the `matchingKeys` of one `Rule` of a rules list, and any other this model grows
/// ([`ELEMENT_SHAPES`]).
fn nested_element_constraint_set(collection: &str) -> Option<Vec<ViolationKind>> {
    let (element, member) = collection.rsplit_once('.')?;
    let holding = ::service_common::validation::list_of_element(element)?;
    let holding = holding.rsplit('.').next()?;
    let shape = ELEMENT_SHAPES
        .iter()
        .find_map(|(named, shape)| (*named == holding).then_some(*shape))?;
    element_constraint_set(&[shape], member)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The violation the framework's walk hands over for a value at `path` outside the
    /// `@pattern` `regex`.
    fn off_pattern(path: &str, regex: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(regex.to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The `@pattern` and `@length` the `MatchingKeys` element shape declares
    /// (`smithy_query(query="shape",shape="MatchingKeys")`: `AttributeName`, `@length` max
    /// 255, `@pattern ^[a-zA-Z_0-9- ]*$`), as a grouped clause states the set.
    const MATCHING_KEY_SET: &str = "Member must satisfy constraint: [Member must have length \
                                    less than or equal to 255, Member must have length greater \
                                    than or equal to 0, Member must satisfy regular expression \
                                    pattern: [a-zA-Z_0-9- ]*, Member must not be null]";

    /// RULE: a constraint broken by a scalar ELEMENT of a collection is stated at the
    /// COLLECTION, quoting what the request carried and nesting every requirement the element
    /// shape declares, with the `@pattern` of that set unanchored like every other.
    ///
    /// The rows span what the rule generalises over: the operation whose input carries the
    /// collection, the position of the offending element, and the depth of the collection —
    /// one nested inside a structure element of a list, reached at two of the paths this
    /// model gives it.
    #[test]
    fn an_element_constraint_is_stated_at_its_own_collection() {
        // (case, the path the walk reported, the collection the request carried, the member
        // path the clause names)
        let rows = [
            (
                "a matching workflow's first matching key",
                "resolutionTechniques.ruleBasedProperties.rules.1.member.matchingKeys.1.member",
                "[e-mail.key_1]",
                "resolutionTechniques.ruleBasedProperties.rules.1.member.matchingKeys",
            ),
            (
                "a later matching key of a later rule",
                "resolutionTechniques.ruleBasedProperties.rules.3.member.matchingKeys.2.member",
                "[full name, e-mail.key_1]",
                "resolutionTechniques.ruleBasedProperties.rules.3.member.matchingKeys",
            ),
            (
                "an ID mapping workflow's matching key, the same list at another path",
                "idMappingTechniques.ruleBasedProperties.rules.1.member.matchingKeys.1.member",
                "[e-mail.key_1]",
                "idMappingTechniques.ruleBasedProperties.rules.1.member.matchingKeys",
            ),
        ];

        for (case, path, collection, member) in rows {
            let stated = as_stated(
                &Refusal::Invalid(vec![off_pattern(
                    path,
                    "^[a-zA-Z_0-9- ]*$",
                    "e-mail.key_1",
                )]),
                &|asked| (asked == member).then(|| collection.to_string()),
            )
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.message,
                format!(
                    "1 validation error detected: Value '{collection}' at '{member}' failed to \
                     satisfy constraint: {MATCHING_KEY_SET}"
                ),
                "case {case:?}: got {:?}",
                stated.message
            );
        }
    }

    /// RULE: two offending elements of ONE collection are ONE validation error — the clause
    /// names the member, the collection and the whole set, however many of its elements were
    /// at fault.
    #[test]
    fn two_offending_elements_of_one_collection_are_one_error() {
        let member = "resolutionTechniques.ruleBasedProperties.rules.1.member.matchingKeys";
        let stated = as_stated(
            &Refusal::Invalid(vec![
                off_pattern(&format!("{member}.1.member"), "^[a-zA-Z_0-9- ]*$", "first.key"),
                off_pattern(&format!("{member}.2.member"), "^[a-zA-Z_0-9- ]*$", "second.key"),
            ]),
            &|asked| (asked == member).then(|| "[first.key, second.key]".to_string()),
        )
        .expect("a constraint refusal must be stated");
        assert_eq!(
            stated.message,
            format!(
                "1 validation error detected: Value '[first.key, second.key]' at '{member}' \
                 failed to satisfy constraint: {MATCHING_KEY_SET}"
            ),
            "two offending elements of one collection are one clause, got {:?}",
            stated.message
        );
    }

    /// RULE: a violation that is not a collection element's keeps the clause this service
    /// states at the member itself — the unanchored expression included — and a refusal that
    /// is not a constraint refusal keeps the framework's own answer.
    #[test]
    fn only_a_collection_element_is_grouped() {
        let stated = as_stated(
            &Refusal::Invalid(vec![off_pattern(
                "jobId",
                "^[a-f0-9]{32}$",
                "0123456789ABCDEF0123456789ABCDEF",
            )]),
            &|_| None,
        )
        .expect("a constraint refusal must be stated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value '0123456789ABCDEF0123456789ABCDEF' at 'jobId' \
             failed to satisfy constraint: Member must satisfy regular expression pattern: \
             [a-f0-9]{32}",
            "a member's own clause keeps its path and states the unanchored expression, got {:?}",
            stated.message
        );
        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "an unauthenticated caller keeps the framework's own refusal"
        );
    }
}
