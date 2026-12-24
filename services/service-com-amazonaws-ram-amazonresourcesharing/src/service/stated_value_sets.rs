// SPDX-License-Identifier: CC0-1.0

//! A value outside one of this service's value sets, refused in this service's own words.
//!
//! # The rule
//!
//! A request carrying a value outside a value set this service declares is refused with the
//! sentence the service words that set's refusal with: the value as the request supplied it,
//! then fixed text naming what the service takes there — and, for a managed permission's
//! name, the rule in words and nothing of the request at all. The error CLASS is the
//! input-parameter error every operation of this service declares; what is stated here is the
//! message, which the framework's default renders as a clause naming a member path and the
//! shape's whole value set (wording no client of this service receives).
//!
//! # Keyed by the value set, not by the operation
//!
//! The sentence belongs to the value SET, so it is chosen by the set the violation carries
//! rather than by the member or the operation the value arrived in: the walk reports the
//! admitted values with every violation it raises, which identifies the shape, so every
//! member of this service targeting that shape is answered one sentence. A set this service
//! words no sentence for, and every other class of requirement, keeps the framework's own
//! clause — including the value sets whose own wording is not known, so nothing is invented
//! for them.
//!
//! The sentences themselves live beside the service's value constants in
//! [`crate::state`], with the one refusal a handler of this service already words for itself
//! ([`crate::state::invalid_permission_type_filter_message`]).

use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// The member a managed permission's name arrives in, as the model declares it on the
/// operation that mints one (`CreatePermissionRequest$name`).
const PERMISSION_NAME_MEMBER: &str = "name";

/// The expression `PermissionName` declares its spelling with, verbatim as the model states
/// it — the walk reports the expression it checked against, which is what tells that member's
/// rule apart from any other spelling rule this service might declare.
const PERMISSION_NAME_PATTERN: &str = r"^[\w.-]*$";

/// The sentence this service states `violations` with, or `None` to keep the framework's own
/// clause for every one of them.
///
/// A refusal this service words states ONE thing, so it is stated only when every violation
/// the walk found is one this service has a sentence for; a refusal that also carries a
/// requirement stated only as a clause keeps the framework's envelope, which reports all of
/// them.
pub(super) fn stated_sentence(violations: &[Violation]) -> Option<String> {
    let stated: Option<Vec<String>> = violations.iter().map(stated_here).collect();
    stated?.into_iter().next()
}

/// The sentence this service words one violation with, or `None` when it words none.
fn stated_here(violation: &Violation) -> Option<String> {
    let submitted = violation.value.as_deref().unwrap_or_default();
    match &violation.kind {
        ViolationKind::EnumValue(admitted) => {
            stated_value_set(admitted).map(|sentence| sentence(submitted))
        }
        // The name of a managed permission, spelled with something the service does not take
        // there. Keyed on the member and on the expression the walk checked, so another
        // member held to another expression is not answered this rule.
        ViolationKind::Pattern(expression) => (violation.path
            == path::member(PERMISSION_NAME_MEMBER)
            && expression == PERMISSION_NAME_PATTERN)
            .then(|| crate::state::INVALID_PERMISSION_NAME_MESSAGE.to_string()),
        // The same name, longer than the service takes. `PermissionName` is the only shape of
        // this model that declares a length on a member spelled `name`, so the member alone
        // names the rule; the sentence carries the declared maximum the walk reports.
        ViolationKind::MaxLength(max) => (violation.path
            == path::member(PERMISSION_NAME_MEMBER))
        .then(|| crate::state::permission_name_too_long_message(*max)),
        // The same name, carried but left empty. Stated only for an EMPTY value, which is
        // what this sentence says; a declared minimum above one would be a different rule.
        ViolationKind::MinLength(_) => (violation.path == path::member(PERMISSION_NAME_MEMBER)
            && submitted.is_empty())
        .then(|| crate::state::EMPTY_NAME_MESSAGE.to_string()),
        _ => None,
    }
}

/// How this service words a value outside one of its value sets: the sentence, built from
/// the value as the request supplied it.
type StatedValue = fn(&str) -> String;

/// One value set this service words a sentence for, and that sentence.
type WordedValueSet = (&'static [&'static str], StatedValue);

/// How this service words a value outside the value set `admitted`, or `None` for a set it
/// words no sentence for.
///
/// The sets are the ones this service's own catalogues declare, compared as SETS: the walk
/// reports a shape's values in the order the model declares them, which is not the order a
/// catalogue is written in.
fn stated_value_set(admitted: &[String]) -> Option<StatedValue> {
    use crate::ops::types::{
        PERMISSION_FEATURE_SET_VALUES, RESOURCE_OWNER_VALUES,
        RESOURCE_REGION_SCOPE_FILTER_VALUES, RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES,
        RESOURCE_SHARE_STATUS_VALUES,
    };

    let worded: [WordedValueSet; 5] = [
        (
            RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES,
            crate::state::invalid_association_status_message,
        ),
        (
            RESOURCE_OWNER_VALUES,
            crate::state::invalid_resource_owner_message,
        ),
        (
            RESOURCE_REGION_SCOPE_FILTER_VALUES,
            crate::state::invalid_resource_region_scope_message,
        ),
        (
            PERMISSION_FEATURE_SET_VALUES,
            crate::state::invalid_permission_feature_set_message,
        ),
        (
            RESOURCE_SHARE_STATUS_VALUES,
            crate::state::invalid_resource_share_status_message,
        ),
    ];
    worded
        .into_iter()
        .find(|(declared, _)| same_set(admitted, declared))
        .map(|(_, sentence)| sentence)
}

/// Whether the values the walk reported are the values a catalogue declares, as sets.
fn same_set(reported: &[String], declared: &[&str]) -> bool {
    if reported.len() != declared.len() {
        return false;
    }
    let mut reported: Vec<&str> = reported.iter().map(String::as_str).collect();
    let mut declared: Vec<&str> = declared.to_vec();
    reported.sort_unstable();
    declared.sort_unstable();
    reported == declared
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` over `value`, of class `kind`, as the walk builds one.
    fn violation(path: &str, value: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The value set the walk reports for `values`, in an order a catalogue is not written
    /// in, so the match cannot be an accident of ordering.
    fn reported_set(values: &[&str]) -> ViolationKind {
        let mut reversed: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
        reversed.reverse();
        ViolationKind::EnumValue(reversed)
    }

    /// RULE: a value outside one of the value sets this service words is stated in the
    /// service's own sentence, and every other requirement keeps the framework's clause.
    #[test]
    fn each_worded_value_set_is_stated_in_this_services_words() {
        use crate::ops::types::{
            PERMISSION_FEATURE_SET_VALUES, PERMISSION_STATUS_VALUES, RESOURCE_OWNER_VALUES,
            RESOURCE_REGION_SCOPE_FILTER_VALUES, RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES,
            RESOURCE_SHARE_STATUS_VALUES,
        };

        let cases: Vec<(&str, Violation, Option<&str>)> = vec![
            (
                "an association status outside the set",
                violation(
                    "associationStatus",
                    "ACTIVE",
                    reported_set(RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES),
                ),
                Some(
                    "ACTIVE is not a valid association status. Valid values are ASSOCIATING, \
                     ASSOCIATED, DISASSOCIATING, DISASSOCIATED, and FAILED.",
                ),
            ),
            (
                "a resource owner outside the set",
                violation("resourceOwner", "self", reported_set(RESOURCE_OWNER_VALUES)),
                Some(
                    "self is not a valid resource owner. Specify either SELF or OTHER-ACCOUNTS \
                     and try again.",
                ),
            ),
            (
                "a resource region scope outside the set",
                violation(
                    "resourceRegionScope",
                    "EVERYWHERE",
                    reported_set(RESOURCE_REGION_SCOPE_FILTER_VALUES),
                ),
                Some(
                    "EVERYWHERE is not a valid resource region scope value. Specify a valid \
                     value and try again.",
                ),
            ),
            (
                "a feature set outside the set",
                violation(
                    "featureSet",
                    "PROMOTED",
                    reported_set(PERMISSION_FEATURE_SET_VALUES),
                ),
                Some(
                    "PROMOTED is not a valid feature set. Valid values are STANDARD, \
                     PROMOTING_TO_STANDARD, and CREATED_FROM_POLICY.",
                ),
            ),
            (
                "the same value set reported for another member of this service",
                violation(
                    "associationStatus",
                    "ACTIVE",
                    reported_set(RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES),
                ),
                Some(
                    "ACTIVE is not a valid association status. Valid values are ASSOCIATING, \
                     ASSOCIATED, DISASSOCIATING, DISASSOCIATED, and FAILED.",
                ),
            ),
            (
                "a permission name spelled with something the service does not take",
                violation(
                    "name",
                    "probe/one",
                    ViolationKind::Pattern(PERMISSION_NAME_PATTERN.to_string()),
                ),
                Some(
                    "Permission name can contain only alphabetic characters, numbers, periods, \
                     and dashes.",
                ),
            ),
            (
                "a resource share status outside the set",
                violation(
                    "resourceShareStatus",
                    "ENABLED",
                    reported_set(RESOURCE_SHARE_STATUS_VALUES),
                ),
                Some(
                    "ENABLED is not a valid resource share status. Specify a valid value and try \
                     again.",
                ),
            ),
            (
                "a value set this service words no sentence for",
                violation(
                    "permissionStatus",
                    "attachable",
                    reported_set(PERMISSION_STATUS_VALUES),
                ),
                None,
            ),
            (
                "a name past the length the model declares",
                violation("name", "N".repeat(37).as_str(), ViolationKind::MaxLength(36)),
                Some(
                    "The permission name is too long. Enter a name that is less than 36 \
                     characters and try again.",
                ),
            ),
            (
                "a name below the length the model declares",
                violation("name", "", ViolationKind::MinLength(1)),
                Some("Name cannot be empty. Specify a value for Name and try again."),
            ),
            (
                "another member below a length the model declares",
                violation("resourceType", "", ViolationKind::MinLength(1)),
                None,
            ),
            (
                "another member past a length the model declares",
                violation("resourceType", "ec2:Subnet", ViolationKind::MaxLength(64)),
                None,
            ),
            (
                "another member held to another expression",
                violation(
                    "resourceType",
                    "ec2 subnet",
                    ViolationKind::Pattern(r"^[a-z]+$".to_string()),
                ),
                None,
            ),
            (
                "a required member the request left out",
                violation("resourceOwner", "", ViolationKind::MissingRequiredMember),
                None,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = stated_here(violation);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a refusal this service words states one thing, so a refusal that also carries a
    /// requirement stated only as a clause keeps the framework's envelope.
    #[test]
    fn a_refusal_is_stated_only_when_every_requirement_in_it_is_worded_here() {
        use crate::ops::types::{RESOURCE_OWNER_VALUES, RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES};

        let owner = violation("resourceOwner", "self", reported_set(RESOURCE_OWNER_VALUES));
        let status = violation(
            "associationStatus",
            "ACTIVE",
            reported_set(RESOURCE_SHARE_ASSOCIATION_STATUS_VALUES),
        );
        let absent = violation(
            "associationType",
            "",
            ViolationKind::MissingRequiredMember,
        );

        let cases: Vec<(&str, Vec<Violation>, bool)> = vec![
            ("nothing refused at all", vec![], false),
            ("one value set this service words", vec![owner.clone()], true),
            (
                "two value sets this service words, the first stated",
                vec![owner.clone(), status.clone()],
                true,
            ),
            (
                "one worded value set beside a requirement stated as a clause",
                vec![owner.clone(), absent.clone()],
                false,
            ),
            (
                "a requirement stated as a clause before a worded value set",
                vec![absent, owner],
                false,
            ),
        ];

        for (case, violations, expected) in &cases {
            let actual = stated_sentence(violations);
            assert_eq!(
                actual.is_some(),
                *expected,
                "case {case:?}: expected a stated sentence: {expected}, got {actual:?}"
            );
            if *expected {
                assert_eq!(
                    actual.as_deref(),
                    stated_here(&violations[0]).as_deref(),
                    "case {case:?}: expected the first requirement's sentence, got {actual:?}"
                );
            }
        }
    }
}
