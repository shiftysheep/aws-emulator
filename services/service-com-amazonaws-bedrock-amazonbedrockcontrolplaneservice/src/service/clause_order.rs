// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states the clauses of ONE `ValidationException` in.
//!
//! A request may break several modelled constraints at once, and the refusal states one
//! clause per offending member in a single message ([`super::validation::envelope`]). The
//! order those clauses appear in is NOT the order the framework's validating walk collected
//! them in — that order is the input shape's member order, which is a fact about the model
//! rather than about the request. This endpoint's refusals are recorded stating:
//!
//! * the `@length` CEILING a value broke ahead of the `@pattern` clause of that SAME value, and
//! * an enumerated-value-set clause ahead of a `@pattern` clause whose member the model
//!   declares EARLIER and at a deeper place in the same request.
//!
//! Neither is expressible as a re-ordering of one member's clauses with the members left
//! where the walk found them (the orders
//! `service_common::validation_message::in_pattern_first_order` and its variants each do
//! exactly that), so the order here is decided by the CONSTRAINT CLASS alone and not by
//! where in the request the member sits: every clause about a value outside the SET its
//! member admits is stated first, then every requirement that MEASURES a value — the length
//! and range bounds, an absent required member, a repeated element — and last every clause
//! about a value outside the EXPRESSION its member admits, with the walk's own order kept
//! among the clauses of one class.
//!
//! The reading behind that order: the value set is the whole vocabulary its member admits and
//! the measures are taken over the value as it arrived, while the expression is the shape a
//! value of that member must have — the requirement a caller is left with once every other one
//! has been stated.
//!
//! Only the ORDER is decided here. Each clause, its member path, the subject it opens with
//! and its requirement sentence are built by the one renderer in [`super::validation`], so a
//! refusal this order is applied to cannot word a constraint differently from one it is not,
//! and the COUNT the envelope states is unchanged — the same clauses in another order.

use smithy_server_runtime::{Violation, ViolationKind};

/// Where one violation's clause sits in the refusal: the lower the rank, the earlier the
/// clause is stated.
///
/// Ranking rather than sorting by variant keeps the comparison total and leaves
/// [`ViolationKind`] (which is `#[non_exhaustive]`) free to grow: a class this service has no
/// recorded order for lands in the last bucket and keeps the walk's own position.
fn clause_rank(kind: &ViolationKind) -> u8 {
    match kind {
        ViolationKind::EnumValue(_) => 0,
        ViolationKind::Pattern(_) => 2,
        _ => 1,
    }
}

/// The violations of one refusal in the order this service states them.
///
/// The sort is STABLE, so two violations of one class keep the order the walk collected them
/// in — the order the input shape declares the members they were reported at, and the element
/// order within one collection — and the walk hands over at most its own ceiling of
/// violations (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the
/// framework rather than by one request.
#[must_use]
pub(super) fn as_this_service_states_them(violations: &[Violation]) -> Vec<&Violation> {
    let mut keyed: Vec<(u8, &Violation)> = violations
        .iter()
        .map(|violation| (clause_rank(&violation.kind), violation))
        .collect();
    keyed.sort_by_key(|(rank, _)| *rank);
    keyed.into_iter().map(|(_, violation)| violation).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` reported at `path`, as the framework's walk reports one.
    fn reported(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// The paths of `violations` in the order this service states them.
    fn stated(violations: &[Violation]) -> Vec<&str> {
        as_this_service_states_them(violations)
            .into_iter()
            .map(|violation| violation.path.as_str())
            .collect()
    }

    /// The value set, then every requirement that measures the value, then the expression —
    /// whichever order the walk reported them in, on one member or across members at any
    /// depth.
    #[test]
    fn the_classes_are_stated_set_then_every_bound_then_expression() {
        // (case, the violations as the walk collected them, the order they are stated in)
        let cases: Vec<(&str, Vec<Violation>, Vec<&str>)> = vec![
            (
                "a ceiling and an expression on the SAME member, the expression reported first",
                vec![
                    reported(
                        "buildWorkflowId",
                        ViolationKind::Pattern("^[a-f0-9]{8}$".to_string()),
                    ),
                    reported("buildWorkflowId", ViolationKind::MaxLength(36)),
                ],
                vec!["buildWorkflowId", "buildWorkflowId"],
            ),
            (
                "an expression on a NESTED member, reported before a value set on a \
                 top-level one",
                vec![
                    reported(
                        "inputDataConfig.s3InputDataConfig.s3Uri",
                        ViolationKind::Pattern("^s3://.*$".to_string()),
                    ),
                    reported(
                        "modelInvocationType",
                        ViolationKind::EnumValue(vec![
                            "InvokeModel".to_string(),
                            "Converse".to_string(),
                        ]),
                    ),
                ],
                vec![
                    "modelInvocationType",
                    "inputDataConfig.s3InputDataConfig.s3Uri",
                ],
            ),
            (
                "every class at once, the walk reporting them in the model's member order",
                vec![
                    reported("jobName", ViolationKind::MinLength(1)),
                    reported("outputDataConfig", ViolationKind::MissingRequiredMember),
                    reported(
                        "roleArn",
                        ViolationKind::Pattern("^arn:aws:iam::.*$".to_string()),
                    ),
                    reported("timeoutDurationInHours", ViolationKind::MaxValue("168".to_string())),
                    reported(
                        "modelInvocationType",
                        ViolationKind::EnumValue(vec!["InvokeModel".to_string()]),
                    ),
                    reported("tags", ViolationKind::UniqueItems),
                ],
                vec![
                    "modelInvocationType",
                    "jobName",
                    "outputDataConfig",
                    "timeoutDurationInHours",
                    "tags",
                    "roleArn",
                ],
            ),
        ];

        for (case, violations, expected) in cases {
            let actual = stated(&violations);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Clauses of ONE class keep the order the walk collected them in, however many of them
    /// one request produces — the elements of one collection included.
    #[test]
    fn clauses_of_one_class_keep_the_walks_order() {
        let pattern = r"^[a-zA-Z0-9\s._:/=+@-]*$";
        let elements = vec![
            reported("tagKeys.1.member", ViolationKind::Pattern(pattern.to_string())),
            reported("tagKeys.2.member", ViolationKind::Pattern(pattern.to_string())),
            reported("tagKeys.3.member", ViolationKind::Pattern(pattern.to_string())),
        ];
        let actual = stated(&elements);
        assert_eq!(
            actual,
            vec!["tagKeys.1.member", "tagKeys.2.member", "tagKeys.3.member"],
            "the clauses of one class keep the walk's order, got {actual:?}"
        );

        let ceilings = vec![
            reported("buildWorkflowId", ViolationKind::MaxLength(36)),
            reported("testCaseId", ViolationKind::MaxLength(12)),
        ];
        let actual = stated(&ceilings);
        assert_eq!(
            actual,
            vec!["buildWorkflowId", "testCaseId"],
            "two ceilings keep the walk's order, got {actual:?}"
        );
    }

    /// The order moves clauses and changes nothing else: the same violations come back, each
    /// as the walk reported it, and none is dropped or duplicated.
    #[test]
    fn nothing_but_the_order_changes() {
        let violations = vec![
            reported("testCaseId", ViolationKind::MaxLength(12)),
            reported(
                "testCaseId",
                ViolationKind::Pattern("^[0-9A-Z]{12}$".to_string()),
            ),
            reported(
                "buildWorkflowType",
                ViolationKind::EnumValue(vec!["INGEST_CONTENT".to_string()]),
            ),
        ];
        let mut messages: Vec<String> = as_this_service_states_them(&violations)
            .into_iter()
            .map(Violation::message)
            .collect();
        messages.sort();
        let mut reported_messages: Vec<String> =
            violations.iter().map(Violation::message).collect();
        reported_messages.sort();
        assert_eq!(
            messages, reported_messages,
            "the same violations come back, got {messages:?}"
        );
    }

    /// A refusal of at most one clause is left exactly as it is.
    #[test]
    fn a_refusal_of_at_most_one_clause_is_untouched() {
        assert!(
            stated(&[]).is_empty(),
            "no violation, no clause to order, got {:?}",
            stated(&[])
        );
        let one = vec![reported("testCaseId", ViolationKind::MaxLength(12))];
        let actual = stated(&one);
        assert_eq!(
            actual,
            vec!["testCaseId"],
            "one violation is stated as it was reported, got {actual:?}"
        );
    }
}
