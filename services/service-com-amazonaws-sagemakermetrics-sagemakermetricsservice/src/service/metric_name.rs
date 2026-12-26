// SPDX-License-Identifier: CC0-1.0

//! What a `MetricName` that STATES a value is held to — the one reading of that member's
//! modelled constraints this service takes, wherever it judges one.
//!
//! # The rule
//!
//! The member carries `@length 1..255` and `@pattern ^.+$`
//! (`smithy_query(query="shape",shape="MetricName")`), and BOTH of this service's operations
//! take it off the framework's centralized constraint walk (`skip_validation` in
//! `crate::ops::types`), because a value outside those bounds is reported INSIDE a 200 — at
//! the offending data point's own index for an ingest, and in the answer to the one query
//! that carried it for a read — rather than refusing the whole call from the boundary. A
//! member taken off that walk is judged HERE instead: a requirement the boundary declares and
//! no layer applies is a requirement the model states for nothing, so a value AWS refuses as
//! invalid input would be answered as a successful selection of nothing.
//!
//! Both handlers therefore ask this module, and the bound, the expression and the reading of
//! each are stated ONCE: a name one operation refuses and the other admits is the same value
//! answered two ways.
//!
//! An INGESTED point's name is judged here whatever text it carries: a name these constraints
//! admit — one made of blanks included, which the modelled expression finds — is the opaque
//! series key the point is stored under, and a name they do not admit is that point's own
//! validation failure. So no value of that member is answered as anything other than what
//! these constraints say about it.
//!
//! A QUERY's own name is where text that states NO VALUE is not judged against them
//! ([`super::member_text::states_no_value`]): such a query asked for no series rather than
//! breaking a bound, so it selects nothing like any other query that asks for nothing, and
//! that text never reaches a constraint.

/// `MetricName`'s modelled `@length` maximum, in CHARACTERS (a Smithy `@length` over a
/// string counts characters), as `smithy_query(query="shape",shape="MetricName")` reports
/// it.
pub(crate) const MAX_LENGTH: usize = 255;

/// The expression the model constrains the member with: `MetricName`'s `@pattern`, as
/// `smithy_query(query="shape",shape="MetricName")` reports it, copied character for
/// character so a value of that member is judged by the requirement it has to satisfy.
pub(crate) const PATTERN: &str = "^.+$";

/// WHICH of the member's modelled constraints a value breaks, for a layer that states more
/// about one than that it was broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Violation {
    /// Past [`MAX_LENGTH`] characters.
    Length,
    /// Outside [`PATTERN`].
    Pattern,
}

impl Violation {
    /// The sentence a layer that reports a MESSAGE states for this violation: the member,
    /// and the requirement its value has to satisfy, in the clause vocabulary this workspace
    /// states a modelled bound and a modelled expression in — the expression rendered by the
    /// one statement of that rendering (`service_common::validation::unanchored`), so an
    /// anchored whole-value expression is quoted here the way every other refusal of this
    /// tree quotes it.
    ///
    /// All of it is the MODEL's own text: the bound and the expression are this module's
    /// constants, so the sentence cannot drift from what was judged, and nothing of the
    /// request — no submitted value, its length, or the position it arrived at — is quoted
    /// back.
    pub(crate) fn message(self) -> String {
        match self {
            Self::Length => {
                format!("MetricName must have length less than or equal to {MAX_LENGTH}")
            }
            Self::Pattern => format!(
                "MetricName must satisfy regular expression pattern: {}",
                ::service_common::validation::unanchored(PATTERN)
            ),
        }
    }
}

/// Which modelled constraint of `MetricName` `name` breaks, or `None` for a value they both
/// admit.
///
/// Both halves are read the way the framework's own constraint walk reads them, so a value
/// this admits is one that walk would have admitted while the traits were on the member: a
/// `@length` over a string counts CHARACTERS, and a `@pattern` is a FIND over the value,
/// judged by the workspace's one statement of that question
/// (`service_common::unapplied_patterns::modelled_pattern_admits`). The length is answered
/// first, so the sentence a layer states names the bound a value past it breaks however many
/// characters it carries.
pub(crate) fn violation(name: &str) -> Option<Violation> {
    if name.chars().count() > MAX_LENGTH {
        return Some(Violation::Length);
    }
    (!::service_common::unapplied_patterns::modelled_pattern_admits(PATTERN, name))
        .then_some(Violation::Pattern)
}

/// Whether `name` is a value every modelled constraint of `MetricName` admits.
pub(crate) fn admits(name: &str) -> bool {
    violation(name).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `MetricName` is admitted exactly when it carries at most the modelled maximum
    /// of characters and the modelled expression finds it; the violation a value breaks is
    /// the one the sentence it earns names.
    ///
    /// The rows differ along what the two constraints generalise over: the number of
    /// characters (at the published maximum, one past it and far past it, in single-byte and
    /// in multi-byte characters alike, since the bound counts characters rather than bytes)
    /// and the characters themselves (the one class `^.+$` does not admit of a value that has
    /// any, a line break, at each position it can sit at).
    #[test]
    fn a_metric_name_is_admitted_by_the_characters_it_carries_and_how_many() {
        let at_max = "n".repeat(MAX_LENGTH);
        let past_max = "n".repeat(MAX_LENGTH + 1);
        let far_past_max = "n".repeat(4_097);
        // A `@length` over a string counts characters, so a multi-byte name of the same
        // character count is admitted and one character past it is not.
        let wide_at_max = "\u{640d}".repeat(MAX_LENGTH);
        let wide_past_max = "\u{640d}".repeat(MAX_LENGTH + 1);

        // (case, the name, the constraint it breaks)
        let rows: Vec<(&str, &str, Option<Violation>)> = vec![
            ("a word", "loss", None),
            ("one character", "x", None),
            ("blanks around a word", "  val-loss  ", None),
            ("one blank", " ", None),
            ("characters outside ASCII", "\u{640d}\u{5931}-loss", None),
            ("at the modelled maximum length", &at_max, None),
            ("a multi-byte name at that maximum", &wide_at_max, None),
            (
                "one character past the modelled maximum length",
                &past_max,
                Some(Violation::Length),
            ),
            (
                "a multi-byte name one character past it",
                &wide_past_max,
                Some(Violation::Length),
            ),
            (
                "far past the modelled maximum length",
                &far_past_max,
                Some(Violation::Length),
            ),
            // `^.+$` is anchored at both ends over a run of characters none of which is a
            // line break, so a name carrying one is outside it wherever it sits.
            ("a line break inside a name", "loss\nrate", Some(Violation::Pattern)),
            ("a line break at the end", "loss\n", Some(Violation::Pattern)),
            ("a line break at the start", "\nloss", Some(Violation::Pattern)),
            (
                "a carriage return and a line break",
                "loss\r\nrate",
                Some(Violation::Pattern),
            ),
            // A value with no character at all is outside the expression too; which layer
            // reads it as stating no value is the caller's reading, not this module's.
            ("nothing at all", "", Some(Violation::Pattern)),
        ];

        for (case, name, expected) in &rows {
            let actual = violation(name);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the violation {expected:?}, got {actual:?}"
            );
            assert_eq!(
                admits(name),
                expected.is_none(),
                "case {case:?}: expected admits == {}, got {}",
                expected.is_none(),
                admits(name)
            );
        }
    }

    /// RULE: the sentence a violation states names the member and the requirement the value
    /// has to satisfy, built from the model's own bound and expression — the expression
    /// without the anchors a whole-value pattern wraps it in, as every refusal of this tree
    /// quotes one.
    #[test]
    fn each_violation_states_the_requirement_the_value_has_to_satisfy() {
        assert_eq!(
            Violation::Length.message(),
            "MetricName must have length less than or equal to 255",
            "case \"length\": got {:?}",
            Violation::Length.message()
        );
        assert_eq!(
            Violation::Pattern.message(),
            "MetricName must satisfy regular expression pattern: .+",
            "case \"pattern\": got {:?}",
            Violation::Pattern.message()
        );
    }
}
