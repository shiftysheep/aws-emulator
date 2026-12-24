// SPDX-License-Identifier: CC0-1.0

//! The ORDER this front door lists an enumerated type's admissible values in when it refuses a
//! value outside that type.
//!
//! A constraint refusal of such a value names the values the type admits — `Member must satisfy
//! enum value set: [ … ]` — and the order they are listed in is this front door's rather than
//! the model's: the values are held in a TABLE keyed on each value's own text and the table is
//! enumerated, so a refusal lists them by ascending bucket, a bucket being the low bits of the
//! value's string hash, with two values that share a bucket read from the head each was pushed
//! onto ([`::service_common::validation_message::in_hashed_enum_order`], this tree's one
//! derivation of that order). The model's declaration order is not what a caller reads.
//!
//! The order is computed from the declared values themselves, so it belongs to the enumerated
//! TYPE and not to a member, an operation, a binding or a depth: every member of every
//! operation targeting one type is listed alike, and a type this model gains is listed by the
//! same derivation without a row anywhere. Nothing is added to or dropped from the set — only
//! its order moves.
//!
//! Nothing about the SENTENCE is this module's. The clause of each violation is the
//! framework's own ([`Violation::message`]) and the envelope it sits in is the framework's own
//! too, read back through the shared home for boundary-refusal wording
//! ([`::service_common::validation_message::envelope_over`]), so a refusal stated here and one
//! the framework's walk states differ in the order of a value set and in nothing else — not in
//! the member path, the value half, the count word, the separator or any other requirement.

use ::service_common::validation_message::{envelope_over, in_hashed_enum_order};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// The error code AWS answers a constraint refusal with on this service's protocol, and the
/// code the framework's own default picks there — restated beside the message so a chosen
/// message always travels with its matching code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `refusal` as this front door states it: every enumerated type's value set listed in the
/// order the table of those values is walked, and every other half of every clause the
/// framework's own.
///
/// `None` for anything that is not a constraint refusal — an unauthenticated caller keeps the
/// framework's 403 code and wording — and `None` when there is no clause to state.
pub(super) fn as_stated(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The clause and the envelope are read back out of the framework rather than through the
    // shared whole-refusal entry point: that one ALSO drops a `@pattern`'s anchors and states a
    // collection with no value at all, two renderings this service's refusals do not carry, so
    // going through it would change wording this fix must leave alone.
    let clauses: Vec<String> = violations.iter().map(stated_clause).collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: envelope_over(&clauses)?,
    })
}

/// One violation's clause, with an enumerated type's value set listed in the order this front
/// door lists one and everything else exactly as the framework wrote it.
fn stated_clause(violation: &Violation) -> String {
    in_hashed_enum_order(violation).message()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// The violation the framework's walk hands over for a value outside the enumerated type
    /// whose admissible values are `declared`, reported at `path`.
    fn enum_violation(path: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some("NotAModelledValue".to_string()),
            sensitive: false,
        }
    }

    /// The values a clause lists, read back off a stated message.
    fn listed(message: &str) -> Vec<String> {
        let (_, set) = message
            .split_once("enum value set: [")
            .unwrap_or_else(|| panic!("the message states no enum value set: {message:?}"));
        let (set, _) = set
            .split_once(']')
            .unwrap_or_else(|| panic!("the stated set is unterminated: {message:?}"));
        set.split(", ").map(str::to_string).collect()
    }

    /// RULE: a set is RE-ORDERED, never changed — every value the model declares for the type
    /// is listed exactly once, whatever the size of the set.
    ///
    /// The rows span the widths this model declares, from a one-value type through a
    /// two-value type to the widest status set it carries.
    #[test]
    fn every_declared_value_is_listed_exactly_once() {
        for declared in [
            crate::ops::types::FIREWALL_DOMAIN_IMPORT_OPERATION_VALUES,
            crate::ops::types::SORT_ORDER_VALUES,
            crate::ops::types::BLOCK_RESPONSE_VALUES,
            crate::ops::types::FIREWALL_DOMAIN_UPDATE_OPERATION_VALUES,
            crate::ops::types::RESOLVER_RULE_ASSOCIATION_STATUS_VALUES,
            crate::ops::types::IP_ADDRESS_STATUS_VALUES,
        ] {
            let stated = listed(&stated_clause(&enum_violation("member", declared)));
            let mut sorted_stated = stated.clone();
            sorted_stated.sort_unstable();
            let mut sorted_declared: Vec<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            sorted_declared.sort_unstable();
            assert_eq!(
                sorted_stated, sorted_declared,
                "case {declared:?}: the listed set is the declared one re-ordered, got {stated:?}"
            );
        }
    }

    /// RULE: re-ordering a set restates the SET and nothing else — the member path, the
    /// rejected value and whether that value is withheld reach the clause exactly as the
    /// framework's walk reported them, whatever the constraint class.
    #[test]
    fn only_the_listed_set_is_restated() {
        let refused = enum_violation(
            "filters.1.member.name",
            crate::ops::types::BLOCK_RESPONSE_VALUES,
        );
        // (case, the violation the walk reported)
        let rows = [
            (
                "a length maximum",
                Violation {
                    kind: ViolationKind::MaxLength(64),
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
                "a range maximum",
                Violation {
                    kind: ViolationKind::MaxValue("100".to_string()),
                    ..refused.clone()
                },
            ),
            (
                "a pattern",
                Violation {
                    kind: ViolationKind::Pattern("^[0-9a-zA-Z]+$".to_string()),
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
            let stated = stated_clause(&violation);
            assert_eq!(
                stated,
                violation.message(),
                "case {case:?}: expected the framework's own clause, got {stated:?}"
            );
        }

        // The one class that IS restated keeps every other half of its clause: the member
        // path, the rejected value, and — for a member whose value the walk withholds — the
        // absence of that value.
        // (case, the violation the walk reported, the half the clause opens with)
        for (case, violation, opening) in [
            (
                "a value outside an enum",
                refused.clone(),
                "Value 'NotAModelledValue' at 'filters.1.member.name' failed to satisfy \
                 constraint: Member must satisfy enum value set: [",
            ),
            (
                "a value the walk withholds",
                Violation {
                    sensitive: true,
                    ..refused.clone()
                },
                "Value at 'filters.1.member.name' failed to satisfy constraint: Member must \
                 satisfy enum value set: [",
            ),
        ] {
            let stated = stated_clause(&violation);
            assert!(
                stated.starts_with(opening),
                "case {case:?}: expected the clause to open {opening:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the envelope a stated refusal sits in is AWS's own, inflected for the number of
    /// clauses and joining two clauses with `; `, and the code travels with it.
    #[test]
    fn the_envelope_is_the_one_aws_states() {
        let one = enum_violation("sortOrder", crate::ops::types::SORT_ORDER_VALUES);
        let other = enum_violation("blockResponse", crate::ops::types::BLOCK_RESPONSE_VALUES);
        // (case, the violations the walk reported, the envelope they are stated in)
        for (case, violations, expected) in [
            (
                "one clause",
                vec![one.clone()],
                format!("1 validation error detected: {}", stated_clause(&one)),
            ),
            (
                "two clauses",
                vec![one.clone(), other.clone()],
                format!(
                    "2 validation errors detected: {}; {}",
                    stated_clause(&one),
                    stated_clause(&other)
                ),
            ),
        ] {
            let stated = as_stated(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: the code must travel with the message, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected the envelope {expected:?}, got {:?}",
                stated.message
            );
        }

        // An authentication refusal is not a constraint refusal, so it keeps the framework's
        // own code and wording.
        assert!(
            as_stated(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": the framework's own refusal must be kept"
        );
    }
}
