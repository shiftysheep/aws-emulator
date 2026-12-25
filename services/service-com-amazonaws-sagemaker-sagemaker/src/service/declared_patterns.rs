// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s this service's request validator applies that the framework's
//! constraint walk does NOT, applied before any handler of this service runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value the expression does not
//! admit is refused as a constraint violation — this service's `ValidationException` envelope
//! naming the member and quoting the expression ([`super::validation`]) — before any state this
//! service holds is looked at. That holds for EVERY expression the model declares, including
//! one the framework's own engine cannot evaluate.
//!
//! Two classes of expression reach no request through that walk, and both are stated here:
//!
//! * one the walk cannot COMPILE. It compiles a `@pattern` with the `regex` crate and treats
//!   one it cannot compile as satisfied (`vendor/smithy-schema-server/src/constraints.rs`,
//!   read-only from here); that crate has no look-around, so every member of this model
//!   targeting `ArnOrName` or `VersionedArnOrName` — whose expression closes with the negative
//!   look-behind `(?<!-)` that keeps a trailing hyphen out of a resource name
//!   (`smithy_query(query="shape",shape="ArnOrName")`) — was admitted whatever it held, and a
//!   name AWS refuses as malformed input travelled into a handler to be answered from a store
//!   lookup instead;
//! * one the walk SEARCHES where this service's validator measures the WHOLE value against a
//!   narrower class. The open expression this model gives a member it publishes no grammar for
//!   (`.*`) finds its match in any value at all, while a `.` matches no LINE TERMINATOR, so a
//!   value carrying one is outside the expression as a whole and AWS refuses it: the recorded
//!   `CreateHub` refusal of a `HubDescription` carrying a line break is that clause, quoting
//!   that expression, where this emulator answered from the hub store instead — a different
//!   error class for a request whose input was never well formed.
//!
//! # Where the rule lives
//!
//! In the tree's one home for it: `::service_common::unapplied_patterns`, whose
//! [`unapplied_violations`] answers the first class and
//! [`violations_outside_the_applied_class`] the second. What is stated here is only WHICH class
//! this service's validator applies to WHICH declared expression ([`applied_class`]), as that
//! seam takes it — a predicate over the value, keyed by the expression the MODEL declares, so no
//! member and no operation is named and a model refresh needs no edit here. The positions of an
//! operation's input each class reaches, the reading of the request, the bounds on it and the
//! violation reported (the member's DECLARED expression) are all that module's.
//!
//! What is this service's OWN stays where it already is: the words such a refusal is stated in
//! are [`super::validation`]'s — the clause, the envelope and the rendering of the expression
//! every constraint refusal of this service carries — and the code and status are the ones the
//! framework's own boundary answers an input-constraint violation with.
//!
//! # Why it sits in the pre-handling seam
//!
//! [`::smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so neither class can be applied there: both have to be applied to
//! the REQUEST, against the input schema of the operation the request named.
//! [`super::refusals_stated_from_request`] has both, which is why this is read from there, over
//! that layer's whole-surface table; a request is read a second time there already, and an
//! operation whose input declares no such expression is decided off the SCHEMA before its
//! request is read at all.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::unapplied_patterns::{
    unapplied_violations, violations_outside_the_applied_class, AdmittedValues,
};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};

/// The expression this model gives a member whose value it publishes NO grammar for — a
/// description, a display name, a pagination token, a policy document
/// (`smithy_query(query="shape",shape="HubDescription")`, and every other shape declaring the
/// same text).
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar a
/// Smithy `@pattern` is written in — the line feed and carriage return, the next-line
/// character, and the line and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it is measured against the WHOLE value: a value of
/// any length carrying no line terminator, since every character of it has to be matched by a
/// `.` and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class this service's validator applies to a member, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
///
/// The ONE entry is the open expression above: every other expression this model declares
/// states a grammar of its own, which the boundary's own walk applies — where it can compile it,
/// which is the other half of this module.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// Every `@pattern` violation of `req` under the operation `O` that the framework's own
/// constraint walk leaves unstated — the expressions it cannot compile, and the values outside
/// the class this service's validator measures an open expression by.
///
/// Empty for a request that breaks none, and for an operation whose input declares no such
/// expression at all: the shared walk decides that off the SCHEMA before it reads the request,
/// so an operation these classes cannot arise in pays for no reading of its own.
pub(super) fn unstated_at_the_boundary<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    let mut violations = unapplied_violations::<O>(protocol, req);
    violations.extend(
        // `&[]`: every member either class reaches is a member of an operation's own input
        // shape, so no nested body shape has to be named for the walk to reach it.
        violations_outside_the_applied_class::<O>(protocol, req, applied_class, &[])
            .into_iter()
            // The violation already carries the value as the caller submitted it, quoted
            // under the shared per-clause ceiling, so the echo beside it says nothing more.
            .map(|(violation, _echo)| violation),
    );
    violations
}

#[cfg(test)]
mod tests {
    use super::{applied_class, OPEN_EXPRESSION};

    /// RULE: the class the open expression is measured by admits a value of any length that
    /// carries no line terminator, and nothing else; an expression stating a grammar of its own
    /// has no class of this layer at all.
    ///
    /// The rows span what the rule generalises over: each line terminator the expression
    /// grammar names, where in the value one sits (alone, leading, inside, trailing), and
    /// characters a reader would call whitespace that are NOT line terminators.
    #[test]
    fn the_open_expression_admits_no_line_terminator() {
        let class = applied_class(OPEN_EXPRESSION).expect("the open expression has a class");
        // (case, the value, whether the class admits it)
        let rows: [(&str, String, bool); 12] = [
            ("ordinary text", "a hub for scorers".to_string(), true),
            ("nothing at all", String::new(), true),
            ("a tab, which is no line terminator", "a\tb".to_string(), true),
            (
                "a form feed, which is no line terminator",
                "a\u{000C}b".to_string(),
                true,
            ),
            (
                "a non-breaking space, which is no line terminator",
                "a\u{00A0}b".to_string(),
                true,
            ),
            ("a line feed inside", "first line\nsecond".to_string(), false),
            ("a line feed as the whole value", "\n".to_string(), false),
            ("a leading carriage return", "\rfirst".to_string(), false),
            ("a trailing line feed", "first\n".to_string(), false),
            ("a next-line character", "a\u{0085}b".to_string(), false),
            ("a line separator", "a\u{2028}b".to_string(), false),
            ("a paragraph separator", "a\u{2029}b".to_string(), false),
        ];
        for (case, value, admitted) in rows {
            assert_eq!(
                class(&value),
                admitted,
                "case {case:?}: expected admitted={admitted} for {value:?}"
            );
        }
        for declared in [
            r"^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$",
            r"^(Scheduled|Active|Expired)$",
            "",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "case {declared:?}: an expression stating its own grammar has no applied class"
            );
        }
    }
}
