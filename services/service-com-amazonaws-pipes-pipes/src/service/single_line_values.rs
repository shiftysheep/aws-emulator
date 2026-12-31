// SPDX-License-Identifier: CC0-1.0

//! Which values a repetition of `.` accounts for, and which characters that atom does not
//! match.
//!
//! Reference data about the expression grammar AWS validates this service's input with, kept
//! apart from the layer that applies it ([`super::FrontDoor`]) so the two cannot drift: the
//! characters a `.` matches are a property of that GRAMMAR, and which requests the class is
//! asked of is a property of the model's own input schemas.
//!
//! A `.` of that grammar matches every character EXCEPT a line terminator, so an expression
//! built out of that atom alone accounts for a whole value only while the value stays on ONE
//! line. The class is keyed by the expression's own TEXT rather than by a member, because what
//! it admits belongs to the expression: every member declaring it is held to the same class, in
//! any operation and at any depth.

use ::service_common::unapplied_patterns::AdmittedValues;

/// The expression this model writes for a value it otherwise constrains by length alone: a
/// repetition of the atom that stands for one character, with both ends of the value pinned.
///
/// Declared by `PipeDescription`
/// (`smithy_query(query="shape",shape="PipeDescription")` reports `^.*$`) — the shape of the
/// `Description` both writes of a pipe carry — and by the state reason a read reports, which no
/// request carries. A member whose shape declares NO expression (an `InputTemplate`, a tag's
/// value) is not held to it, which is what keys the class to the expression rather than to the
/// member name: a template is free to span lines because its shape asks nothing of its
/// characters.
const DOT_REPETITION: &str = "^.*$";

/// Whether `character` is a line TERMINATOR — one of the four that grammar names: a line feed,
/// a carriage return, a line separator and a paragraph separator.
fn is_a_line_terminator(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The values a repetition of `.` accounts for END TO END: those that stay on one line.
///
/// A linear read of the value rather than a match, which is what a class is: every character of
/// the value has to be one the atom matches, and the atom matches every character but a
/// terminator.
fn stays_on_one_line(value: &str) -> bool {
    !value.chars().any(is_a_line_terminator)
}

/// Which values this service's front door admits for the expression `pattern`, or `None` for an
/// expression it applies exactly as the model publishes it — which is every other expression of
/// this model, each of which names character classes of its own rather than the atom that
/// stands for any character.
pub(super) fn admitted_values(pattern: &str) -> Option<AdmittedValues> {
    (pattern == DOT_REPETITION).then_some(stays_on_one_line as AdmittedValues)
}

#[cfg(test)]
mod tests {
    //! Which values the class admits, over a SET of them rather than one. The rule is driven
    //! through real requests in `tests/all/pipe_description.rs`.

    use super::*;

    /// RULE: a value is admitted exactly while it stays on one line — the rows span each
    /// terminator the grammar names and each place one can sit in a value, beside the
    /// whitespace that is NOT a terminator.
    #[test]
    fn a_dot_repetition_admits_exactly_the_values_that_stay_on_one_line() {
        let class = admitted_values(DOT_REPETITION)
            .expect("the expression this model writes for a description has a class");
        // (case, the value, whether the class admits it)
        let rows: [(&str, &str, bool); 13] = [
            ("the empty value", "", true),
            ("one line", "orders feed", true),
            ("a tab, which is no line terminator", "first\tsecond", true),
            (
                "a form feed, which is no line terminator either",
                "first\u{000C}second",
                true,
            ),
            (
                "a next-line character, which that grammar does not name",
                "first\u{0085}second",
                true,
            ),
            ("a line feed inside the value", "first line\nsecond line", false),
            ("a line feed at the end of the value", "ends here\n", false),
            ("a line feed at the start of the value", "\nstarts here", false),
            ("a line feed as the whole value", "\n", false),
            ("a carriage return inside the value", "first\rsecond", false),
            (
                "a carriage return and a line feed together",
                "first\r\nsecond",
                false,
            ),
            ("a line separator", "first\u{2028}second", false),
            ("a paragraph separator", "first\u{2029}second", false),
        ];
        for (case, value, expected) in rows {
            let admitted = class(value);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected the class to admit {value:?} = {expected}, got \
                 {admitted}"
            );
        }
    }

    /// RULE: the class is keyed by the EXPRESSION, so an expression that names character
    /// classes of its own is applied as the model publishes it and no class is stated for it.
    #[test]
    fn an_expression_naming_its_own_character_classes_has_no_class_here() {
        // The expressions are the model's own
        // (`smithy_query(query="shape",shape="PipeName,KmsKeyIdentifier,JsonPath")`).
        let rows: [(&str, &str); 4] = [
            ("a pipe name", r"^[\.\-_A-Za-z0-9]+$"),
            ("a key identifier", r"^[a-zA-Z0-9_\-/:]*$"),
            ("a JSON path", r"^\$(\.[\w/_-]+(\[(\d+|\*)\])*)*$"),
            // The atom repeated without the anchors is another expression: this model
            // declares it nowhere, and the class states nothing about it.
            ("the unanchored repetition", ".*"),
        ];
        for (case, pattern) in rows {
            assert!(
                admitted_values(pattern).is_none(),
                "case {case:?}: expected no class of its own for {pattern:?}"
            );
        }
    }
}
