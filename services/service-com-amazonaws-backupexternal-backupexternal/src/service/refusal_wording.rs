// SPDX-License-Identifier: CC0-1.0

//! The two things this service decides about the BODY of a constraint-violation refusal
//! beyond the clause each violation states: the order the clauses run in, and the order an
//! enumerated type's admissible values are listed in inside one.
//!
//! Both are ORDERS only. Every clause, its member path, its requirement sentence and the
//! envelope around them stay with the framework and with
//! [`service_common::validation_message`], so nothing a refusal of this service SAYS can
//! drift from what another service answering the same wording says; what moves here is the
//! sequence the already-written clauses, and the already-written values, are stated in.

use smithy_server_runtime::{Refusal, Violation};

/// `refusal` with its clauses in the order this service states them.
///
/// Two orders, applied to the violations as they arrive rather than per operation, so each
/// answers for every member of every operation that breaks the constraint class it is about:
///
/// * an enumerated type's value set is listed in the order the front door's own table over
///   those values is walked ([`service_common::validation_message::in_hashed_enum_order`],
///   which derives it from the values themselves), rather than in the order the generated
///   schema presents them in;
/// * a member that broke BOTH the expression its value had to match and some bound on that
///   value is stated with the expression first
///   ([`service_common::validation_message::in_pattern_first_order`]): the expression is the
///   shape of the value and every other requirement is a bound on it. The MEMBERS keep the
///   order the validating walk reached them in.
pub(super) fn as_this_service_states(refusal: &Refusal) -> Refusal {
    let Refusal::Invalid(violations) = refusal else {
        return refusal.clone();
    };
    let listed: Vec<Violation> = violations
        .iter()
        .map(service_common::validation_message::in_hashed_enum_order)
        .collect();
    Refusal::Invalid(
        service_common::validation_message::in_pattern_first_order(&listed)
            .into_iter()
            .cloned()
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema_server::constraints::ViolationKind;

    /// A violation of `kind` at `path`, carrying the value a request sent.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("sent".to_string()),
            sensitive: false,
        }
    }

    /// Anything that is not a constraint refusal travels unchanged, so nothing but a
    /// violation list is re-ordered here.
    #[test]
    fn a_refusal_carrying_no_violation_is_unchanged() {
        let refusal = Refusal::Invalid(Vec::new());
        assert!(
            matches!(as_this_service_states(&refusal), Refusal::Invalid(violations) if violations.is_empty()),
            "an empty violation list must stay empty"
        );
    }

    /// The expression a value had to match is stated before any bound on that value, and the
    /// members stay in the order the walk reached them.
    #[test]
    fn one_member_states_its_expression_before_its_bounds() {
        let refusal = Refusal::Invalid(vec![
            violation("nextToken", ViolationKind::MinLength(1)),
            violation("nextToken", ViolationKind::Pattern("[!-~]+".to_string())),
            violation("maxResults", ViolationKind::MaxValue("100".to_string())),
        ]);
        let Refusal::Invalid(stated) = as_this_service_states(&refusal) else {
            panic!("a constraint refusal stays a constraint refusal");
        };
        let stated: Vec<(&str, &ViolationKind)> = stated
            .iter()
            .map(|violation| (violation.path.as_str(), &violation.kind))
            .collect();
        assert_eq!(
            stated,
            vec![
                (
                    "nextToken",
                    &ViolationKind::Pattern("[!-~]+".to_string())
                ),
                ("nextToken", &ViolationKind::MinLength(1)),
                ("maxResults", &ViolationKind::MaxValue("100".to_string())),
            ],
            "expected the expression first and the members left where the walk found them, \
             got {stated:?}"
        );
    }
}
