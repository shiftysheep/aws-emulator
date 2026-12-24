// SPDX-License-Identifier: CC0-1.0

//! WHERE the expression this service holds a member to is NOT the one the published model
//! declares at it.
//!
//! A member's `@pattern` is normally the whole requirement: the validating boundary applies
//! the model's own expression, and a refusal quotes it ([`super::requirement`], and
//! [`super::declared_patterns`] for the expressions that boundary declares and cannot
//! compile). One member of this surface is measured against a DIFFERENT expression — the
//! general domain-name grammar ACM validates every domain name it takes against, which the
//! published model narrows at the ACME domain-name shape — so both halves of the requirement
//! follow that expression: a value is refused only where IT refuses one, and the clause
//! quotes it rather than the narrower published text.
//!
//! Keyed by the expression the MODEL declares, read off the operation's own input schema
//! ([`declared_at`]) rather than restated as text here, so the key cannot drift from what the
//! model declares — and the rule reaches every member declaring that same expression, which is
//! what makes it a statement about the SHAPE rather than about one operation.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::PatternTrait;
use smithy_server_runtime::{Violation, ViolationKind};

/// The expression ACM holds a DOMAIN NAME its ACME surface takes to: labels of lower-case
/// letters and digits that may carry interior hyphens, joined by dots.
///
/// Anchored at both ends because it describes the WHOLE value — a Smithy `@pattern` is a
/// find, and the clause rendering drops the anchors again
/// (`service_common::validation::whole_value_expression`), so the expression a refusal quotes
/// is this one without them.
const ENFORCED_DOMAIN_NAME_EXPRESSION: &str =
    r"^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)*[a-z0-9]([a-z0-9-]*[a-z0-9])?$";

/// The input schema and member the narrowed expression is declared at: the domain name a
/// domain validation of an ACME endpoint is created for.
///
/// Named as a POSITION rather than as expression text so the declared expression itself is
/// read off the model ([`declared_at`]).
fn declared_domain_name_expression() -> Option<&'static str> {
    declared_at(
        crate::ops::types::CREATE_ACME_DOMAIN_VALIDATION_INPUT_SCHEMA,
        "DomainName",
    )
}

/// The `@pattern` the model declares at one member of `input`, as the schemas codegen derives
/// from it — the one runtime source for what a member declares.
fn declared_at(input: &'static Schema, member_name: &str) -> Option<&'static str> {
    input
        .members()
        .iter()
        .find(|member| member.member_name() == Some(member_name))
        .and_then(|member| member.traits())
        .and_then(|traits| traits.get(&PatternTrait::TRAIT_ID))
        .and_then(|found| found.as_any().downcast_ref::<PatternTrait>())
        .map(|pattern| pattern.regex)
}

/// The expression this service APPLIES where the model's own `declared` text is not it.
fn enforced_instead_of(declared: &str) -> Option<&'static str> {
    (Some(declared) == declared_domain_name_expression())
        .then_some(ENFORCED_DOMAIN_NAME_EXPRESSION)
}

/// `violations` as the expressions this service APPLIES decide them: a clause about a member
/// whose declared expression is replaced ([`enforced_instead_of`]) is dropped where the
/// enforced expression ADMITS the value that arrived, and otherwise quotes that expression in
/// place of the published one. Every other violation is left exactly as the walk recorded it.
///
/// The value is the submitted text the walk stored for that position, which is the caller's
/// own bytes up to the ceiling one clause may quote
/// (`service_common::validation::MAX_RESTORED_ECHO`, 16 KiB — far above every `@length`
/// maximum this model declares on a domain name), so a value whose FORM this could not
/// decide from is one already refused for its length. A position the walk recorded no text
/// for keeps its clause, the expression being the only part of it this rule changes.
pub(super) fn as_this_service_applies_them(violations: Vec<Violation>) -> Vec<Violation> {
    violations
        .into_iter()
        .filter_map(|mut violation| {
            let ViolationKind::Pattern(declared) = &violation.kind else {
                return Some(violation);
            };
            // A member whose declared expression this service applies as published, and a
            // position the walk recorded no text for, keep their clause unchanged.
            let (Some(enforced), Some(submitted)) =
                (enforced_instead_of(declared), violation.value.as_deref())
            else {
                return Some(violation);
            };
            if ::service_common::unapplied_patterns::modelled_pattern_admits(enforced, submitted) {
                return None;
            }
            violation.kind = ViolationKind::Pattern(enforced.to_string());
            Some(violation)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of the kind the walks record for a value outside a member's expression.
    fn pattern_violation(expression: &str, submitted: &str) -> Violation {
        Violation {
            path: "domainName".to_string(),
            kind: ViolationKind::Pattern(expression.to_string()),
            value: Some(submitted.to_string()),
            sensitive: false,
        }
    }

    /// The expression a clause about the rewritten member states, for a row that is refused.
    fn enforced_clause(submitted: &str) -> Vec<Violation> {
        vec![pattern_violation(ENFORCED_DOMAIN_NAME_EXPRESSION, submitted)]
    }

    /// RULE: a domain name of this surface is decided by the expression ACM applies — the
    /// general grammar — so a name only the narrower published expression excludes is no
    /// violation at all, and a name the general grammar excludes states that grammar.
    ///
    /// The rows span what the two expressions differ on (a single label, a label past 63
    /// characters, a final label of one character) and the classes the general grammar
    /// itself excludes (an underscore, upper case, a non-ASCII character, a label opening or
    /// closing with a hyphen, a wildcard label, a trailing root label, the empty value).
    #[test]
    fn a_domain_name_is_decided_by_the_expression_this_service_applies() {
        let declared = declared_domain_name_expression()
            .expect("the model declares an expression at the ACME domain-name member");
        let long_label = format!("{}.example.com", "a".repeat(64));
        let rows: Vec<(&str, String, bool)> = vec![
            ("an apex domain", "example.com".to_string(), true),
            ("a single label", "localhost".to_string(), true),
            ("a final label of one character", "sub.c".to_string(), true),
            ("a label past 63 characters", long_label, true),
            (
                "a name carrying an underscore",
                "invalid_domain_name.example.com".to_string(),
                false,
            ),
            (
                "an upper-case name",
                "Upper.Example.COM".to_string(),
                false,
            ),
            (
                "a name carrying an emoji",
                "status-\u{2705}.example.com".to_string(),
                false,
            ),
            (
                "a label opening with a hyphen",
                "-leading.example.com".to_string(),
                false,
            ),
            (
                "a label closing with a hyphen",
                "trailing-.example.com".to_string(),
                false,
            ),
            (
                "a name closing with the root's empty label",
                "example.com.".to_string(),
                false,
            ),
            ("a wildcard label", "*.example.com".to_string(), false),
            ("the empty value", String::new(), false),
        ];

        for (what, submitted, admitted) in rows {
            let stated = as_this_service_applies_them(vec![pattern_violation(
                declared, &submitted,
            )]);
            let expected = if admitted {
                Vec::new()
            } else {
                enforced_clause(&submitted)
            };
            assert_eq!(
                stated, expected,
                "case {what:?} ({submitted:?}): expected the clauses the applied expression \
                 states, got {stated:?}"
            );
        }
    }

    /// RULE: a violation of any OTHER kind, and one about a member whose declared expression
    /// this service applies as published, is left exactly as the walk recorded it.
    #[test]
    fn every_other_violation_is_left_as_the_walk_recorded_it() {
        let untouched = vec![
            pattern_violation("^Z[A-Z0-9]+$", "zone-1"),
            Violation {
                path: "domainName".to_string(),
                kind: ViolationKind::MinLength(1),
                value: Some(String::new()),
                sensitive: false,
            },
        ];
        let stated = as_this_service_applies_them(untouched.clone());
        assert_eq!(
            stated, untouched,
            "expected every violation of another member or kind to stand, got {stated:?}"
        );
    }
}
