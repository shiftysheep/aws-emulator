// SPDX-License-Identifier: CC0-1.0

//! The ORDER one constraint refusal states the clauses about ONE member in, which this front
//! door states PER MEMBER rather than per constraint class.
//!
//! One value can break two requirements of the member carrying it at once — a `@length` bound
//! and the `@pattern` beside it — and the refusal then carries a clause about each, joined in
//! one counted envelope ([`super`] owns the words, this module owns only their order). Which
//! of the two comes FIRST is not derivable from the constraint classes, nor from the shape the
//! member targets, nor from the order that shape declares its constraints in: this front door
//! states a CA ARN's EXPRESSION ahead of the `@length` bound the same value broke
//! (`certificateAuthorityArn`), and the audit report's identifier the other way round — its
//! bound ahead of its expression (`auditReportId`, whose target declares `@length 36..36` with
//! a `@pattern`, `smithy_query(query="shape",shape="com.amazonaws.acmpca#AuditReportId")`),
//! while a subject attribute's `country` declares the very same pair (`@length 2..2` with a
//! `@pattern`) and is stated expression-first. WHICH of the member's two length bounds the
//! value broke does not change that member's order either: a listed member states its floor
//! and its ceiling alike ahead of its expression, and an unlisted one states its expression
//! ahead of both. So the member a clause names is the key, held here as data
//! ([`LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION`]) with the expression-first order as what
//! every member not listed keeps; a member is listed only where its OWN refusals are stated
//! that way, nothing is inferred from a neighbouring member, and a key that explained both
//! orders from the model would replace this table rather than extend it.
//!
//! What is NOT decided here: the clauses themselves, their member paths and their
//! requirements, which stay exactly as the framework's walk collected them and [`super`]
//! restates them; and the two orders a member's clauses are stated in, which are the fleet's
//! own (`service_common::validation_message::in_pattern_first_order` and
//! `in_length_bounds_first_order`). Only WHICH members state their length bounds ahead of
//! their expression is decided here, so a listed member cannot be worded differently from an
//! unlisted one, and the MEMBERS of one message stay in the order the walk found them.

use smithy_server_runtime::Violation;

/// The members whose refusals state the `@length` BOUND clause BEFORE the `@pattern` clause
/// the same value broke, by the member a clause names the value at.
///
/// `auditReportId`, the identifier of a certificate authority's audit report, is stated with
/// the bound it broke first and the expression behind it — the floor it fell under and the
/// ceiling it passed alike, since the order is the member's and not the bound's. Every other
/// member keeps the expression-first order this front door's other refusals carry, for either
/// bound.
const LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION: &[&str] = &["auditReportId"];

/// Whether the clauses about the value at `path` are stated with that member's `@length`
/// bounds first.
///
/// The member is read as the validation path's LAST segment, so one member is stated the same
/// way wherever a request carries it — at the top level, inside a nested structure, or at a
/// list element's own index.
fn states_the_length_bounds_first(path: &str) -> bool {
    let member = path.rsplit('.').next().unwrap_or(path);
    LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION.contains(&member)
}

/// `violations` in the order one refusal of this front door states them: the clauses about a
/// member of [`LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION`] stated length-bound-first, those
/// about every other member expression-first, and each member where the walk first reported
/// it.
///
/// Neither order is written here — both are the fleet's own
/// (`service_common::validation_message::in_pattern_first_order`,
/// `in_length_bounds_first_order`), each applied to the WHOLE refusal and then read for the
/// member it is to state, which makes this a GATE on those orders rather than a second copy of
/// either. A message with no clause about a listed member is handed back in the
/// expression-first order alone, which is nearly every refusal.
///
/// Each order is computed ONCE over the whole refusal rather than per member, and the walk
/// hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
#[must_use]
pub(super) fn in_stated_clause_order(violations: &[Violation]) -> Vec<&Violation> {
    use ::service_common::validation_message::{
        in_length_bounds_first_order, in_pattern_first_order,
    };

    let expression_first = in_pattern_first_order(violations);
    if !violations
        .iter()
        .any(|violation| states_the_length_bounds_first(&violation.path))
    {
        return expression_first;
    }
    let bounds_first = in_length_bounds_first_order(violations);
    let mut stated: Vec<&Violation> = Vec::with_capacity(violations.len());
    let mut grouped: Vec<&str> = Vec::new();
    for violation in expression_first {
        if !states_the_length_bounds_first(&violation.path) {
            stated.push(violation);
            continue;
        }
        // The whole member at its FIRST clause, in the order that member is stated in; its
        // later clauses were stated with it.
        if grouped.contains(&violation.path.as_str()) {
            continue;
        }
        grouped.push(violation.path.as_str());
        stated.extend(
            bounds_first
                .iter()
                .copied()
                .filter(|clause| clause.path == violation.path),
        );
    }
    stated
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// A violation of the length FLOOR of `path`.
    fn floor(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MinLength(36),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the length CEILING of `path`.
    fn ceiling(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(36),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the value RANGE of `path`, a class no member states ahead of its
    /// expression.
    fn range(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxValue("1000".to_string()),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the expression of `path`.
    fn expression(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern("^[a-z0-9]{8}$".to_string()),
            value: None,
            sensitive: false,
        }
    }

    /// The member paths and whether each clause is the expression's, as the pairs an order is
    /// compared by.
    fn stated(violations: &[&Violation]) -> Vec<(String, bool)> {
        violations
            .iter()
            .map(|violation| {
                (
                    violation.path.clone(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    /// One row of the table below: the case, the clauses as collected, and the paths with
    /// their constraint classes in the order stated.
    type Row = (&'static str, Vec<Violation>, Vec<(&'static str, bool)>);

    /// RULE: a listed member's `@length` BOUND — either one — is stated ahead of its
    /// expression, every unlisted member states its expression ahead of both of its bounds,
    /// every other constraint class stays behind the expression, and the members themselves
    /// stay where the walk reported them.
    #[test]
    fn only_a_listed_members_length_bounds_are_stated_first() {
        // (case, the clauses as collected, the paths and classes as stated)
        let rows: Vec<Row> = vec![
            (
                "a listed member under its length minimum: the bound leads",
                vec![expression("auditReportId"), floor("auditReportId")],
                vec![("auditReportId", false), ("auditReportId", true)],
            ),
            (
                "the same clauses collected bound-first: unchanged",
                vec![floor("auditReportId"), expression("auditReportId")],
                vec![("auditReportId", false), ("auditReportId", true)],
            ),
            (
                "the same member over its length maximum: the bound leads there too",
                vec![expression("auditReportId"), ceiling("auditReportId")],
                vec![("auditReportId", false), ("auditReportId", true)],
            ),
            (
                "the same member's maximum collected bound-first: unchanged",
                vec![ceiling("auditReportId"), expression("auditReportId")],
                vec![("auditReportId", false), ("auditReportId", true)],
            ),
            (
                "a listed member outside another class as well: only the bound leads",
                vec![
                    range("auditReportId"),
                    expression("auditReportId"),
                    ceiling("auditReportId"),
                ],
                vec![
                    ("auditReportId", false),
                    ("auditReportId", true),
                    ("auditReportId", false),
                ],
            ),
            (
                "a listed member nested in a structure: stated by the member, not the depth",
                vec![
                    expression("report.auditReportId"),
                    ceiling("report.auditReportId"),
                ],
                vec![
                    ("report.auditReportId", false),
                    ("report.auditReportId", true),
                ],
            ),
            (
                "an unlisted member over its maximum: the expression leads",
                vec![
                    ceiling("certificateAuthorityConfiguration.subject.country"),
                    expression("certificateAuthorityConfiguration.subject.country"),
                ],
                vec![
                    ("certificateAuthorityConfiguration.subject.country", true),
                    ("certificateAuthorityConfiguration.subject.country", false),
                ],
            ),
            (
                "an unlisted member under its minimum: the expression leads there too",
                vec![
                    floor("certificateAuthorityArn"),
                    expression("certificateAuthorityArn"),
                ],
                vec![
                    ("certificateAuthorityArn", true),
                    ("certificateAuthorityArn", false),
                ],
            ),
            (
                "both kinds of member at once: each in its own order, where it was found",
                vec![
                    floor("certificateAuthorityArn"),
                    expression("certificateAuthorityArn"),
                    expression("auditReportId"),
                    ceiling("auditReportId"),
                ],
                vec![
                    ("certificateAuthorityArn", true),
                    ("certificateAuthorityArn", false),
                    ("auditReportId", false),
                    ("auditReportId", true),
                ],
            ),
            (
                "one clause about a listed member: nothing to order",
                vec![floor("auditReportId"), floor("certificateAuthorityArn")],
                vec![("auditReportId", false), ("certificateAuthorityArn", false)],
            ),
        ];

        for (case, collected, expected) in rows {
            let actual = stated(&in_stated_clause_order(&collected));
            let expected: Vec<(String, bool)> = expected
                .into_iter()
                .map(|(path, pattern)| (path.to_string(), pattern))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
