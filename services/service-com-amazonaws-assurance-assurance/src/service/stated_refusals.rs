// SPDX-License-Identifier: CC0-1.0

//! How this service words a request its own request boundary refused, before any handler ran.
//!
//! # The rule
//!
//! A modelled constraint is a requirement about the REQUEST, so a value outside one is refused
//! at the boundary and never reaches a handler: the framework's own walk collects the
//! violations and asks this service for the words
//! ([`smithy_server_runtime::Service::override_refusal`]). The envelope, the member paths and
//! every requirement sentence are the shared AWS rendering
//! (`service_common::validation_message`), so nothing about them is spelled twice. What this
//! module decides is the four things that are this service's own, each read off its recorded
//! refusals:
//!
//! * a clause states NO value half at all — the member and what it had to satisfy are the
//!   whole clause, whatever constraint class it broke, so a caller's own input is never echoed
//!   back, and a member the request never CARRIED is named with no `null` in place of the
//!   value it never sent;
//! * a `@pattern` requirement quotes the expression WITHOUT the `^`…`$` pair the model wraps
//!   around it (`service_common::validation::unanchored`) — what the service publishes is the
//!   expression, and the anchoring is how the model makes the match total — except for a
//!   member whose model publishes only the OPEN ARN placeholder, which is quoted as the
//!   expression this service's front door actually holds such a value to
//!   ([`super::published_patterns`]);
//! * the clauses of ONE member are stated with that member's `@pattern` ahead of every bound
//!   on the same value ([`stated_order`]), rather than in the order the walk happens to run
//!   its checks in: the expression is the shape of the value and a `@length` bound is a
//!   measure of it;
//! * an enumerated type's value set is listed in the order the HASH TABLE of its admissible
//!   values is walked (`service_common::validation_message::in_hashed_enum_order`, the tree's
//!   one derivation of that order) rather than in the order the model happens to declare
//!   them — ascending bucket of each value's own string hash, a shared bucket read from the
//!   head it was pushed onto. The order is computed from the admissible values themselves, so
//!   it belongs to the enumerated TYPE: one type is listed alike wherever it is carried, and a
//!   type the model gains needs no row anywhere.
//!
//! The CHECK is untouched by all four: a value is still held to the expression the model
//! declares (and, for the placeholder above, to the narrower class the front door applies), and
//! to exactly the value set the model admits; only the words change.

use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    aws_validation_refusal_withholding_violations_with, in_hashed_enum_order,
    in_pattern_first_order,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// What this service answers a boundary constraint refusal with: the AWS envelope over one
/// clause per violation, under the code the framework answers such a refusal with.
///
/// `None` for anything that is not a constraint refusal — an unauthenticated caller keeps the
/// framework's own 403 code and wording — and for a refusal carrying no violation at all, so
/// the framework's own rendering stands wherever this states nothing.
pub(crate) fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    refused(violations)
}

/// The same answer for violations a caller already holds — the front that applies the class
/// this service's own validator measures an ARN against ([`super::published_patterns`]) — so a
/// clause about one member reads the same whichever stage of the boundary found it.
pub(crate) fn refused(violations: &[Violation]) -> Option<Refused> {
    let stated = Refusal::Invalid(stated_order(violations));
    aws_validation_refusal_withholding_violations_with(&stated, quoted_expression, withholds_value)
}

/// The violations of one refusal as this service states them: the members in the order the
/// validating walk found them, and within ONE member the `@pattern` it must match ahead of
/// every bound on that same value
/// (`service_common::validation_message::in_pattern_first_order`, the tree's one home for that
/// order), each enumerated type's value set listed in the order the hash table of its
/// admissible values is walked
/// (`service_common::validation_message::in_hashed_enum_order`, the tree's one derivation of
/// that order), which is not the order the model declares those values in. That listing is a
/// function of the admissible values alone, so the member that carried one, the operation that
/// carried that member and the depth it sat at do not enter into it.
///
/// Only the ORDER changes — of the clauses, and of the values one clause lists: each clause,
/// its member path and its requirement stay the shared rendering's, so this cannot word a
/// constraint differently from a service that keeps the walk's order.
fn stated_order(violations: &[Violation]) -> Vec<Violation> {
    in_pattern_first_order(violations)
        .into_iter()
        .map(in_hashed_enum_order)
        .collect()
}

/// The expression a `@pattern` clause of this service quotes, from the one the MODEL declares.
///
/// The published rendering of a model expression ([`unanchored`]) for every member whose
/// expression this service applies as published, and the expression this service's front door
/// actually holds a value to for a member whose model publishes only the open ARN placeholder
/// ([`super::published_patterns::published_expression`]) — the one member class where the
/// declared expression is not what the service enforces.
fn quoted_expression(declared: &str) -> String {
    super::published_patterns::published_expression(declared)
        .map_or_else(|| unanchored(declared), str::to_string)
}

/// Whether the clause for `violation` states no value at all: every clause of this service
/// does.
///
/// A constant of this service rather than a property of the violation — the requirement is
/// what the member had to satisfy, and neither the bytes a caller submitted nor the `null` the
/// framework writes for a member it never carried is part of that. It is still asked per
/// violation, because that is the seam the shared rendering decides a clause's value half at.
fn withholds_value(_violation: &Violation) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use ::smithy_server_runtime::ViolationKind;

    use super::*;

    /// One violation about `path`, as the walk reports it: with the value the caller sent.
    fn about(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    /// The whole message of a refusal carrying ONE clause about `member`.
    fn one_error(member: &str, requirement: &str) -> String {
        format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             {requirement}"
        )
    }

    /// The requirement sentence for an expression `pattern`, as a clause quotes it.
    fn expression(pattern: &str) -> String {
        format!("Member must satisfy regular expression pattern: {pattern}")
    }

    /// RULE: a clause states the member and the requirement and nothing of the value the
    /// caller sent, with a `@pattern` quoted without the pair the model wraps it in.
    ///
    /// The rows span what the rule generalises over: which constraint class was broken (an
    /// expression, each `@length` bound, a `@range` bound, a value set, an absent member) and
    /// which shape of expression the member declares — a counted class, a character class, a
    /// first-character-then-rest pair, and the open ARN placeholder this service's front door
    /// narrows.
    #[test]
    fn a_clause_states_the_requirement_and_no_submitted_value() {
        // (case, the violation as the walk reports it, the whole message)
        let rows: Vec<(&str, Violation, String)> = vec![
            (
                "a counted expression",
                about(
                    "inviteeAccountId",
                    ViolationKind::Pattern("^[0-9]{12}$".to_string()),
                ),
                one_error("inviteeAccountId", &expression("[0-9]{12}")),
            ),
            (
                "a character class",
                about(
                    "environmentName",
                    ViolationKind::Pattern("^[a-zA-Z0-9._-]+$".to_string()),
                ),
                one_error("environmentName", &expression("[a-zA-Z0-9._-]+")),
            ),
            (
                "a first character and a rest",
                about(
                    "assignmentId",
                    ViolationKind::Pattern(r"^[a-zA-Z0-9][a-zA-Z0-9\-_:/.]*$".to_string()),
                ),
                one_error(
                    "assignmentId",
                    &expression(r"[a-zA-Z0-9][a-zA-Z0-9\-_:/.]*"),
                ),
            ),
            (
                "the open ARN placeholder",
                about("actorArn", ViolationKind::Pattern("^arn:.+$".to_string())),
                one_error(
                    "actorArn",
                    &expression(super::super::published_patterns::PUBLISHED_ARN_EXPRESSION),
                ),
            ),
            (
                "a length floor",
                about("inviteeAccountId", ViolationKind::MinLength(12)),
                one_error(
                    "inviteeAccountId",
                    "Member must have length greater than or equal to 12",
                ),
            ),
            (
                "a length ceiling",
                about("environmentName", ViolationKind::MaxLength(128)),
                one_error(
                    "environmentName",
                    "Member must have length less than or equal to 128",
                ),
            ),
            (
                "a value above a range",
                about("maxResults", ViolationKind::MaxValue("100".to_string())),
                one_error(
                    "maxResults",
                    "Member must have value less than or equal to 100",
                ),
            ),
            (
                "a value outside an enumerated set",
                about(
                    "aggregationLevels.1.member",
                    ViolationKind::EnumValue(vec![
                        "ACTION".to_string(),
                        "RESOURCE".to_string(),
                        "SESSION".to_string(),
                    ]),
                ),
                one_error(
                    "aggregationLevels.1.member",
                    "Member must satisfy enum value set: [RESOURCE, SESSION, ACTION]",
                ),
            ),
            (
                "a member the request never carried",
                Violation {
                    path: "environmentArn".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                one_error("environmentArn", "Member must not be null"),
            ),
        ];

        for (case, violation, expected) in rows {
            let answered = constraint_refusal(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                answered.code, "ValidationException",
                "case {case:?}: expected the constraint refusal's own code, got {:?}",
                answered.code
            );
            assert_eq!(
                answered.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answered.message
            );
        }
    }

    /// RULE: within one member the `@pattern` clause is stated before every bound on the same
    /// value, with the members left in the order the walk found them, and the clauses joined
    /// in one counted envelope.
    ///
    /// The rows span what the rule generalises over: which bound shares the member with the
    /// expression, how many clauses one member earns, and how many members one request breaks.
    #[test]
    fn a_members_expression_is_stated_before_its_bounds() {
        /// One case: its name, the violations as the walk reports them, and the clause order
        /// they are stated in, each clause as (member, constraint class).
        type Case = (
            &'static str,
            Vec<Violation>,
            Vec<(&'static str, &'static str)>,
        );

        let rows: Vec<Case> = vec![
            (
                "a length floor broken with the expression",
                vec![
                    about("inviteeAccountId", ViolationKind::MinLength(12)),
                    about(
                        "inviteeAccountId",
                        ViolationKind::Pattern("^[0-9]{12}$".to_string()),
                    ),
                ],
                vec![
                    ("inviteeAccountId", "pattern"),
                    ("inviteeAccountId", "minLength"),
                ],
            ),
            (
                "a length ceiling broken with the expression",
                vec![
                    about("environmentName", ViolationKind::MaxLength(128)),
                    about(
                        "environmentName",
                        ViolationKind::Pattern("^[a-zA-Z0-9._-]+$".to_string()),
                    ),
                ],
                vec![
                    ("environmentName", "pattern"),
                    ("environmentName", "maxLength"),
                ],
            ),
            (
                "two members, one of them broken twice",
                vec![
                    about("project", ViolationKind::MinLength(1)),
                    about("queryId", ViolationKind::MaxLength(2048)),
                    about(
                        "queryId",
                        ViolationKind::Pattern("^[A-Za-z0-9_-]+$".to_string()),
                    ),
                ],
                vec![
                    ("project", "minLength"),
                    ("queryId", "pattern"),
                    ("queryId", "maxLength"),
                ],
            ),
            (
                "one member broken once, which nothing moves",
                vec![about(
                    "domainPrefix",
                    ViolationKind::Pattern("^[a-z][a-z0-9-]{1,62}[a-z0-9]$".to_string()),
                )],
                vec![("domainPrefix", "pattern")],
            ),
        ];

        for (case, violations, expected) in rows {
            let ordered = stated_order(&violations);
            let stated: Vec<(&str, &str)> = ordered
                .iter()
                .map(|violation| {
                    (
                        violation.path.as_str(),
                        match violation.kind {
                            ViolationKind::Pattern(_) => "pattern",
                            ViolationKind::MinLength(_) => "minLength",
                            ViolationKind::MaxLength(_) => "maxLength",
                            _ => "other",
                        },
                    )
                })
                .collect();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );

            // And the MESSAGE states those clauses in that order, in one counted envelope.
            let answered = refused(&violations)
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            let count = violations.len();
            let plural = if count == 1 { "error" } else { "errors" };
            let opening = format!("{count} validation {plural} detected: ");
            assert!(
                answered.message.starts_with(&opening),
                "case {case:?}: expected the envelope {opening:?}, got {:?}",
                answered.message
            );
            let mut at = 0usize;
            for (member, class) in &expected {
                let marker = format!("Value at '{member}' failed to satisfy constraint: ");
                let found = answered.message[at..].find(&marker).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a clause about {member} ({class}) after \
                         position {at} in {:?}",
                        answered.message
                    )
                });
                at += found + marker.len();
            }
        }
    }

    /// RULE: a refusal that is not about the request's own shape keeps the framework's
    /// wording, so an unauthenticated caller is not restated as a validation failure.
    #[test]
    fn a_refusal_that_is_not_a_constraint_failure_is_left_alone() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": expected the framework's own wording, got a \
             stated refusal"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "case \"no violation at all\": expected the framework's own wording, got a stated \
             refusal"
        );
    }
}
