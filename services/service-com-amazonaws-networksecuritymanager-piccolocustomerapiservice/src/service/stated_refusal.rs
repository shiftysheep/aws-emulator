// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran: WHICH
//! value a constraint clause quotes, WHERE a constraint broken inside a collection is
//! stated, and in what ORDER an enumerated type's admissible values are listed.
//!
//! The envelope (`N validation error(s) detected: …`), every member path, the clause count
//! and every requirement sentence stay the framework's and the shared tree's
//! ([`::service_common::validation_message`]), so nothing about them can drift per crate.
//! Three things are this service's own, and each is a property of the MODEL rather than of
//! one request:
//!
//! * a clause QUOTES the value the request carried, whole and however long it was. The
//!   framework's own walk renders a value past its echo ceiling as a bounded prefix plus a
//!   marker naming the whole value's byte count, and a collection as a count of its items —
//!   neither is text any caller sent, and neither is what an AWS clause states;
//! * a constraint broken by one ELEMENT of a collection is stated AT THE COLLECTION MEMBER
//!   — no element position and no `member` step — quoting the collection that member held
//!   and nesting every constraint the element shape declares ([`stated_element_set`]),
//!   rather than at the `<collection>.<position>.member` path the walk reports it at over
//!   the one constraint that happened to fail. So one offending element and two are ONE
//!   validation error about one member the model declares, and a caller is told the whole
//!   set a value has to satisfy;
//! * a `@pattern` requirement quotes the expression the API publishes — the model's text
//!   without the `^`/`$` pair that turns Smithy's find into a whole-value match
//!   ([`unanchored`], the shared rendering) — and an enumerated type's value set is listed
//!   in the order the layer in front of this service walks its own table of the admissible
//!   values ([`super::enum_value_sets`], this crate's one home for that order).
//!
//! The collection such a clause quotes, and the whole value a clause restores, are carried
//! by no violation — only the REQUEST holds them — and
//! [`::smithy_server_runtime::Service::override_refusal`] is handed the violations alone, so
//! both are read where the request still is, around the operation, by the shared wrapper
//! that owns that reading and every bound on what one clause may quote
//! (`::service_common::quoted_refusals::QuotedRefusals`, wired in
//! [`super::submitted_collections`]). This module only decides what each clause says, and
//! [`stated`] is the same body with no request in hand, so a refusal the framework's own
//! walk words and one that wrapper words differ in nothing but a clause's value half.

use ::aws_smithy_schema::Schema;
use ::service_common::submitted_collections::{declaring_member, stated_requirement};
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, declares_map_member, element_constraint_set,
    element_set_requirement,
};
use ::smithy_server_runtime::{Refusal, Refused};

/// The shapes a member path of this service can name a collection or a map member of: every
/// operation input shape, and the structures those inputs NEST one on.
///
/// Read off the MODEL rather than off the violations, because codegen attaches a collection
/// member's element constraints to that member's own schema while a refusal carries only the
/// constraints that FAILED — a set read off the violations would be missing every constraint
/// the value satisfied. They also decide whether a member is a MAP, whose caller-chosen entry
/// key is spelled exactly like a list position when the key is written in digits.
///
/// EVERY input, rather than the ones whose refusals a recording covers, because the rule is
/// the service's and not one operation's: a member path no shape here declares a collection
/// of constrained scalars at keeps the framework's own clause, which is the fail-safe
/// direction. The four shapes after the inputs are the ones this model declares a collection
/// or a map on a structure the inputs NEST rather than on an input itself — an account set's
/// `accountIds` and `organizationalUnits`, a resource set's `explicitArns`, a scope
/// configuration's `resourceScopes` map and a resource criteria's `tags` map
/// (`smithy_query(query="closure", operation="CreateScope")`) — since a member schema
/// carries its own name and type rather than its target shape's members.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::CREATE_DEPLOYMENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_DEPLOYMENT_SNAPSHOT_INPUT_SCHEMA,
    crate::ops::types::CREATE_POLICY_INPUT_SCHEMA,
    crate::ops::types::CREATE_POLICY_SNAPSHOT_INPUT_SCHEMA,
    crate::ops::types::CREATE_RULE_INPUT_SCHEMA,
    crate::ops::types::CREATE_RULE_SNAPSHOT_INPUT_SCHEMA,
    crate::ops::types::CREATE_SCOPE_INPUT_SCHEMA,
    crate::ops::types::CREATE_TEMPLATE_INPUT_SCHEMA,
    crate::ops::types::CREATE_TEMPLATE_SNAPSHOT_INPUT_SCHEMA,
    crate::ops::types::DELETE_ADMIN_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::DELETE_DEPLOYMENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_POLICY_INPUT_SCHEMA,
    crate::ops::types::DELETE_RULE_INPUT_SCHEMA,
    crate::ops::types::DELETE_SCOPE_INPUT_SCHEMA,
    crate::ops::types::DELETE_TEMPLATE_INPUT_SCHEMA,
    crate::ops::types::GENERATE_RULE_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::GET_DEPLOYMENT_INPUT_SCHEMA,
    crate::ops::types::GET_POLICY_INPUT_SCHEMA,
    crate::ops::types::GET_RULE_INPUT_SCHEMA,
    crate::ops::types::GET_SCOPE_INPUT_SCHEMA,
    crate::ops::types::GET_TEMPLATE_INPUT_SCHEMA,
    crate::ops::types::LIST_ADMIN_ACCOUNTS_INPUT_SCHEMA,
    crate::ops::types::LIST_AGGREGATE_RESOURCE_SYNCHRONIZATION_STATUSES_INPUT_SCHEMA,
    crate::ops::types::LIST_DEPLOYMENT_SNAPSHOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_DEPLOYMENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_ENTITY_COVERAGES_INPUT_SCHEMA,
    crate::ops::types::LIST_POLICIES_INPUT_SCHEMA,
    crate::ops::types::LIST_POLICY_SNAPSHOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_PROTECTED_RESOURCE_COVERAGES_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOURCE_ASSOCIATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOURCE_SYNCHRONIZATION_STATUSES_INPUT_SCHEMA,
    crate::ops::types::LIST_RULE_SNAPSHOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_RULES_INPUT_SCHEMA,
    crate::ops::types::LIST_SCOPE_SNAPSHOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_SCOPES_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::LIST_TEMPLATE_SNAPSHOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_TEMPLATES_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_DEPLOYMENT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_POLICY_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RULE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_TEMPLATE_INPUT_SCHEMA,
    crate::ops::types::ACCOUNT_SET_SCHEMA,
    crate::ops::types::RESOURCE_SET_SCHEMA,
    crate::ops::types::SCOPE_CONFIGURATION_SCHEMA,
    crate::ops::types::RESOURCE_CRITERIA_SCHEMA,
];

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording.
///
/// The whole [`::smithy_server_runtime::Service::override_refusal`] body: `None` for
/// anything that is not an input-constraint refusal — an authentication failure is a
/// different fault, with its own code and status, and nothing about it is this service's to
/// word. [`stated_quoting`] is the same body with the collections the request carried in
/// hand.
pub(super) fn stated(refusal: &Refusal) -> Option<Refused> {
    stated_quoting(refusal, &|_| None)
}

/// [`stated`], asking `quoted_collection` for the collection a clause stated at a COLLECTION
/// member quotes — the one value no violation carries, because the framework's walk reports a
/// constraint an ELEMENT broke at that element while this service states it at the member the
/// element belongs to.
///
/// The form the pre-handler layer in front of every modelled operation words a refusal
/// through ([`super::submitted_collections`]), which is the only layer still holding the
/// request those collections are read from.
pub(super) fn stated_quoting(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The order an enumerated type's values are listed in is restated on every violation
    // BEFORE the grouping, so an ungrouped clause and a set nested inside a grouped one
    // cannot list one type two ways. Every other violation class comes back untouched.
    let stated: Vec<_> = violations
        .iter()
        .map(super::enum_value_sets::in_this_services_order)
        .collect();
    aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(stated),
        unanchored,
        |collection| quoted_collection(collection),
        stated_element_set,
    )
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its ELEMENT shape declares, in the order AWS's element clauses state them, each
/// sentence the framework's own with the two renderings this service states applied to it
/// ([`stated_requirement`] over [`unanchored`] and [`super::enum_value_sets::stated_values`],
/// the same two [`stated_quoting`] applies to a violation's OWN clause, so a constraint
/// nested inside a collection's clause and one stated at a reported member cannot be worded
/// two ways).
///
/// `None` for a member this model declares a MAP — whose offending entry keeps the clause its
/// own entry earns, and whose caller-chosen key may be spelled exactly like a list position —
/// and for one no shape of this model declares a collection of constrained scalars at, which
/// keeps the framework's own per-element clause.
fn stated_element_set(collection: &str) -> Option<String> {
    // The name the shape that declares it knows the member by: the last step of the path,
    // since a nested collection is declared by the structure that holds it rather than by
    // the operation's input.
    let member = declaring_member(collection);
    if declares_map_member(DECLARING_SHAPES, member) {
        return None;
    }
    let declared = element_constraint_set(DECLARING_SHAPES, member)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| stated_requirement(kind, unanchored, super::enum_value_sets::stated_values))
        .collect();
    Some(element_set_requirement(&requirements))
}

#[cfg(test)]
mod tests {
    use super::{stated, stated_element_set};
    use ::smithy_server_runtime::{Refusal, Violation, ViolationKind};

    /// One violation of `path` as the framework's walk hands it over, carrying `value` where
    /// that walk stored one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: the set a grouped clause nests is every constraint the ELEMENT shape declares,
    /// in the order AWS's element clauses state them — read off the model, so it carries the
    /// constraints a value satisfied as well as the one it broke.
    ///
    /// The rows span what the rule generalises over: a list declared on a NESTED structure
    /// whose element carries both `@length` bounds and a `@pattern`, a second list on that
    /// same structure carrying one bound alone, a list of ARNs declared on another nested
    /// structure, a list declared on an operation INPUT, a MAP member (whose entry is no
    /// list element), a member that is no collection at all, and a list of STRUCTURES, whose
    /// elements declare no scalar constraint set.
    ///
    /// The bounds and expressions below are the model's
    /// (`smithy_query(query="shape", shape="AccountList,OrganizationalUnitList,ResourceArnList,TagKeyList")`).
    #[test]
    fn a_grouped_clause_nests_the_declared_element_set() {
        let rows: [(&str, &str, Option<&str>); 7] = [
            (
                "the account ids an account filter excludes",
                "scopeConfiguration.accountFilter.exclude.accountIds",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 12, Member must have length greater than or equal to 12, Member \
                     must satisfy regular expression pattern: (?:[0-9]{12})]",
                ),
            ),
            (
                "the organizational units it includes, bounded at one end",
                "scopeConfiguration.accountFilter.include.organizationalUnits",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 68, Member must have length greater than or equal to 0]",
                ),
            ),
            (
                "the ARNs a resource set names explicitly",
                "scopeConfiguration.resourceScopes.AWS::EC2::VPC.member.exclude.explicitArns",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 1010, Member must have length greater than or equal to 20, \
                     Member must satisfy regular expression pattern: \
                     arn(:[a-z0-9]+([.-][a-z0-9]+)*){2}(:([a-z0-9]+([.-][a-z0-9]+)*)?){2}:(.+)]",
                ),
            ),
            (
                "the tag keys an untag call names, declared on the operation's input",
                "tagKeys",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: \
                     ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]",
                ),
            ),
            // A map's entry is not a list's element, however its key is spelled.
            ("the tag map itself", "tags", None),
            ("a member that is no collection", "scopeName", None),
            (
                "a list of structures, whose elements declare no scalar set",
                "associatedRuleList",
                None,
            ),
        ];
        for (case, collection, expected) in rows {
            let nested = stated_element_set(collection);
            assert_eq!(
                nested.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {nested:?}"
            );
        }
    }

    /// RULE: a constraint one ELEMENT of a collection broke is stated at the collection
    /// MEMBER over the element shape's whole declared set, and two offending elements of one
    /// collection are ONE validation error.
    #[test]
    fn an_elements_constraint_is_stated_once_at_the_collection() {
        let refusal = Refusal::Invalid(vec![
            violation(
                "scopeConfiguration.accountFilter.exclude.accountIds.1.member",
                ViolationKind::Pattern(r"^(?:[0-9]{12})$".to_string()),
                Some("12345678901x"),
            ),
            violation(
                "scopeConfiguration.accountFilter.exclude.accountIds.2.member",
                ViolationKind::MinLength(12),
                Some("1"),
            ),
        ]);
        let stated_for = |member: &str| {
            (member == "scopeConfiguration.accountFilter.exclude.accountIds")
                .then(|| "[12345678901x, 1]".to_string())
        };
        let refused = super::stated_quoting(&refusal, &stated_for).expect("a stated refusal");
        let expected = "1 validation error detected: Value '[12345678901x, 1]' at \
                        'scopeConfiguration.accountFilter.exclude.accountIds' failed to \
                        satisfy constraint: Member must satisfy constraint: [Member must have \
                        length less than or equal to 12, Member must have length greater than \
                        or equal to 12, Member must satisfy regular expression pattern: \
                        (?:[0-9]{12})]";
        assert_eq!(
            refused.message, expected,
            "case two offending elements of one list: expected {expected:?}, got {:?}",
            refused.message
        );
    }

    /// An authentication refusal is not an input-constraint failure: it keeps the
    /// framework's own code and wording.
    #[test]
    fn an_unauthenticated_caller_keeps_the_framework_wording() {
        assert!(
            stated(&Refusal::Unauthenticated).is_none(),
            "case authentication: expected the framework's own wording, got a reworded refusal"
        );
    }
}
