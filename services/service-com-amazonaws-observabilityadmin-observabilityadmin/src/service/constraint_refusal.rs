// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the model's own rules refuse — the ONE renderer behind
//! every operation, so two refusals of one class cannot be worded two ways.
//!
//! # The clause
//!
//! The envelope, the member path and the requirement are the framework's
//! (`N validation error(s) detected: <subject> at '<member path>' failed to satisfy
//! constraint: <requirement>`, rendered by this tree's one statement of it in
//! [`::service_common::validation_message`]), so a constraint class the framework gains later
//! cannot arrive with a sentence of this service's own.
//!
//! Four parts of it are this endpoint's, and each is a rule rather than one recorded string:
//!
//! * the SUBJECT is decided by the ENDPOINT the request reached rather than by the member, the
//!   requirement or the depth the member sits at: the endpoints of one feature area state a
//!   refused member by its POSITION ALONE, `Value at '<member path>'`, and those of another
//!   state the value the request carried with it, `Value '<value>' at '<member path>'`
//!   ([`super::quoted_collections`], the layer that holds the request and so is the only one that
//!   can state a value at all, which owns that decision and names the paths whose clause
//!   quotes its value). This renderer states a value for those paths and for no other, so the
//!   wording of a clause stays in one place however the refusal was found;
//! * a member the request carried NO value at is stated by position at either endpoint, at
//!   whatever depth: the `null` the framework writes where a value would go is the absence
//!   rather than a value, and this endpoint states no value half for it. A member whose value
//!   the validating walk withheld (a `@sensitive` one) and a COLLECTION the walk summarised as
//!   a size rather than rendering (`<n> items`, `<n> entries`, which is text no caller ever
//!   sent) are stated the same way, because there is no value of the caller's at hand to
//!   quote;
//! * a clause naming an enumerated type's VALUE SET names it in the order this endpoint states
//!   such a set in ([`super::value_set_order`]), which is not the order the model declares the
//!   values in;
//! * the clauses are ordered by MEMBER PATH, compared as text
//!   ([`::service_common::validation_message::in_member_path_order`]), so a request breaking
//!   two members' rules is refused with the same message whichever order it wrote them in and
//!   whichever order the walk reached them.
//!
//! Everything else — which rules are applied, which members a clause names, the count the
//! envelope opens with and the `; ` between clauses — stays the framework's and this tree's
//! shared wording.
//!
//! # Where it is reached from
//!
//! Three times, for the one reason a refusal can be found in more than one place: the
//! framework's own sequence words a refusal it found through `Service::override_refusal`, the
//! door in front of each operation ([`super::input_refusal`]) words the refusals that sequence
//! cannot find at all, and the layer in front of that one ([`super::quoted_collections`]) words the
//! refusals of the endpoints whose clauses quote a value, which only the request can state.
//! All three call this function, so no two of them can drift.

use ::service_common::validation_message::{
    aws_validation_refusal_withholding_violations, in_member_path_order,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

use super::quoted_collections::holds_a_submitted_value;
use super::value_set_order::naming_the_value_set_in_order;

/// How this service states `refusal` when no clause of it quotes a value: every one states
/// the member's position alone.
#[must_use]
pub(super) fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    constraint_refusal_quoting(refusal, &[])
}

/// How this service states `refusal`, or `None` to keep the framework's own wording for a
/// refusal that is not about a value the request carried.
///
/// `quoting` are the member paths whose clause QUOTES its value half, which only the layer
/// holding the request can decide and state ([`super::quoted_collections`]): the endpoints whose
/// recordings show the value quoted hand over every path they hold a value for, and the
/// endpoints that state a member by its position alone hand over none. Every other clause
/// states the member's position alone, so the one wording decision of this endpoint stays
/// here however the refusal was found.
///
/// An authentication refusal is NOT this function's: the request never reached an operation,
/// so there is nothing about the model's rules to say about it, and this endpoint answers it
/// ahead of dispatch in an envelope of its own ([`super::front_door`]).
#[must_use]
pub(super) fn constraint_refusal_quoting(
    refusal: &Refusal,
    quoting: &[&str],
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let ordered = Refusal::Invalid(
        in_member_path_order(violations)
            .into_iter()
            .map(naming_the_value_set_in_order)
            .collect(),
    );
    // Every clause states the member's position; the value half is stated only where the
    // layer holding the request states one for that member (see the module docs). Nothing
    // else of the clause is chosen here.
    aws_validation_refusal_withholding_violations(&ordered, |violation| {
        states_no_value(violation, quoting)
    })
}

/// Whether the clause for `violation` states NO value half: every member but the ones the
/// layer holding the request quotes a value for, and — even among those — one that layer
/// holds no value of the caller's for ([`holds_a_submitted_value`], the one statement of
/// that question: a member the request carried no value at, one whose value the validating
/// walk withheld, and one whose value half is still that walk's own summary of a
/// COLLECTION's size).
///
/// Keyed on the violation rather than on a list of members or operations, so a member the
/// model later nests another structure inside is stated by the same rule.
fn states_no_value(violation: &Violation, quoting: &[&str]) -> bool {
    !quoting.contains(&violation.path.as_str()) || !holds_a_submitted_value(violation)
}

#[cfg(test)]
mod tests {
    use super::{constraint_refusal, constraint_refusal_quoting};
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
    use ::smithy_server_runtime::Refusal;

    /// A violation of `kind` at `path`, carrying the value a request put there.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a clause states the member's position alone wherever the layer holding the
    /// request quotes no value for that member, whatever the requirement, whatever the
    /// request carried there and at whatever depth the member sits.
    ///
    /// The rows span the constraint classes a refusal of this endpoint can carry, each with a
    /// value for the clause to withhold, over a member of the operation's own input shape and
    /// one nested below it, plus the absence that has no value at all.
    #[test]
    fn a_clause_quoting_no_value_states_the_position_and_not_the_value() {
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a value above a @range maximum",
                violation("maxResults", ViolationKind::MaxValue("100".to_string()), Some("101")),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 100",
            ),
            (
                "a value below a @range minimum",
                violation("maxResults", ViolationKind::MinValue("1".to_string()), Some("0")),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                "a token outside an enum's value set",
                violation(
                    "format",
                    ViolationKind::EnumValue(vec!["BICEP".to_string()]),
                    Some("TERRAFORM"),
                ),
                "1 validation error detected: Value at 'format' failed to satisfy constraint: \
                 Member must satisfy enum value set: [BICEP]",
            ),
            (
                "a member the request omitted",
                violation(
                    "connectorConfiguration.azure.tenantIdentifier",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "1 validation error detected: Value at \
                 'connectorConfiguration.azure.tenantIdentifier' failed to satisfy constraint: \
                 Member must not be null",
            ),
            (
                "a value shorter than a @length minimum",
                violation("name", ViolationKind::MinLength(1), Some("")),
                "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1",
            ),
            (
                "a NESTED value longer than a @length maximum",
                violation(
                    "selector.azure.subscriptions.managementGroupId",
                    ViolationKind::MaxLength(90),
                    Some("the-over-long-management-group-identifier"),
                ),
                "1 validation error detected: Value at \
                 'selector.azure.subscriptions.managementGroupId' failed to satisfy \
                 constraint: Member must have length less than or equal to 90",
            ),
            (
                "a nested member whose value the walk withheld",
                Violation {
                    path: "rule.selectionCriteria".to_string(),
                    kind: ViolationKind::MinLength(1),
                    value: None,
                    sensitive: true,
                },
                "1 validation error detected: Value at 'rule.selectionCriteria' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1",
            ),
        ];
        for (case, violation, expected) in rows {
            let stated = constraint_refusal(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled error code, got {:?}",
                stated.code
            );
        }
    }

    /// RULE: a clause about a member the layer holding the request quotes a value for states
    /// that value, whatever the requirement and however deep the member sits.
    ///
    /// The rows span what the rule generalises over: the constraint classes such a clause can
    /// be about, the depth of the member (a member of the operation's own input shape, one a
    /// step below it, and one reached through a collection element), and the kind of value
    /// quoted.
    #[test]
    fn a_clause_the_request_states_a_value_for_quotes_it() {
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a page size below a @range minimum",
                violation("maxResults", ViolationKind::MinValue("1".to_string()), Some("0")),
                "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                "a token outside an enum's value set, one step below the input",
                violation(
                    "rule.resourceType",
                    ViolationKind::EnumValue(vec![
                        "AWS::EC2::Instance".to_string(),
                        "AWS::EC2::VPC".to_string(),
                    ]),
                    Some("AWS::TotallyBogus::NotAResource"),
                ),
                "1 validation error detected: Value 'AWS::TotallyBogus::NotAResource' at \
                 'rule.resourceType' failed to satisfy constraint: Member must satisfy enum \
                 value set: [AWS::EC2::Instance, AWS::EC2::VPC]",
            ),
            (
                "a token outside an enum's value set, at a collection element",
                violation(
                    "rule.telemetrySourceTypes[0]",
                    ViolationKind::EnumValue(vec!["VPC_FLOW_LOGS".to_string()]),
                    Some("VPC_FLOW_LOG"),
                ),
                "1 validation error detected: Value 'VPC_FLOW_LOG' at \
                 'rule.telemetrySourceTypes[0]' failed to satisfy constraint: Member must \
                 satisfy enum value set: [VPC_FLOW_LOGS]",
            ),
            (
                "a value above a @range maximum below the input",
                violation(
                    "rule.destinationConfiguration.retentionInDays",
                    ViolationKind::MaxValue("3653".to_string()),
                    Some("3654"),
                ),
                "1 validation error detected: Value '3654' at \
                 'rule.destinationConfiguration.retentionInDays' failed to satisfy constraint: \
                 Member must have value less than or equal to 3653",
            ),
        ];
        for (case, violation, expected) in rows {
            let quoting = [violation.path.clone()];
            let quoting: Vec<&str> = quoting.iter().map(String::as_str).collect();
            let stated = constraint_refusal_quoting(&Refusal::Invalid(vec![violation]), &quoting)
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled error code, got {:?}",
                stated.code
            );
        }
    }

    /// RULE: the clauses are ordered by member path however the walk reached them, and the
    /// envelope counts every one of them.
    #[test]
    fn the_clauses_are_counted_and_ordered_by_member_path() {
        let stated = constraint_refusal(&Refusal::Invalid(vec![
            violation(
                "connectorConfiguration.azure.tenantIdentifier",
                ViolationKind::MissingRequiredMember,
                None,
            ),
            violation(
                "connectorConfiguration.azure.clientIdentifier",
                ViolationKind::MissingRequiredMember,
                None,
            ),
        ]))
        .expect("two violations are a refusal");
        let expected = "2 validation errors detected: Value at \
                        'connectorConfiguration.azure.clientIdentifier' failed to satisfy \
                        constraint: Member must not be null; Value at \
                        'connectorConfiguration.azure.tenantIdentifier' failed to satisfy \
                        constraint: Member must not be null";
        assert_eq!(
            stated.message, expected,
            "case {:?}: expected {expected:?}, got {:?}",
            "two absences the walk reached in declaration order", stated.message
        );
    }

    /// RULE: the clause of a member path the caller states a value half for QUOTES that
    /// value, and every other clause of the same refusal states the position alone — a clause
    /// still carrying the walk's own summary of a collection's size included, at whatever
    /// depth it sits.
    ///
    /// The rows span what the rule generalises over: which collection a clause is about (a map
    /// and a list), which bound it broke (a maximum and a minimum), whether the refusal carries
    /// another member's clause beside it, and how deep the member sits.
    #[test]
    fn only_the_clauses_the_caller_quotes_state_a_value() {
        let rows: Vec<(&str, Vec<Violation>, Vec<&str>, &str)> = vec![
            (
                "a map over its @length maximum, quoted",
                vec![violation(
                    "tags",
                    ViolationKind::MaxLength(2),
                    Some("{one=1, two=2, three=3}"),
                )],
                vec!["tags"],
                "1 validation error detected: Value '{one=1, two=2, three=3}' at 'tags' failed \
                 to satisfy constraint: Member must have length less than or equal to 2",
            ),
            (
                "a list under its @length minimum, quoted",
                vec![violation(
                    "telemetrySourceTypes",
                    ViolationKind::MinLength(1),
                    Some("[]"),
                )],
                vec!["telemetrySourceTypes"],
                "1 validation error detected: Value '[]' at 'telemetrySourceTypes' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1",
            ),
            (
                "a quoted map beside a member the caller quotes no value for",
                vec![
                    violation("tags", ViolationKind::MaxLength(2), Some("{one=1}")),
                    violation(
                        "maxResults",
                        ViolationKind::MaxValue("100".to_string()),
                        Some("101"),
                    ),
                ],
                vec!["tags"],
                "2 validation errors detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 100; Value \
                 '{one=1}' at 'tags' failed to satisfy constraint: Member must have length \
                 less than or equal to 2",
            ),
            (
                "a map the caller states no value half for",
                vec![violation("tags", ViolationKind::MaxLength(2), Some("3 entries"))],
                Vec::new(),
                "1 validation error detected: Value at 'tags' failed to satisfy constraint: \
                 Member must have length less than or equal to 2",
            ),
            (
                "a NESTED list whose value half is still the walk's own size summary",
                vec![violation(
                    "connectorConfiguration.azure.flowLogs.customerManaged.storageAccounts",
                    ViolationKind::MaxLength(100),
                    Some("101 items"),
                )],
                vec!["connectorConfiguration.azure.flowLogs.customerManaged.storageAccounts"],
                "1 validation error detected: Value at \
                 'connectorConfiguration.azure.flowLogs.customerManaged.storageAccounts' \
                 failed to satisfy constraint: Member must have length less than or equal to \
                 100",
            ),
        ];
        for (case, violations, quoting, expected) in rows {
            let stated = constraint_refusal_quoting(&Refusal::Invalid(violations), &quoting)
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled error code, got {:?}",
                stated.code
            );
        }
    }

    /// RULE: a refusal that is not about a value the request carried keeps the framework's
    /// own wording, so the authentication layer's verdict is not reworded here.
    #[test]
    fn a_refusal_that_is_not_about_a_value_is_not_worded_here() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case {:?}: expected no wording of this service's own, got one",
            "an unauthenticated caller"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "case {:?}: expected no wording for a refusal with no violation, got one",
            "no violation at all"
        );
    }
}
