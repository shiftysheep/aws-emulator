// SPDX-License-Identifier: CC0-1.0

//! What a `MetricName` is held to — the one reading of that member this service takes,
//! wherever one of its values is judged.
//!
//! # The rule
//!
//! The member carries `@length 1..255` and `@pattern ^.+$`
//! (`smithy_query(query="shape",shape="MetricName")`), and both of this service's operations
//! take it off the framework's centralized constraint walk (`skip_validation` in
//! `crate::ops::types`), because neither of them refuses a call for what one item of a
//! partial-success batch carries.
//!
//! Where those bounds are judged instead is NOWHERE, and that is this service's recorded
//! wire rather than an omission: a point whose name is longer than the member's modelled
//! maximum, and one whose name carries a line break, are both INGESTED, and the series each
//! stored is then served to a query carrying that same name. So the name a data point or a
//! query states is an opaque series KEY, and the one thing a key is held to is being a key
//! at all ([`names_a_series`]): text with no character at all addresses no series, while
//! every other name — of whatever characters, however many of them, made of nothing but
//! blanks included — is the key its point is stored under and its query selects on, as sent.
//!
//! A name's SIZE is therefore bounded by what the store itself holds
//! ([`crate::state::MAX_NAME_BYTES`], which is wider than the member's modelled maximum) and
//! by nothing else, so no point this service accepted is stored where no query can address
//! it.
//!
//! The two sides read that one fact from here, so a name one of them answers for and the
//! other does not is the same value answered two ways:
//!
//! * an INGESTED point's name decides whether the point has a series to belong to at all
//!   (`crate::ops::batch_put_metrics`): a point that states none is reported at its own
//!   index and stores nothing.
//! * a QUERY's own name decides which series it selects, and selecting nothing is not a
//!   failure (`crate::ops::batch_get_metrics`): a query that states no name — text with no
//!   non-blank character among it ([`super::member_text::states_no_value`]) — asked for no
//!   series rather than breaking a bound, so it selects nothing like any other query that
//!   asks for nothing.

/// Whether `name` addresses a metric series: text carrying at least one character.
///
/// The ONE requirement a value of this member has to satisfy (see the module header): the
/// bounds the member models judge no value of it on either of this service's paths, so a
/// name past the modelled maximum, or carrying a character its modelled expression would not
/// find, addresses its series like any other name.
pub(crate) fn names_a_series(name: &str) -> bool {
    !name.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `MetricName` addresses a series exactly when it carries a character, whatever
    /// that character is and however many of them there are.
    ///
    /// The rows differ along what the modelled constraints would have generalised over — the
    /// number of characters (at the member's published maximum of 255, one past it and far
    /// past it, in single-byte and in multi-byte characters alike, since a Smithy `@length`
    /// over a string counts characters) and the characters themselves (a line break, which is
    /// the one class the member's published expression `^.+$` would not find in a value, at
    /// each position it can sit at) — because a name is held to neither of them.
    #[test]
    fn a_name_addresses_a_series_when_it_carries_a_character() {
        // The member's modelled `@length` maximum, as
        // `smithy_query(query="shape",shape="MetricName")` reports it: a name is exercised
        // at it and past it, and both address a series.
        const MODELLED_MAX_LENGTH: usize = 255;
        let at_max = "n".repeat(MODELLED_MAX_LENGTH);
        let past_max = "n".repeat(MODELLED_MAX_LENGTH + 1);
        let far_past_max = "n".repeat(4_097);
        let wide_at_max = "\u{640d}".repeat(MODELLED_MAX_LENGTH);
        let wide_past_max = "\u{640d}".repeat(MODELLED_MAX_LENGTH + 1);

        // (case, the name, whether it addresses a series)
        let rows: Vec<(&str, &str, bool)> = vec![
            ("a word", "loss", true),
            ("one character", "x", true),
            ("blanks around a word", "  val-loss  ", true),
            ("one blank", " ", true),
            ("characters outside ASCII", "\u{640d}\u{5931}-loss", true),
            ("at the modelled maximum length", &at_max, true),
            ("a multi-byte name at that maximum", &wide_at_max, true),
            ("one character past the modelled maximum length", &past_max, true),
            ("a multi-byte name one character past it", &wide_past_max, true),
            ("far past the modelled maximum length", &far_past_max, true),
            ("a line break inside a name", "loss\nrate", true),
            ("a line break at the end", "loss\n", true),
            ("a line break at the start", "\nloss", true),
            ("a carriage return and a line break", "loss\r\nrate", true),
            // Text with no character at all addresses no series; which layer reads it as
            // stating no value is the caller's reading, not this module's.
            ("nothing at all", "", false),
        ];

        for (case, name, expected) in &rows {
            let actual = names_a_series(name);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected names_a_series == {expected}, got {actual}"
            );
        }
    }
}
