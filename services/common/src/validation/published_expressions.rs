// SPDX-License-Identifier: CC0-1.0

//! The `@pattern` rendering that takes a service's own list of the expressions it PUBLISHES
//! exactly as the model declares them, over the drop that keeps a top-level alternation
//! GROUPED.
//!
//! One API publishes both forms — the expression INSIDE the whole-value `^`…`$` pair a model
//! writes around it for one shape, and the model's own text, anchors included, for another —
//! and which of the two a shape takes cannot be read off the text, because both are spelled
//! `^…$` in the model. So it is reference data about the SHAPE, keyed by the EXPRESSION,
//! since what is published belongs to the shape and therefore holds for every member
//! targeting it: in any operation, in whatever binding carried the value.
//!
//! [`super::unanchored_unless_published_as_declared`] is that rule over the drop
//! [`super::unanchored_keeping_inner_anchors`] makes. This module is the SAME rule over the
//! drop [`super::unanchored_grouping_alternation`] makes, for the services whose recordings
//! show a top-level alternation quoted grouped — so a service recorded stating both halves
//! (an expression it publishes as declared, and an alternation it publishes grouped without
//! its pair) has one reading of them rather than a rendering of its own, and only its own
//! rows live in its own crate.
//!
//! The DROP is the shared one, called rather than restated, so no two renderings here can
//! disagree about it, and the CHECK a request is held to is always the model's pattern as
//! written: only the quoting changes.

/// [`super::unanchored_grouping_alternation`], declining the drop for an expression the
/// service PUBLISHES exactly as the model writes it.
///
/// `published_as_declared` is the service's list of those expressions, keyed by the
/// expression itself rather than by a shape, member or operation name — what a service
/// publishes belongs to the shape, so one row reaches every member targeting it, including a
/// member inside the constraint set stated at a collection of them. An expression the list
/// does not name is quoted exactly as [`super::unanchored_grouping_alternation`] quotes it:
/// the text inside the model's whole-value pair, with a top-level alternation left grouped so
/// the quoted expression still matches what the anchored one matched.
#[must_use]
pub fn unanchored_grouping_alternation_unless_published_as_declared(
    regex: &str,
    published_as_declared: &[&str],
) -> String {
    if published_as_declared.contains(&regex) {
        return regex.to_string();
    }
    super::unanchored_grouping_alternation(regex)
}

#[cfg(test)]
mod tests {
    use super::unanchored_grouping_alternation_unless_published_as_declared as published;

    /// RULE: an expression the service's own list names is quoted as the model declares it,
    /// and every other expression is quoted as the grouping drop quotes it — so the list
    /// decides nothing but its own rows.
    ///
    /// The rows span what the rule generalises over: a listed expression and an unlisted one
    /// of the same shape, a listed expression whose drop would have been the grouped
    /// rendering, an expression that only LOOKS like a listed one (the same text without its
    /// pair), an expression no rendering may touch (anchored at one end only), and the empty
    /// list, which is every service that publishes no expression as declared.
    #[test]
    fn a_published_expression_is_quoted_as_the_model_declares_it() {
        let listed: &[&str] = &[r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$", "^a|b$"];
        // (case, the service's list, the model's pattern, what the rendering states)
        let rows: [(&str, &[&str], &str, &str); 8] = [
            (
                "an expression the list names",
                listed,
                r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
                r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
            ),
            (
                "an expression of the same shape the list does not name",
                listed,
                r"^([a-z0-9_]*)$",
                r"([a-z0-9_]*)",
            ),
            (
                "a listed expression whose drop would have grouped its alternation",
                listed,
                "^a|b$",
                "^a|b$",
            ),
            (
                "an unlisted top-level alternation, which the drop keeps grouped",
                listed,
                "^arn:aws:x|y$",
                "(arn:aws:x|y)",
            ),
            (
                "the listed expression without its pair, which is a different expression",
                listed,
                r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)",
                r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)",
            ),
            (
                "an expression anchored at one end only, which no rendering touches",
                listed,
                "^a-z",
                "^a-z",
            ),
            (
                "no expression published as declared",
                &[],
                r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
                r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)",
            ),
            (
                "no expression published as declared, over a top-level alternation",
                &[],
                "^a|b$",
                "(a|b)",
            ),
        ];

        for (case, list, pattern, stated) in rows {
            let actual = published(pattern, list);
            assert_eq!(
                actual, stated,
                "case {case:?}: expected {stated:?}, got {actual:?}"
            );
        }
    }
}
