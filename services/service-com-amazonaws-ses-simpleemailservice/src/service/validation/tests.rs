// SPDX-License-Identifier: CC0-1.0

//! What [`super::refusal`] states, rule by rule.
//!
//! Each test drives the renderer over a TABLE spanning the class its rule is about rather
//! than over the one violation a report cited; the rows differ along what the rule
//! generalises over — the constraint class, the member path and its depth, which bound was
//! crossed, which enumerated type the member targets and how many values it declares.
//!
//! A violation here is built the way the framework's own walk builds one
//! (`aws_smithy_schema_server::constraints`): the member path it reports a constrained
//! leaf at, the constraint that failed, and the value the member held.

use super::refusal;
use aws_smithy_schema_server::{Violation, ViolationKind};
use smithy_server_runtime::Refusal;

/// One violation of `kind` at `path`, holding `value`.
fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
    Violation {
        path: path.to_string(),
        kind,
        value: value.map(str::to_string),
        sensitive: false,
    }
}

/// The whole message `violations` are refused with, under this API's one error code.
fn stated(case: &str, violations: Vec<Violation>) -> String {
    let refused =
        refusal(&Refusal::Invalid(violations)).expect("a structural refusal is stated");
    assert_eq!(
        refused.code, "ValidationError",
        "case {case:?}: every structural refusal carries one code, got {refused:?}"
    );
    refused.message
}

/// `com.amazonaws.ses#ConfigurationSetAttribute` as the model DECLARES it
/// (`smithy_query(query="shape",shape="ConfigurationSetAttribute"`).
const CONFIGURATION_SET_ATTRIBUTE_DECLARED: [&str; 4] = [
    "eventDestinations",
    "trackingOptions",
    "deliveryOptions",
    "reputationOptions",
];

/// That same type as a clause STATES it (rule 4).
const CONFIGURATION_SET_ATTRIBUTE_STATED: &str =
    "reputationOptions, trackingOptions, deliveryOptions, eventDestinations";

/// `com.amazonaws.ses#DimensionValueSource` as the model declares it
/// (`query="shape",shape="DimensionValueSource"`).
const DIMENSION_VALUE_SOURCE_DECLARED: [&str; 3] = ["messageTag", "emailHeader", "linkTag"];

/// That same type as a clause states it.
const DIMENSION_VALUE_SOURCE_STATED: &str = "linkTag, emailHeader, messageTag";

/// `com.amazonaws.ses#IAMRoleARN`'s expression as the MODEL writes it
/// (`query="shape",shape="IAMRoleARN"`), anchors and all.
const IAM_ROLE_ARN_DECLARED: &str =
    r"^arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)$";

/// That same expression as a clause states it (rule 6): the whole-value anchors dropped.
const IAM_ROLE_ARN_STATED: &str =
    r"arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)";

/// `declared` as a value the walk reports for an enumerated member.
fn enum_values(declared: &[&str]) -> ViolationKind {
    ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_string()).collect())
}

/// A clause of one refusal, in the framework's envelope.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// Rule 3: only a NUMERIC bound's clause reproduces the value the member held; every other
/// class states the position and the requirement alone.
#[test]
fn only_a_numeric_bound_reproduces_the_submitted_value() {
    // A payload far past any member's bound, to show that what a `@length` clause withholds
    // is the caller's whole document and not just a short name.
    let payload = "p".repeat(262_145);
    for (case, violation, expected) in [
        (
            "an absent required member, which held no value at all",
            violation("destination", ViolationKind::MissingRequiredMember, None),
            "Value at 'destination' failed to satisfy constraint: Member must not be null"
                .to_string(),
        ),
        (
            "a value outside an enumerated type's set",
            violation(
                "deliveryOptions.tlsPolicy",
                enum_values(&["Require", "Optional"]),
                Some("NotAPolicy"),
            ),
            "Value at 'deliveryOptions.tlsPolicy' failed to satisfy constraint: Member must \
             satisfy enum value set: [Optional, Require]"
                .to_string(),
        ),
        (
            "a value past a declared length maximum",
            violation(
                "templateData",
                ViolationKind::MaxLength(262_144),
                Some(payload.as_str()),
            ),
            "Value at 'templateData' failed to satisfy constraint: Member must have length \
             less than or equal to 262144"
                .to_string(),
        ),
        (
            "an empty value short of a declared length minimum",
            violation("policy", ViolationKind::MinLength(1), Some("")),
            "Value at 'policy' failed to satisfy constraint: Member must have length greater \
             than or equal to 1"
                .to_string(),
        ),
        (
            "a value outside a declared expression",
            violation(
                "rule.actions.1.member.s3Action.iamRoleArn",
                ViolationKind::Pattern(IAM_ROLE_ARN_DECLARED.to_string()),
                Some("arn:aws:iam::000000000000:user/not-a-role"),
            ),
            format!(
                "Value at 'rule.actions.1.member.s3Action.iamRoleArn' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 {IAM_ROLE_ARN_STATED}"
            ),
        ),
        (
            "a value past a declared numeric maximum, the one class that quotes it",
            violation(
                "maxItems",
                ViolationKind::MaxValue("1000".to_string()),
                Some("1001"),
            ),
            "Value '1001' at 'maxItems' failed to satisfy constraint: Member must have value \
             less than or equal to 1000"
                .to_string(),
        ),
        (
            "a value under a declared numeric minimum",
            violation(
                "maxItems",
                ViolationKind::MinValue("1".to_string()),
                Some("0"),
            ),
            "Value '0' at 'maxItems' failed to satisfy constraint: Member must have value \
             greater than or equal to 1"
                .to_string(),
        ),
    ] {
        let message = stated(case, vec![violation]);
        let expected = one_error(&expected);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Rule 4: an enumerated type's admitted set is listed in the order its own table is
/// walked, whatever order the model declares it in and wherever the member sits.
#[test]
fn an_enum_clause_lists_the_set_in_the_tables_order() {
    for (case, path, declared, listed) in [
        (
            "a two-valued type at a top-level member",
            "identityType",
            vec!["EmailAddress", "Domain"],
            "Domain, EmailAddress",
        ),
        (
            "a two-valued type at a member one structure deep",
            "deliveryOptions.tlsPolicy",
            vec!["Require", "Optional"],
            "Optional, Require",
        ),
        (
            "a three-valued type whose stated order IS its declared one",
            "notificationType",
            vec!["Bounce", "Complaint", "Delivery"],
            "Bounce, Complaint, Delivery",
        ),
        (
            "a two-valued type at a member two structures and a list deep",
            "rule.actions.1.member.lambdaAction.invocationType",
            vec!["Event", "RequestResponse"],
            "RequestResponse, Event",
        ),
        (
            "a three-valued type at a member nested in a structure inside a list",
            "eventDestination.cloudWatchDestination.dimensionConfigurations.1.member.\
             dimensionValueSource",
            DIMENSION_VALUE_SOURCE_DECLARED.to_vec(),
            DIMENSION_VALUE_SOURCE_STATED,
        ),
    ] {
        let message = stated(case, vec![violation(path, enum_values(&declared), Some("Bogus"))]);
        let expected = one_error(&format!(
            "Value at '{path}' failed to satisfy constraint: Member must satisfy enum value \
             set: [{listed}]"
        ));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Rule 5: a constraint one of a LIST's own elements broke is stated once at the list
/// member, carrying the element shape's whole declared set and no value.
#[test]
fn a_list_elements_constraint_is_stated_at_the_list_member() {
    // The set `GetIdentityPolicies$PolicyNames` nests: `PolicyNameList`'s element is
    // `PolicyName`, `@length` 1..64 (`smithy_query(query="shape",shape="PolicyNameList"`),
    // stated maximum first.
    let policy_names = "Member must satisfy constraint: [Member must have length less than or \
                        equal to 64, Member must have length greater than or equal to 1]";
    for (case, violations, expected) in [
        (
            "one element past the element shape's length maximum",
            vec![violation(
                "policyNames.1.member",
                ViolationKind::MaxLength(64),
                Some(&"p".repeat(65)),
            )],
            format!("Value at 'policyNames' failed to satisfy constraint: {policy_names}"),
        ),
        (
            "an element short of the element shape's length minimum, which states the same set",
            vec![violation(
                "policyNames.1.member",
                ViolationKind::MinLength(1),
                Some(""),
            )],
            format!("Value at 'policyNames' failed to satisfy constraint: {policy_names}"),
        ),
        (
            "a later element of the same list",
            vec![violation(
                "policyNames.3.member",
                ViolationKind::MaxLength(64),
                Some(&"p".repeat(65)),
            )],
            format!("Value at 'policyNames' failed to satisfy constraint: {policy_names}"),
        ),
        (
            "a list of enumerated values",
            vec![violation(
                "configurationSetAttributeNames.1.member",
                enum_values(&CONFIGURATION_SET_ATTRIBUTE_DECLARED),
                Some("deliveryoptions"),
            )],
            format!(
                "Value at 'configurationSetAttributeNames' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must satisfy enum value set: \
                 [{CONFIGURATION_SET_ATTRIBUTE_STATED}]]"
            ),
        ),
    ] {
        let message = stated(case, violations);
        let expected = one_error(&expected);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Rule 5, the consequence: two offending elements of one list — and two constraints of
/// one element — are ONE validation error about one member, because the clause names the
/// member and the whole set rather than a position.
#[test]
fn two_offending_elements_of_one_list_are_one_error() {
    let long = "p".repeat(65);
    for (case, violations) in [
        (
            "two elements of one list, each past the maximum",
            vec![
                violation("policyNames.1.member", ViolationKind::MaxLength(64), Some(&long)),
                violation("policyNames.2.member", ViolationKind::MaxLength(64), Some(&long)),
            ],
        ),
        (
            "one element breaking both of the element shape's bounds",
            vec![
                violation("policyNames.1.member", ViolationKind::MaxLength(64), Some(&long)),
                violation("policyNames.1.member", ViolationKind::MinLength(1), Some(&long)),
            ],
        ),
    ] {
        let message = stated(case, violations);
        let expected = one_error(
            "Value at 'policyNames' failed to satisfy constraint: Member must satisfy \
             constraint: [Member must have length less than or equal to 64, Member must have \
             length greater than or equal to 1]",
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Rule 5's boundary: a member the model declares no element constraint set for keeps the
/// path and the requirement the framework reported, at the path it reported them at — only
/// the value half follows rule 3.
#[test]
fn a_member_with_no_declared_element_set_keeps_the_frameworks_clause() {
    for (case, path, kind, value, expected) in [
        (
            "a list this model declares no constrained element shape for",
            "identities.1.member",
            ViolationKind::MaxLength(64),
            Some("whatever"),
            "Value at 'identities.1.member' failed to satisfy constraint: Member must have \
             length less than or equal to 64",
        ),
        (
            "a member nested inside a structure that is a list's element",
            "rule.actions.1.member.s3Action.bucketName",
            ViolationKind::MinLength(1),
            Some(""),
            "Value at 'rule.actions.1.member.s3Action.bucketName' failed to satisfy \
             constraint: Member must have length greater than or equal to 1",
        ),
        (
            "a constraint the list ITSELF broke, a class this module words nothing of",
            "policyNames",
            ViolationKind::UniqueItems,
            // What the walk stores for a collection it checked is its SIZE, not a value a
            // caller sent, and a list has no scalar rendering for a clause to quote.
            Some("2 items"),
            "Value at 'policyNames' failed to satisfy constraint: Member must have unique \
             values",
        ),
    ] {
        let message = stated(case, vec![violation(path, kind, value)]);
        let expected = one_error(expected);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Rules 2 and 3 together: two offending members are two clauses in one counted envelope,
/// each worded by its own class.
#[test]
fn two_offending_members_are_two_clauses_in_one_envelope() {
    let message = stated(
        "an absent member beside a value past a numeric bound",
        vec![
            violation("identity", ViolationKind::MissingRequiredMember, None),
            violation(
                "maxItems",
                ViolationKind::MaxValue("1000".to_string()),
                Some("1001"),
            ),
        ],
    );
    let expected = "2 validation errors detected: Value at 'identity' failed to satisfy \
                    constraint: Member must not be null; Value '1001' at 'maxItems' failed to \
                    satisfy constraint: Member must have value less than or equal to 1000";
    assert_eq!(
        message, expected,
        "case two offending members: expected {expected:?}, got {message:?}"
    );
}

/// An authentication refusal is not a structural one: it keeps the framework's own 403 and
/// wording.
#[test]
fn a_refusal_that_is_not_structural_is_left_alone() {
    assert!(
        refusal(&Refusal::Unauthenticated).is_none(),
        "case an unauthenticated caller: the framework's own refusal must stand"
    );
}
