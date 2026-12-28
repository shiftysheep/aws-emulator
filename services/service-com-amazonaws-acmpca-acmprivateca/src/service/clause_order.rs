// SPDX-License-Identifier: CC0-1.0

//! The ORDER one constraint refusal states the clauses about ONE member in, which this front
//! door states the same way for every member it carries.
//!
//! One value can break two requirements of the member carrying it at once — a `@length` bound
//! and the `@pattern` beside it — and the refusal then carries a clause about each, joined in
//! one counted envelope ([`super`] owns the words, this module owns only their order). This
//! front door states the EXPRESSION the value had to match ahead of every bound on that same
//! value, whichever of the member's two bounds it broke: a CA ARN under its floor
//! (`certificateAuthorityArn`), a subject attribute's `country` past its ceiling and the audit
//! report's identifier at either edge of its `@length 36..36`
//! (`smithy_query(query="shape",shape="com.amazonaws.acmpca#AuditReportId")`) are all stated
//! expression-first. So the order is the same for every member, at any depth of any request,
//! and a member the model gains is stated like the rest without anything being added here.
//!
//! What is NOT decided here: the clauses themselves, their member paths and their
//! requirements, which stay exactly as the framework's walk collected them and [`super`]
//! restates them; the MEMBERS of one message, which stay in the order the walk found them;
//! and the order itself, which is the fleet's own
//! (`service_common::validation_message::in_pattern_first_order`), so this module is a GATE
//! on that order rather than a second copy of it.

use smithy_server_runtime::Violation;

/// `violations` in the order one refusal of this front door states them: within one member
/// the expression it had to match first and that member's bounds behind it, and each member
/// where the walk first reported it.
///
/// The order is not written here — it is the fleet's own
/// (`service_common::validation_message::in_pattern_first_order`), applied to the WHOLE
/// refusal. The walk hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
#[must_use]
pub(super) fn in_stated_clause_order(violations: &[Violation]) -> Vec<&Violation> {
    ::service_common::validation_message::in_pattern_first_order(violations)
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

    /// A violation of the value RANGE of `path`, a third constraint class, which is stated
    /// behind the expression like a bound on the value.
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

    /// RULE: every member's expression is stated ahead of every bound on the same value —
    /// either length bound and any other class — whichever order the walk collected the
    /// clauses in, and the members themselves stay where the walk reported them.
    #[test]
    fn every_members_expression_is_stated_ahead_of_its_bounds() {
        // (case, the clauses as collected, the paths and classes as stated)
        let rows: Vec<Row> = vec![
            (
                "a member past its length maximum: the expression leads",
                vec![ceiling("auditReportId"), expression("auditReportId")],
                vec![("auditReportId", true), ("auditReportId", false)],
            ),
            (
                "the same clauses collected expression-first: unchanged",
                vec![expression("auditReportId"), ceiling("auditReportId")],
                vec![("auditReportId", true), ("auditReportId", false)],
            ),
            (
                "the same member under its length minimum: the expression leads there too",
                vec![floor("auditReportId"), expression("auditReportId")],
                vec![("auditReportId", true), ("auditReportId", false)],
            ),
            (
                "a member outside another class as well: the expression leads them all",
                vec![
                    range("auditReportId"),
                    ceiling("auditReportId"),
                    expression("auditReportId"),
                ],
                vec![
                    ("auditReportId", true),
                    ("auditReportId", false),
                    ("auditReportId", false),
                ],
            ),
            (
                "a member nested in a structure: stated by the rule, not by the depth",
                vec![
                    ceiling("report.auditReportId"),
                    expression("report.auditReportId"),
                ],
                vec![
                    ("report.auditReportId", true),
                    ("report.auditReportId", false),
                ],
            ),
            (
                "a member of another shape past its maximum: the expression leads",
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
                "a member under its minimum: the expression leads there too",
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
                "two members at once: each stated the same way, where it was found",
                vec![
                    floor("certificateAuthorityArn"),
                    expression("certificateAuthorityArn"),
                    ceiling("auditReportId"),
                    expression("auditReportId"),
                ],
                vec![
                    ("certificateAuthorityArn", true),
                    ("certificateAuthorityArn", false),
                    ("auditReportId", true),
                    ("auditReportId", false),
                ],
            ),
            (
                "one clause per member: nothing to order",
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
