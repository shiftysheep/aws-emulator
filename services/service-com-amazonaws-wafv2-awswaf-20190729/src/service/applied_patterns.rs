// SPDX-License-Identifier: CC0-1.0

//! The class WAF's request validator holds a string member to where it is NARROWER than the
//! `@pattern` the model publishes for it, applied before any handler of this service runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value outside it is refused as
//! a constraint violation — this service's `ValidationException` envelope naming the member,
//! quoting the value and quoting the expression — before any state this service holds is
//! looked at.
//!
//! The framework's constraint walk applies such an expression the way Smithy specifies one, a
//! FIND: the expression must match SOMEWHERE in the value
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here). The validator in
//! front of WAF measures the OPEN expression this model gives its free-text members against
//! the WHOLE value instead, with a `.` matching no line terminator — so a value carrying one
//! is refused there and admitted here: `.*` finds its empty match in any string at all. Every
//! free-text member of this model carries that one expression, so the same value is admitted
//! wherever a request can put it.
//!
//! # Where the rule lives
//!
//! In the tree's one home for it: `::service_common::unapplied_patterns`, whose
//! [`violations_outside_the_applied_class_everywhere`] is the entry point for exactly this
//! case — a validator holding a member to a class the model does not publish, because the
//! published expression merely GENERALISES it. What is stated here is only WHICH class that
//! validator applies to WHICH declared expression ([`applied_class`]), as that seam takes it: a
//! predicate over the value, keyed by the expression the MODEL declares, so no member and no
//! operation is named here and a model refresh needs no edit. The positions of a request the
//! class reaches, the reading of the request, the bounds on it, and the violation it reports
//! (the member's DECLARED expression, beside the echo of the submitted value) are all that
//! module's.
//!
//! The walk is the one that reaches EVERY position of the built request rather than the
//! positions an input schema can name: a free-text member of this model sits inside a tree
//! whose shape and depth the request itself chooses — a header value inside an action inside
//! a rule inside a statement nested in another statement — so there is no list of member
//! paths that could name them all.
//!
//! What is this service's OWN stays where it already is: the words such a refusal is stated in
//! are `crate::state::constraint_envelope_quoting_collections`'s — the one reporter every
//! constraint refusal of this service is worded through — and the code and status are the ones
//! the framework's own boundary answers an input-constraint violation with. The refusal is
//! taken in the same place as the boundary's own ([`super::constraint_gate`]), so it precedes
//! everything a handler decides from this service's state.

use ::service_common::unapplied_patterns::{
    violations_outside_the_applied_class_everywhere, AdmittedValues,
};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};

use ::aws_smithy_runtime_api::http::Request as RtRequest;

/// The expression this model gives a member whose text is FREE — a header value WAF inserts or
/// returns, a regular expression a pattern set holds — which publishes no grammar at all
/// (`smithy_query(query="shape",shape="CustomHTTPHeaderValue,RegexPatternString")` → both
/// `@pattern(".*")`).
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar AWS
/// validates with — the line feed and carriage return, the next-line character, and the line
/// and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it is measured against the whole value: a value of
/// any length carrying no line terminator, since every character of it has to be matched by a
/// `.` and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class WAF's validator applies to a member, keyed by the expression the MODEL declares
/// for that member, and `None` for an expression it applies as published.
///
/// The ONE entry is the open expression above: every other expression this model declares
/// states a grammar of its own, which the boundary's own walk applies.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// Every value of `req` this service's validator refuses for the class it applies to the
/// member's declared expression, and which the boundary's own walk therefore never states —
/// each beside the echo a clause quoting that value states.
///
/// Empty for a request carrying no such member, which is every request whose free-text members
/// are all single-line.
pub(super) fn violations_outside_the_class_applied<Inner: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    violations_outside_the_applied_class_everywhere::<Inner>(protocol, req, applied_class)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The class the open expression states: a value carrying ANY line terminator of the
    /// grammar is outside it, whatever else it holds, and every single-line value is inside
    /// it. The rows span the terminators, their position in the value, and the single-line
    /// values a free-text member is otherwise filled with.
    #[test]
    fn the_open_expression_admits_every_single_line_value_and_no_other() {
        let rows: &[(&str, &str, bool)] = &[
            ("a single-line value", "blocked by rule", true),
            ("a value with no character at all", "", true),
            ("a tab, which is no line terminator", "one\ttwo", true),
            ("a line feed in the middle", "blocked\nby rule", false),
            ("a carriage return in the middle", "blocked\rby rule", false),
            ("a line feed at the end", "blocked by rule\n", false),
            ("a line feed at the start", "\nblocked by rule", false),
            ("a carriage return and line feed pair", "one\r\ntwo", false),
            ("the next-line character", "one\u{0085}two", false),
            ("the line separator", "one\u{2028}two", false),
            ("the paragraph separator", "one\u{2029}two", false),
        ];
        for (case, value, admitted) in rows {
            let class = applied_class(OPEN_EXPRESSION).expect("the open expression has a class");
            let answered = class(value);
            assert_eq!(
                answered, *admitted,
                "case {case:?}: expected admitted={admitted}, got {answered} for {value:?}"
            );
        }
    }

    /// Only the OPEN expression has a class of its own: every other expression this model
    /// declares states a grammar the boundary's own walk applies, and is left to it. The rows
    /// are this service's own expressions
    /// (`smithy_query(query="shape",shape="NextMarker,EntityName,CustomHTTPHeaderName,VersionKeyString")`).
    #[test]
    fn only_the_open_expression_has_an_applied_class() {
        let declared: &[&str] = &[
            r"\S",
            r"^[\w\-]+$",
            "^[a-zA-Z0-9._$-]+$",
            r"^[\w#:\.\-/]+$",
        ];
        for expression in declared {
            assert!(
                applied_class(expression).is_none(),
                "case {expression:?}: an expression stating its own grammar is applied as \
                 published, so it has no class here"
            );
        }
        assert!(
            applied_class(OPEN_EXPRESSION).is_some(),
            "the open expression states no grammar, so the validator's own class applies"
        );
    }
}
