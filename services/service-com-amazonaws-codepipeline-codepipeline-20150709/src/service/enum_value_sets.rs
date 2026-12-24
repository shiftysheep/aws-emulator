// SPDX-License-Identifier: CC0-1.0

//! The ORDER this front door lists an enumerated type's admissible values in when it
//! refuses a value outside that type.
//!
//! A constraint refusal of such a value names the values the type admits — `Member must
//! satisfy enum value set: [ … ]` — and the order they are listed in is this front door's
//! rather than the model's: the values are held in a TABLE keyed on each value's own text
//! and the table is enumerated, so a refusal lists them by ascending bucket, a bucket being
//! the low bits of the value's string hash, with two values that share a bucket read from
//! the head each was pushed onto
//! ([`::service_common::validation_message::in_hashed_enum_order`], this tree's one
//! derivation of that order). The model's declaration order is not what a caller reads.
//!
//! The order is computed from the declared values themselves, so it belongs to the
//! enumerated TYPE and not to a member, an operation, a binding or a depth: every member of
//! every operation targeting one type is listed alike, and a type this model gains is
//! listed by the same derivation without a row anywhere. Nothing is added to or dropped
//! from the set — only its order moves. WHICH values a member admits is the enum the member
//! targets, which for the one type whose admitted set is wider than the snapshot's is
//! declared from this crate's overlay model
//! ([`crate::ops::types::ADMITTED_FAILURE_TYPES`], `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the
//! member path and the requirement each constraint class states stay with this service's
//! own wording of a refusal ([`super::constraint_clause`]) and with the shared home behind
//! it, so a re-ordered set cannot change a single word of the message it is listed in.

use ::service_common::validation_message::in_hashed_enum_order;
use ::smithy_server_runtime::Violation;

/// One violation as this front door states it: an enumerated type's admissible values
/// listed in the order the table of them is walked, and every other violation unchanged.
pub(super) fn as_stated(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// The violation the framework's walk hands over for a value outside the enumerated
    /// type whose admissible values are `declared`.
    fn enum_violation(declared: &[&str]) -> Violation {
        Violation {
            path: "failureDetails.type".to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some("NotAModelledValue".to_string()),
            sensitive: false,
        }
    }

    /// The values a clause lists, read back off the restated violation.
    fn listed(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("expected an enum value set, got {other:?}"),
        }
    }

    /// RULE: a set is RE-ORDERED, never changed — every value the type admits is listed
    /// exactly once, whatever the size of the set.
    ///
    /// The rows span the widths this service's input surface carries, from a one-value type
    /// to the widest one it admits.
    #[test]
    fn every_admitted_value_is_listed_exactly_once() {
        for declared in [
            crate::ops::types::RULE_OWNER_VALUES,
            crate::ops::types::STAGE_TRANSITION_TYPE_VALUES,
            crate::ops::types::START_TIME_RANGE_VALUES,
            crate::ops::types::CONDITION_TYPE_VALUES,
            crate::ops::types::ACTION_CATEGORY_VALUES,
            crate::ops::types::TRIGGER_TYPE_VALUES,
            crate::ops::types::ADMITTED_FAILURE_TYPES,
        ] {
            let stated = listed(&as_stated(&enum_violation(declared)));
            let mut sorted_stated = stated.clone();
            sorted_stated.sort_unstable();
            let mut sorted_declared: Vec<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            sorted_declared.sort_unstable();
            assert_eq!(
                sorted_stated, sorted_declared,
                "case {declared:?}: the listed set is the admitted one re-ordered, got \
                 {stated:?}"
            );
        }
    }

    /// RULE: the set is listed in the order this front door's table of the values is
    /// walked, which is neither the model's declaration order nor the lexicographic one.
    ///
    /// One row per enumerated type whose listing is known from this service's refusals,
    /// plus two types no refusal of this service cites — the same derivation covers them,
    /// so no row is keyed to an operation.
    #[test]
    fn a_set_is_listed_in_the_order_the_table_is_walked() {
        // (the type, the values it admits, the order a refusal lists them in)
        let rows: &[(&str, &[&str], &[&str])] = &[
            (
                // `smithy_query(query="shape",shape="StageTransitionType")`.
                "StageTransitionType",
                crate::ops::types::STAGE_TRANSITION_TYPE_VALUES,
                &["Outbound", "Inbound"],
            ),
            (
                // `smithy_query(query="shape",shape="StartTimeRange")`.
                "StartTimeRange",
                crate::ops::types::START_TIME_RANGE_VALUES,
                &["All", "Latest"],
            ),
            (
                // `smithy_query(query="shape",shape="ConditionType")`.
                "ConditionType",
                crate::ops::types::CONDITION_TYPE_VALUES,
                &["ON_SUCCESS", "BEFORE_ENTRY"],
            ),
            (
                // The overlay's `FailureType` (`smithy-model/LOCAL-ADDITIONS.md`).
                "FailureType",
                crate::ops::types::ADMITTED_FAILURE_TYPES,
                &[
                    "SystemUnavailable",
                    "RevisionOutOfSync",
                    "ReplicationFailed",
                    "InternalError",
                    "CancelInternalError",
                    "ConfigurationError",
                    "RevisionUnavailable",
                    "CancelFailed",
                    "CancelIgnored",
                    "PermissionError",
                    "JobFailed",
                ],
            ),
            (
                // `smithy_query(query="shape",shape="StageRetryMode")` — a type the same
                // derivation covers, cited by no refusal of this service.
                "StageRetryMode",
                crate::ops::types::STAGE_RETRY_MODE_VALUES,
                &["FAILED_ACTIONS", "ALL_ACTIONS"],
            ),
            (
                // `smithy_query(query="shape",shape="ActionCategory")` — likewise, and the
                // widest type this service's input surface carries beside the failure
                // types.
                "ActionCategory",
                crate::ops::types::ACTION_CATEGORY_VALUES,
                &[
                    "Approval", "Deploy", "Build", "Test", "Compute", "Invoke", "Source",
                ],
            ),
        ];

        for (case, declared, stated) in rows {
            let got = listed(&as_stated(&enum_violation(declared)));
            assert_eq!(
                got, *stated,
                "case {case:?}: expected the set listed as {stated:?}, got {got:?}"
            );
        }
    }

    /// RULE: re-ordering a set restates the SET and nothing else — the member path, the
    /// rejected value and whether that value is withheld reach the clause exactly as the
    /// framework's walk reported them, whatever the constraint class.
    #[test]
    fn only_the_listed_set_is_restated() {
        let refused = enum_violation(crate::ops::types::ADMITTED_FAILURE_TYPES);
        // (case, the violation the walk reported)
        let rows = [
            ("a value outside an enum", refused.clone()),
            (
                "a length maximum",
                Violation {
                    kind: ViolationKind::MaxLength(5000),
                    ..refused.clone()
                },
            ),
            (
                "a length minimum",
                Violation {
                    kind: ViolationKind::MinLength(1),
                    ..refused.clone()
                },
            ),
            (
                "a pattern",
                Violation {
                    kind: ViolationKind::Pattern("^[0-9a-f]{8}$".to_string()),
                    ..refused.clone()
                },
            ),
            (
                "a value the walk withholds",
                Violation {
                    sensitive: true,
                    ..refused.clone()
                },
            ),
            (
                "an absent required member",
                Violation {
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    ..refused.clone()
                },
            ),
        ];

        for (case, violation) in rows {
            let stated = as_stated(&violation);
            assert_eq!(
                (&stated.path, &stated.value, stated.sensitive),
                (&violation.path, &violation.value, violation.sensitive),
                "case {case:?}: expected the path and value half of {violation:?}, got \
                 {stated:?}"
            );
        }
    }
}
