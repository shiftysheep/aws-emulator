// SPDX-License-Identifier: CC0-1.0

//! Which member a constraint broken by one ELEMENT of a collection is stated at, and what
//! that clause's requirement reads as.
//!
//! The framework's validating walk checks a collection's element shape on each element and
//! reports the violation AT that element — `<collection>.<1-based position>.member` — naming
//! the ONE requirement that element missed. This service's refusals state such a violation at
//! the COLLECTION MEMBER instead: the member path carries no position and no collection step,
//! so it names the field the caller actually sent, and the requirement is EVERY constraint the
//! element shape declares, nested inside one bracketed set. One element breaking two of its
//! shape's constraints, and two offending elements of one collection, are therefore ONE
//! validation error about one member the model declares.
//!
//! Nothing of the sentence is spelled here: the nesting, each requirement and the order they
//! are stated in come from the shared home for boundary-refusal wording
//! ([`::service_common::validation_message`]). This module answers only what is this model's
//! own — WHICH shapes declare a collection a member path can name ([`DECLARING_SHAPES`]), read
//! off those shapes rather than listed per clause, because codegen attaches a collection
//! member's element constraints to that member's own schema and a refusal carries only the
//! constraints that FAILED.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::list_of_element;
use ::service_common::validation_message::{
    declares_map_member, element_constraint_set, element_set_requirement, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// The shapes a member path of this service can name a collection member of: every operation
/// input shape, and the structures those inputs NEST a collection on.
///
/// A member schema carries its own name, type and constraints rather than the members of the
/// shape it targets, so a collection declared on a nested structure
/// (`dataFilterExpression.costCategories.values`, `filters.<position>.member.value`) is not
/// reachable from the input that holds it and the declaring structure is handed over beside
/// the inputs. Every input is here rather than the ones whose refusals a recording covers: the
/// rule is this service's and not one operation's, and a member path no shape here declares a
/// collection of constrained scalars at keeps the framework's own clause.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::ASSOCIATE_CONTRACT_INPUT_SCHEMA,
    crate::ops::types::ASSOCIATE_SOURCE_VIEWS_INPUT_SCHEMA,
    crate::ops::types::CANCEL_CONTRACTUAL_INVESTMENT_ATTESTATION_INPUT_SCHEMA,
    crate::ops::types::CREATE_BILLING_VIEW_INPUT_SCHEMA,
    crate::ops::types::CREATE_CONTRACTUAL_INVESTMENT_ATTESTATION_INPUT_SCHEMA,
    crate::ops::types::DELETE_BILLING_VIEW_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_CONTRACT_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_SOURCE_VIEWS_INPUT_SCHEMA,
    crate::ops::types::GET_BILLING_PREFERENCES_INPUT_SCHEMA,
    crate::ops::types::GET_BILLING_VIEW_INPUT_SCHEMA,
    crate::ops::types::GET_CONTRACT_INFORMATION_INPUT_SCHEMA,
    crate::ops::types::GET_CREDITS_INPUT_SCHEMA,
    crate::ops::types::GET_CREDIT_ALLOCATION_HISTORY_INPUT_SCHEMA,
    crate::ops::types::GET_ENTERPRISE_SUPPORT_CHARGE_SUMMARY_INPUT_SCHEMA,
    crate::ops::types::GET_ENTERPRISE_SUPPORT_CONTRACT_DETAILS_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::LIST_BILLING_VIEWS_INPUT_SCHEMA,
    crate::ops::types::LIST_BILLING_VIEW_SEGMENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_BUSINESS_SUPPORT_ACCOUNT_CHARGES_INPUT_SCHEMA,
    crate::ops::types::LIST_BUSINESS_SUPPORT_SUBSCRIPTION_HISTORY_INPUT_SCHEMA,
    crate::ops::types::LIST_CONTRACTS_INPUT_SCHEMA,
    crate::ops::types::LIST_CONTRACTUAL_INVESTMENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_CONTRACTUAL_INVESTMENT_ATTESTATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_CONTRACTUAL_INVESTMENT_SUMMARIES_INPUT_SCHEMA,
    crate::ops::types::LIST_ENTERPRISE_SUPPORT_LINKED_ACCOUNT_CHARGES_INPUT_SCHEMA,
    crate::ops::types::LIST_SOURCE_VIEWS_FOR_BILLING_VIEW_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::REDEEM_CREDITS_INPUT_SCHEMA,
    crate::ops::types::SPLIT_CREDIT_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::TRANSFER_CREDIT_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BILLING_PREFERENCES_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BILLING_VIEW_INPUT_SCHEMA,
    // The structures an input NESTS a collection of constrained scalars on: the three
    // `Expression` filters a billing view's data filter carries, and the preference filter
    // `GetBillingPreferences` takes.
    crate::ops::types::COST_CATEGORY_VALUES_SCHEMA,
    crate::ops::types::DIMENSION_VALUES_SCHEMA,
    crate::ops::types::TAG_VALUES_SCHEMA,
    crate::ops::types::BILLING_FEATURE_FILTER_SCHEMA,
];

/// The collection member a violation reported at `path` is stated at, and the requirement that
/// clause states: every constraint the element shape declares, nested as one set.
///
/// `None` — which keeps the violation's own path and its own single requirement — when `path`
/// names no scalar element of a collection, when the member is one this model declares a MAP
/// (whose caller-chosen key may be spelled exactly like a position, so which of the two a
/// member is has to be read off the model), and when no handed-over shape declares a single
/// element constraint set for it.
pub(super) fn stated_element_set(path: &str) -> Option<(String, String)> {
    let collection = list_of_element(path)?;
    let member = declaring_member(collection);
    if declares_map_member(DECLARING_SHAPES, member) {
        return None;
    }
    let requirements: Vec<String> = element_constraint_set(DECLARING_SHAPES, member)?
        .into_iter()
        .map(stated_requirement)
        .collect();
    Some((
        collection.to_string(),
        element_set_requirement(&requirements),
    ))
}

/// One constraint of an element shape as this service states it: the framework's own
/// requirement sentence, with the two renderings this service applies wherever it states one —
/// a `@pattern` without the anchors the model binds it with, and an enumerated type's values in
/// the order this service lists them.
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        // The CHECK used the model's expression as written; only the expression the clause
        // quotes back is this service's.
        ViolationKind::Pattern(expression) => requirement(ViolationKind::Pattern(
            super::unanchored(&expression).to_string(),
        )),
        ViolationKind::EnumValue(values) => {
            requirement(ViolationKind::EnumValue(super::stated_enum_values(&values)))
        }
        other => requirement(other),
    }
}

/// The member a collection path names, as the shape declaring it names it: the LAST step of
/// the path, because a nested collection is declared by the structure that holds it rather
/// than by the operation's input.
fn declaring_member(collection: &str) -> &str {
    collection.rsplit('.').next().unwrap_or(collection)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: the case, the path the walk reported, and the member a clause
    /// names with what it states — `None` for a path that names no collection element.
    type Row = (&'static str, &'static str, Option<(&'static str, &'static str)>);

    /// RULE: a constraint broken by one scalar element of a collection is stated at the
    /// COLLECTION member — the path without the position and the collection step — with every
    /// constraint the element shape declares nested as one set, in the order a clause states
    /// them (the `@length` ceiling, its floor, then the expression or the value set).
    ///
    /// The rows span what the rule generalises over: the depth the collection is declared at
    /// (an input's own member, a member of a structure an input nests, a member of a structure
    /// a LIST of an input nests), the constraint classes the element shape declares (bounds
    /// alone, bounds with an expression, an expression alone, an enumerated value set), the
    /// position the offending element sat at, and the paths that name no element at all.
    #[test]
    fn an_element_constraint_is_stated_at_the_collection_with_the_whole_set() {
        // (case, the path the walk reported, the member the clause names and what it states)
        let rows: [Row; 9] = [
            (
                "a tag key an untag call names",
                "resourceTagKeys.1.member",
                Some((
                    "resourceTagKeys",
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1]",
                )),
            ),
            (
                "the same collection, a later element",
                "resourceTagKeys.7.member",
                Some((
                    "resourceTagKeys",
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1]",
                )),
            ),
            (
                "a cost-category value, declared on a structure the input nests",
                "dataFilterExpression.costCategories.values.2.member",
                Some((
                    "dataFilterExpression.costCategories.values",
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 1024, Member must have length greater than or equal to 0, \
                     Member must satisfy regular expression pattern: [\\S\\s]*]",
                )),
            ),
            (
                "a tag value of the same filter expression",
                "dataFilterExpression.tags.values.1.member",
                Some((
                    "dataFilterExpression.tags.values",
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 1024, Member must have length greater than or equal to 0, \
                     Member must satisfy regular expression pattern: [\\S\\s]*]",
                )),
            ),
            (
                "a preference-filter value, declared on a structure a LIST of the input nests",
                "filters.1.member.value.1.member",
                Some((
                    "filters.1.member.value",
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 100, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: [a-zA-Z0-9-/]+]",
                )),
            ),
            (
                "a source view, whose element shape declares an expression alone",
                "sourceViews.1.member",
                Some((
                    "sourceViews",
                    "Member must satisfy constraint: [Member must satisfy regular expression \
                     pattern: arn:aws[a-z-]*:(billing)::[0-9]{12}:billingview/\
                     [a-zA-Z0-9/:_\\+=\\.\\-@]{0,75}[a-zA-Z0-9]]",
                )),
            ),
            (
                "a feature, whose element shape declares an enumerated value set",
                "features.1.member",
                Some((
                    "features",
                    "Member must satisfy constraint: [Member must satisfy enum value set: \
                     [CREDIT_PREFERENCE_OPTIONS, RI_SHARING_HISTORY, CREDIT_SHARING_HISTORY, \
                     RI_SHARING, CREDIT_SHARING, BENEFIT_LEVEL_SHARING, BILLING_ALERTS, \
                     CREDIT_LEVEL_SHARING]]",
                )),
            ),
            // A collection's OWN constraint, and a scalar member, name no element: each keeps
            // its own path and its own single requirement.
            ("the collection itself", "resourceTagKeys", None),
            ("a scalar member", "arn", None),
        ];

        for (case, path, expected) in rows {
            let stated = stated_element_set(path);
            let stated = stated
                .as_ref()
                .map(|(member, requirement)| (member.as_str(), requirement.as_str()));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
