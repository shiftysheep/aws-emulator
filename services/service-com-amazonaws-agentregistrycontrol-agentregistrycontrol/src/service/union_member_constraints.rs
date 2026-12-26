// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints this model declares at the members of a UNION, applied.
//!
//! # The rule
//!
//! A member's `@length` and `@pattern` are rules about the REQUEST: a value outside one is
//! refused with the modelled `ValidationException` (HTTP 400) in the one constraint envelope
//! this service states every such refusal in ([`crate::service::stated_refusal`]), before any
//! state this service holds is read or written. That holds for every member a model declares
//! one at, wherever in the request that member sits.
//!
//! # The gap this closes
//!
//! The framework's validating walk reads a member's constraints off that member's own SCHEMA,
//! and the schema generated for a UNION's member carries none: a union member is emitted as a
//! bare member schema with no trait map at all, where a structure member's schema carries the
//! constraint traits captured for it. So every requirement the model states at a union member
//! reaches no request: a value the real service refuses as invalid input instead travels into
//! a handler, which can only answer it from a state lookup — a different error class, a
//! different status, and a diagnostic about the state rather than about the request. (The
//! expression at this model's identifier member would go unapplied even if the schema carried
//! it: the engine the boundary compiles a `@pattern` with has no look-around, and an
//! expression it cannot compile is treated there as satisfied.)
//!
//! # What is this module's, and what is not
//!
//! Only the TABLE of what the model declares at each union member is written here, each entry
//! citing the model query it was read from. Everything else is shared:
//!
//! * whether a value satisfies an expression is asked of the workspace's one home for an
//!   expression the boundary does not apply
//!   (`service_common::unapplied_patterns::modelled_pattern_admits`), so a value is admitted
//!   here exactly where it is admitted for every other service of this tree;
//! * the clause each violation states is the framework's own, and the envelope around it and
//!   the value half it withholds are [`crate::service::stated_refusal`]'s — the same wording a
//!   refusal the boundary DID find is stated in; and
//! * the order two clauses about one member are stated in is the shared merge's
//!   (`service_common::unapplied_patterns::stated_together`).

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use ::smithy_server_runtime::Refusal;

use crate::ops::types::Identifier;

/// What the model declares the value of one union member has to satisfy: the `@length` bounds
/// it carries and the `@pattern` expression it has to match, as the model writes it.
#[derive(Debug, Clone, Copy)]
struct Declared {
    /// `@length`'s inclusive minimum, in characters, where the member declares one.
    min_length: Option<i64>,
    /// `@length`'s inclusive maximum, in characters, where the member declares one.
    max_length: Option<i64>,
    /// The `@pattern` expression, as the model writes it, where the member declares one.
    pattern: Option<&'static str>,
}

/// The expression `DomainName` declares, exactly as the model writes it
/// (`smithy_query(query="shape", shape="DomainName")`). Its leading look-around states the
/// value's whole size and the rest states the labels: "the name must have at least two
/// labels", the last of which is a top-level label of 2 to 63 letters.
const DOMAIN_NAME_PATTERN: &str =
    r"^(?=.{1,253}$)([a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}$";

/// What `Identifier$domain` declares — the one member the publisher identifier union carries,
/// and the one value GA names a publisher by: `DomainName`'s `@length(1, 253)` and its
/// expression (`smithy_query(query="shape", shape="Identifier")`).
const DOMAIN_NAME: Declared = Declared {
    min_length: Some(1),
    max_length: Some(253),
    pattern: Some(DOMAIN_NAME_PATTERN),
};

/// The Smithy member name the publisher identifier union carries its domain at.
const DOMAIN_MEMBER: &str = "domain";

/// The whole message refusing the `Identifier` an operation's input carries at the member
/// `member`, or `None` where every constraint the model declares for the member that
/// identifier sets holds.
///
/// `input_schema` is that operation's own input schema, which the shared merge places the
/// clauses of one request by: a clause is stated where its member is declared, so a refusal
/// reads the same whichever walk found it.
pub fn identifier_refusal(
    input_schema: &'static Schema,
    member: &str,
    identifier: &Identifier,
) -> Option<String> {
    // The union's members, each with what the model declares at it. `domain` is the only one
    // GA supports; another identifier type arrives as another member with its own entry.
    let (at, declared, value) = match identifier {
        Identifier::Domain(domain) => (
            path::join(&[path::member(member), path::member(DOMAIN_MEMBER)]),
            DOMAIN_NAME,
            domain,
        ),
    };
    stated(input_schema, violations_at(&at, &declared, value))
}

/// Every constraint of `declared` the value `value` at the member path `at` breaks, as the
/// violations a refusal is stated over.
///
/// A `@length` counts a string's CHARACTERS, which is what the framework's own check counts;
/// the expression is a model constant and is evaluated by the shared home for one the boundary
/// does not apply, which leaves a value admitted where no engine it reaches can decide the
/// expression at all — the framework's own treatment.
fn violations_at(at: &str, declared: &Declared, value: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let length = value.chars().count() as i64;
    if let Some(min) = declared.min_length.filter(|min| length < *min) {
        violations.push(violation(at, ViolationKind::MinLength(min), value));
    }
    if let Some(max) = declared.max_length.filter(|max| length > *max) {
        violations.push(violation(at, ViolationKind::MaxLength(max), value));
    }
    if let Some(pattern) = declared.pattern.filter(|pattern| {
        !::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
    }) {
        violations.push(violation(
            at,
            ViolationKind::Pattern(pattern.to_string()),
            value,
        ));
    }
    violations
}

/// One violation of `kind` at the member path `at`, for the value the request submitted.
///
/// The value travels on the violation as the framework's own walk records it, elided to the
/// framework's echo bound; whether a clause STATES it is
/// [`crate::service::stated_refusal`]'s choice, which is how a clause stated here and a clause
/// stated at the boundary say the same thing.
fn violation(at: &str, kind: ViolationKind, value: &str) -> Violation {
    Violation {
        path: at.to_string(),
        kind,
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    }
}

/// The whole message a refusal over `violations` states, and `None` for a request that breaks
/// nothing.
///
/// The clauses are placed by the shared merge — each where its member is declared in
/// `input_schema`, and a member's `@pattern` requirement before its bounds, which is the order
/// a request breaking both is reported in — and worded by this service's one constraint
/// envelope.
fn stated(input_schema: &'static Schema, violations: Vec<Violation>) -> Option<String> {
    if violations.is_empty() {
        return None;
    }
    let stated =
        ::service_common::unapplied_patterns::stated_together(input_schema, Vec::new(), violations);
    crate::service::stated_refusal(&Refusal::Invalid(stated)).map(|refused| refused.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value outside what the model declares at a union member is refused, and the
    /// clause names the member path and the requirement and states no value.
    ///
    /// The rows differ along what the expression generalises over — how many labels the domain
    /// has, the characters each label holds, where a hyphen sits, and the length of the
    /// top-level label — and along the bound: the empty value, and a value one character past
    /// the member's declared ceiling.
    #[test]
    fn a_domain_outside_the_declared_class_is_the_clause_stated() {
        let longest_label = "a".repeat(63);
        // (case, the domain, the requirements stated for it)
        let rows: Vec<(&str, String, Vec<&str>)> = vec![
            ("an apex domain", "acme.example".to_string(), vec![]),
            ("a subdomain", "tools.acme.example".to_string(), vec![]),
            (
                "digits and hyphens inside a label",
                "probe-7-agents2.example.com".to_string(),
                vec![],
            ),
            (
                "the longest top-level label the expression admits",
                format!("acme.{longest_label}"),
                vec![],
            ),
            (
                "a single label, which has no top-level label",
                "localhost".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a trailing dot, which leaves no top-level label",
                "acme.example.".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a one-character top-level label, shorter than the expression admits",
                "acme.e".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a digit-only top-level label, which is no top-level label",
                "acme.123".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a label opening with a hyphen",
                "-acme.example".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "an underscore, outside every label's class",
                "acme_tools.example".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "the empty value, which is under the declared minimum",
                String::new(),
                vec![
                    "Member must satisfy regular expression pattern",
                    "Member must have length greater than or equal to 1",
                ],
            ),
            (
                "a value one character past the declared ceiling",
                format!("{}.example", "a".repeat(247)),
                vec![
                    "Member must satisfy regular expression pattern",
                    "Member must have length less than or equal to 253",
                ],
            ),
        ];

        for (case, domain, requirements) in rows {
            let stated = identifier_refusal(
                crate::ops::types::CREATE_PUBLISHER_INPUT_SCHEMA,
                "value",
                &Identifier::Domain(domain.clone()),
            );
            if requirements.is_empty() {
                assert_eq!(
                    stated, None,
                    "case {case:?}: a domain the model admits is not refused, got {stated:?}"
                );
                continue;
            }
            let message =
                stated.unwrap_or_else(|| panic!("case {case:?}: expected a refusal for {domain:?}"));
            let expected_count = requirements.len();
            assert!(
                message.starts_with(&format!(
                    "{expected_count} validation error{} detected: ",
                    if expected_count == 1 { "" } else { "s" }
                )),
                "case {case:?}: expected {expected_count} clause(s) counted in the envelope, got \
                 {message:?}"
            );
            // Each requirement is stated at the member the value sat at, in the order the
            // clauses are placed: a member's expression requirement before its bound.
            let mut stated_at = 0usize;
            for requirement in &requirements {
                let clause =
                    format!("Value at 'value.domain' failed to satisfy constraint: {requirement}");
                let at = message.find(&clause).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a clause naming 'value.domain' and \
                         {requirement:?}, got {message:?}"
                    )
                });
                assert!(
                    at >= stated_at,
                    "case {case:?}: expected {requirement:?} stated after the clause before it, \
                     got {message:?}"
                );
                stated_at = at;
            }
            // The expression is quoted as this service advertises it: without the pair of
            // whole-value anchors the model wraps it in, the rendering the shared envelope
            // applies to every clause of this service.
            assert!(
                message.contains(&::service_common::validation::unanchored(
                    DOMAIN_NAME_PATTERN
                )),
                "case {case:?}: expected the expression quoted without its outer anchors, got \
                 {message:?}"
            );
            assert!(
                !message.contains(&format!("Value '{domain}'")),
                "case {case:?}: a clause of this service states no value, got {message:?}"
            );
        }
    }
}
