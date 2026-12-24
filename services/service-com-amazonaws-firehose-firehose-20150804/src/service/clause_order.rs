// SPDX-License-Identifier: CC0-1.0

//! The order this service states the clauses of ONE `ValidationException` in.
//!
//! A request may break several modelled constraints at once, and the refusal states one
//! clause per violation in a single message. The order those clauses appear in is NOT the
//! order the framework's validating walk collected them in — that is the order the input
//! shape declares its members, and this endpoint's refusals are recorded stating a
//! `@length` CEILING clause ahead of a `@pattern` clause whose member the model declares
//! EARLIER, at a shallower place in the same request. So the clause order here is decided by
//! the CONSTRAINT CLASS and not by where in the request the member sits: every clause about
//! a value outside a `@length` bound its member declares is stated first — the ceiling, then
//! the floor — then every clause about a value outside the expression its member admits,
//! then every other requirement, with the walk's own order kept among the clauses of one
//! class.
//!
//! The ceiling is a measure of the value the expression is then read over, which is why it
//! is stated first; the `@length` FLOOR is stated behind the ceiling and still ahead of the
//! expression, as a recorded refusal of a stream name shorter than the member admits shows —
//! both bounds are measures OF the value the expression is read over
//! (`service_common::validation_message::in_length_ceiling_first_order` and
//! `in_length_bounds_first_order` are those recorded orders at other front doors).
//!
//! Only the ORDER is decided here. Each clause, its member path and its requirement sentence
//! are built by the one renderer in the parent module, so a refusal this order is applied to
//! cannot word a constraint differently from one it is not.
//!
//! Why it is this service's own and not the tree's: the shared orders over the clauses of a
//! refusal (`service_common::validation_message`) each re-order the clauses of ONE member
//! and leave the members themselves where the walk found them, which no order of the classes
//! alone can express — and which of the two `@length` bounds a front door states ahead of the
//! expression is decided by that endpoint's own recordings either way.

use smithy_server_runtime::{Violation, ViolationKind};

/// Where one violation's clause sits in the refusal: the lower the rank, the earlier the
/// clause is stated.
///
/// Ranking rather than sorting by variant keeps the comparison total and leaves
/// [`ViolationKind`] (which is `#[non_exhaustive]`) free to grow: a class this service has
/// no order for lands in the last bucket and keeps the walk's own position.
fn clause_rank(kind: &ViolationKind) -> u8 {
    match kind {
        ViolationKind::MaxLength(_) => 0,
        ViolationKind::MinLength(_) => 1,
        ViolationKind::Pattern(_) => 2,
        _ => 3,
    }
}

/// The violations of one refusal in the order this service states them.
///
/// The sort is STABLE, so two violations of the same class keep the order the walk collected
/// them in — the order the input shape declares the members they were reported at — and the
/// walk hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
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

    /// A `@length` ceiling is stated ahead of a `@pattern`, whichever of the two the walk
    /// reported first and whatever depth each member sits at.
    #[test]
    fn a_length_ceiling_is_stated_ahead_of_an_expression() {
        // (case, the violations as the walk collected them, the order they are stated in)
        let cases: Vec<(&str, Vec<Violation>, Vec<&str>)> = vec![
            (
                "an expression on an outer member, reported before a ceiling on a nested one",
                vec![
                    reported(
                        "snowflakeDestinationConfiguration.accountUrl",
                        ViolationKind::Pattern(r"^.+?\.snowflakecomputing\.com$".to_string()),
                    ),
                    reported(
                        "snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN",
                        ViolationKind::MaxLength(512),
                    ),
                ],
                vec![
                    "snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN",
                    "snowflakeDestinationConfiguration.accountUrl",
                ],
            ),
            (
                "a ceiling the walk already reported first",
                vec![
                    reported("deliveryStreamName", ViolationKind::MaxLength(64)),
                    reported(
                        "snowflakeDestinationConfiguration.accountUrl",
                        ViolationKind::Pattern(r"^.+?\.snowflakecomputing\.com$".to_string()),
                    ),
                ],
                vec![
                    "deliveryStreamName",
                    "snowflakeDestinationConfiguration.accountUrl",
                ],
            ),
            (
                "a ceiling and an expression on the SAME member",
                vec![
                    reported(
                        "httpEndpointDestinationConfiguration.endpointConfiguration.name",
                        ViolationKind::Pattern(r"^(?!\s*$).+$".to_string()),
                    ),
                    reported(
                        "httpEndpointDestinationConfiguration.endpointConfiguration.name",
                        ViolationKind::MaxLength(256),
                    ),
                ],
                vec![
                    "httpEndpointDestinationConfiguration.endpointConfiguration.name",
                    "httpEndpointDestinationConfiguration.endpointConfiguration.name",
                ],
            ),
        ];

        for (case, violations, expected) in cases {
            let actual = stated(&violations);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            let kinds: Vec<&ViolationKind> = as_this_service_states_them(&violations)
                .into_iter()
                .map(|violation| &violation.kind)
                .collect();
            assert!(
                matches!(kinds.first(), Some(ViolationKind::MaxLength(_))),
                "case {case:?}: the ceiling clause is stated first, got {kinds:?}"
            );
        }
    }

    /// Clauses of ONE class keep the order the walk collected them in, however many of them
    /// one request produces.
    #[test]
    fn clauses_of_one_class_keep_the_walks_order() {
        let pattern = r"^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";
        let violations = vec![
            reported(
                "tags.1.member.key",
                ViolationKind::Pattern(pattern.to_string()),
            ),
            reported(
                "tags.2.member.key",
                ViolationKind::Pattern(pattern.to_string()),
            ),
            reported(
                "tags.3.member.key",
                ViolationKind::Pattern(pattern.to_string()),
            ),
        ];
        let actual = stated(&violations);
        assert_eq!(
            actual,
            vec![
                "tags.1.member.key",
                "tags.2.member.key",
                "tags.3.member.key"
            ],
            "the clauses of one class keep the walk's order, got {actual:?}"
        );

        let ceilings = vec![
            reported("deliveryStreamName", ViolationKind::MaxLength(64)),
            reported(
                "snowflakeDestinationConfiguration.roleARN",
                ViolationKind::MaxLength(512),
            ),
        ];
        let actual = stated(&ceilings);
        assert_eq!(
            actual,
            vec![
                "deliveryStreamName",
                "snowflakeDestinationConfiguration.roleARN"
            ],
            "two ceilings keep the walk's order, got {actual:?}"
        );
    }

    /// Every other requirement is stated behind the expression, in the walk's order — the
    /// `@length` floor excepted, which is stated with the ceiling ahead of it.
    #[test]
    fn every_other_requirement_stays_behind_the_expression() {
        let violations = vec![
            reported("deliveryStreamName", ViolationKind::MinLength(1)),
            reported(
                "snowflakeDestinationConfiguration.s3Configuration",
                ViolationKind::MissingRequiredMember,
            ),
            reported(
                "extendedS3DestinationConfiguration.compressionFormat",
                ViolationKind::EnumValue(vec!["GZIP".to_string(), "UNCOMPRESSED".to_string()]),
            ),
            reported(
                "snowflakeDestinationConfiguration.accountUrl",
                ViolationKind::Pattern(r"^.+?\.snowflakecomputing\.com$".to_string()),
            ),
            reported(
                "snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN",
                ViolationKind::MaxLength(512),
            ),
        ];
        let actual = stated(&violations);
        assert_eq!(
            actual,
            vec![
                "snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN",
                "deliveryStreamName",
                "snowflakeDestinationConfiguration.accountUrl",
                "snowflakeDestinationConfiguration.s3Configuration",
                "extendedS3DestinationConfiguration.compressionFormat",
            ],
            "the length bounds, then the expression, then every other requirement in the walk's \
             order, got {actual:?}"
        );
    }

    /// A `@length` FLOOR and the `@pattern` of ONE member: the bound opens the member's
    /// clauses, whichever order the walk reported them in — the recorded refusal of a stream
    /// name shorter than the member admits.
    #[test]
    fn a_length_floor_is_stated_ahead_of_an_expression() {
        let grammar = ViolationKind::Pattern(r"^[a-zA-Z0-9_.-]+$".to_string());
        for (case, violations) in [
            (
                "the expression reported first",
                vec![
                    reported("deliveryStreamName", grammar.clone()),
                    reported("deliveryStreamName", ViolationKind::MinLength(1)),
                ],
            ),
            (
                "the floor reported first",
                vec![
                    reported("deliveryStreamName", ViolationKind::MinLength(1)),
                    reported("deliveryStreamName", grammar.clone()),
                ],
            ),
        ] {
            let kinds: Vec<&ViolationKind> = as_this_service_states_them(&violations)
                .into_iter()
                .map(|violation| &violation.kind)
                .collect();
            assert!(
                matches!(kinds.first(), Some(ViolationKind::MinLength(_))),
                "case {case:?}: the floor clause is stated first, got {kinds:?}"
            );
        }
    }

    /// The order moves clauses and changes nothing else: the same violations come back, each
    /// as the walk reported it.
    #[test]
    fn nothing_but_the_order_changes() {
        let violations = vec![
            reported(
                "snowflakeDestinationConfiguration.accountUrl",
                ViolationKind::Pattern(r"^.+?\.snowflakecomputing\.com$".to_string()),
            ),
            reported(
                "snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN",
                ViolationKind::MaxLength(512),
            ),
        ];
        let mut messages: Vec<String> = as_this_service_states_them(&violations)
            .into_iter()
            .map(Violation::message)
            .collect();
        messages.sort();
        let mut reported_messages: Vec<String> = violations.iter().map(Violation::message).collect();
        reported_messages.sort();
        assert_eq!(
            messages, reported_messages,
            "the same violations come back, got {messages:?}"
        );
    }

    /// An empty refusal and a single-clause refusal are left exactly as they are.
    #[test]
    fn a_refusal_of_at_most_one_clause_is_untouched() {
        assert!(
            stated(&[]).is_empty(),
            "no violation, no clause to order, got {:?}",
            stated(&[])
        );
        let one = vec![reported("deliveryStreamName", ViolationKind::MinLength(1))];
        let actual = stated(&one);
        assert_eq!(
            actual,
            vec!["deliveryStreamName"],
            "one violation is stated as it was reported, got {actual:?}"
        );
    }
}
