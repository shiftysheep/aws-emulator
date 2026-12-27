// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT an OPEN `@pattern` of this model states, where the engines that compile one
//! read its text more widely than the validator in front of this service does.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit is
//! refused in the input-validation plane — the constraint envelope naming the member and
//! quoting the expression — before anything the request names is resolved and before any
//! handler is asked. A Smithy `@pattern` is an ECMA-262 regular expression, and there a `.`
//! matches every character EXCEPT a line terminator, so a value carrying one cannot be matched
//! by a `.` of such an expression however many characters it has. The members this model gives
//! the OPEN expression this module states that class for ([`OPEN_EXPRESSION`]) are therefore
//! members of a SINGLE LINE: a header name, an HTTP method and an origin — the values a function
//! URL's cross-origin settings hold, each one an HTTP field value.
//!
//! # Why a class and not the expression's text
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and SEARCHES
//! it, where an open expression matches anywhere, and the look-around-capable engine behind
//! `service_common::unapplied_patterns` compiles every expression with the flag that makes a
//! `.` match a line terminator too (deliberately, so a member AWS accepts a pretty-printed
//! document at is not refused for its newlines). Either way a value carrying a line terminator
//! satisfies an expression whose `.` had to account for it, travels past the boundary and is
//! STORED — a function URL whose CORS answer then carries a header value with a line break in
//! it, which AWS refuses at configure time.
//!
//! So the requirement those expressions state is applied as the class it is — a pass over the
//! value (`service_common::unapplied_patterns::AdmittedValues`) — through the shared entry point
//! for a requirement a validator applies and a published expression leaves unenforced
//! (`service_common::unapplied_patterns::violations_outside_the_applied_class`). Nothing about
//! the refusal is this module's: the clause quotes the member's DECLARED expression, and the
//! envelope, the error code, the status and the clause order stay the framework's and
//! [`super::stated_violations`]'s.
//!
//! # Which expressions are here
//!
//! The UNANCHORED open expression this model writes, and only that one: the shapes of a
//! function URL's CORS settings declare `.*` (`smithy_query(query="shape",
//! shape="Header,Origin,Method")` — `Header`, `Origin` and `Method` all declare it), and those
//! members are header names, HTTP methods and origins, each a single HTTP field value by
//! construction.
//!
//! The ANCHORED spelling (`^.*$`) is deliberately NOT here, for two reasons. The engine the
//! request boundary itself compiles a `@pattern` with already refuses the commonest such value
//! for that spelling — its `.` excludes the line FEED and its anchors are the whole value's — so
//! the walk states a clause of its own there. And the members declaring it include a layer's
//! `LicenseInfo`, which `PublishLayerVersion` documents as carrying "the layer's software
//! license [and] the full text of the license": a class this service STATED for that spelling
//! would extend the requirement past what the boundary enforces, over a member whose value may
//! well have lines, on no evidence. Every other expression this model declares states a grammar
//! of its own, which the boundary's own walk applies as written (and the two whose look-around
//! or whole-value alternation that walk cannot apply are recovered by the whole-value reading
//! beside this one, `service_common::unapplied_patterns`).

use ::service_common::unapplied_patterns::AdmittedValues;

/// The UNANCHORED open expression of this model, as the CORS shapes write it: an expression
/// whose only atom is a `.`.
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar a
/// `@pattern` is written in — the line feed and the carriage return, the next-line character,
/// and the line and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What an open expression ADMITS where it has to account for the whole value: a value of any
/// length carrying no line terminator, since every character of it has to be matched by a `.`
/// and a `.` matches none of these.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class this service's validator applies to a member, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
///
/// Keyed by the expression's own text, so no member and no operation is named here: every
/// member of this model that declares [`OPEN_EXPRESSION`] is held to the class, and a model
/// refresh that moves one needs no edit.
pub(crate) fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the class an open expression states admits a value of any length and any content
    /// EXCEPT one carrying a line terminator, and every other expression this model declares is
    /// applied as published.
    ///
    /// The rows span what the rule generalises over: each line terminator of the grammar, each
    /// place in the value one can sit, and the values the class admits (empty, long,
    /// multi-byte, the blanks that are no line terminators).
    #[test]
    fn an_open_expression_admits_a_single_line_value_alone() {
        let admits = applied_class(OPEN_EXPRESSION)
            .expect("the open expression this model writes states a class");
        // (case, the value, whether the class admits it)
        let rows: &[(&str, String, bool)] = &[
            ("an empty value", String::new(), true),
            ("an ordinary header name", "x-trace-id".to_string(), true),
            ("a value at the header maximum", "h".repeat(1024), true),
            ("a value of multi-byte characters", "x-tökén".to_string(), true),
            ("a value carrying a tab", "first\tsecond".to_string(), true),
            ("a value carrying a space", "first second".to_string(), true),
            (
                "a value carrying a form feed, which is no line terminator",
                "first\u{000C}second".to_string(),
                true,
            ),
            ("a line feed inside the value", "x-line\nbreak".to_string(), false),
            ("a line feed ending the value", "PUT\n".to_string(), false),
            ("a line feed opening the value", "\nPUT".to_string(), false),
            ("a carriage return inside the value", "PU\rT".to_string(), false),
            (
                "a carriage return and line feed inside the value",
                "https://a.example\r\nhttps://b.example".to_string(),
                false,
            ),
            ("the next-line character", "a\u{0085}b".to_string(), false),
            ("a line separator", "a\u{2028}b".to_string(), false),
            ("a paragraph separator", "a\u{2029}b".to_string(), false),
            ("a value that is nothing but a line feed", "\n".to_string(), false),
        ];
        for (case, value, admitted) in rows {
            let judged = admits(value);
            assert_eq!(
                judged, *admitted,
                "case {case:?}: expected the class to admit it = {admitted}, got {judged}"
            );
        }
    }

    /// RULE: an expression that states a grammar of its own is applied as published, so the
    /// class says nothing about it — and neither is the ANCHORED open spelling stated, which the
    /// request boundary's own walk already holds a value to (see the module header).
    ///
    /// The rows are expressions this model declares elsewhere, read from
    /// `smithy_query(query="shape", shape="LicenseInfo,S3Bucket,AdditionalVersion,TagKey")`.
    #[test]
    fn an_expression_with_a_grammar_of_its_own_states_no_class() {
        for declared in [
            "^.*$",
            r"^[0-9A-Za-z\.\-_]*(?<!\.)$",
            r"^[0-9]+$",
            r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
            r"^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "case {declared:?}: this expression states no class of this service's own"
            );
        }
    }
}
