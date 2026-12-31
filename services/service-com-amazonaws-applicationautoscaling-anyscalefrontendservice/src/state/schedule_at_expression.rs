// SPDX-License-Identifier: CC0-1.0

//! The one-shot `at(...)` form of a `Schedule`, and how a body that is not its timestamp is
//! reported.
//!
//! # The rule
//!
//! A schedule expression is refused in the words of the PARSE that stopped on it. An expression
//! that is not one of the three documented forms at all is refused with the grammar, which the
//! shared reading of a schedule expression states
//! ([`::service_common::schedule_expression::SCHEDULE_SYNTAX_DETAIL`]); an expression that IS
//! the one-shot form — "At expressions - `at(yyyy-mm-ddThh:mm:ss)`"
//! (`ScheduledAction$Schedule`) — got its form right and its TIMESTAMP wrong, so what the
//! service reports is the date-time parse: the text it could not read, and the position in that
//! text the parse stopped at.
//!
//! The reading below is the pattern itself, field by field: four numeric fields separated by the
//! literals the format declares, a `T` between the date and the time, and nothing after the
//! seconds. The parse stops at the first character that is not what the pattern declares there,
//! and that offset is what the three statements a date-time parse failure is reported with are
//! chosen between — the text alone when nothing of it could be read, the text and the point it
//! ran out at when it ends early, and the text and the remainder it stopped on when it carries
//! more than the format declares (a `Z` designator after the seconds, above all: the format
//! names no zone, since the zone an `at` expression is read in is the action's own
//! `Timezone`).
//!
//! What this module does NOT decide is whether the fields it found hold values a calendar has:
//! a body whose every field the pattern declares is present answers `None` here and is left to
//! the shared reading, so one body is never refused by two different readings of it.
//!
//! The work is linear in the LENGTH of the expression, which is a modelled member whose own
//! `@length` bound the validating walk enforces before a handler reads it.

/// The body of the one-shot form, or `None` for an expression of another form.
///
/// The keyword and its parentheses are the form; everything between them is the timestamp,
/// surrounding whitespace trimmed, which is the text a refusal quotes and the text the shared
/// reading parses.
#[must_use]
pub fn at_body(expression: &str) -> Option<&str> {
    expression
        .strip_prefix("at")
        .and_then(|rest| rest.strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
        .map(str::trim)
}

/// The detail an `at(...)` body that is not a timestamp of the documented format is refused
/// with, or `None` for a body carrying every field that format declares.
///
/// The detail opens with the reading that stopped — the one-shot form's own date-time parse —
/// and carries that parse's statement of where it stopped ([`invalid_format`]).
#[must_use]
pub fn date_time_failure(body: &str) -> Option<String> {
    let stopped = stopped_at(body)?;
    Some(format!(
        "{AT_DATE_TIME_PARSE}: {}",
        invalid_format(body, stopped)
    ))
}

/// The reading a one-shot schedule's timestamp is parsed by, as a refusal names it.
const AT_DATE_TIME_PARSE: &str = "Invalid schedule at DateTime expression";

/// How a date-time parse states the text it could not read and where it stopped.
///
/// Three statements, chosen by that offset alone: a parse that read nothing of the text states
/// the text; one that ran out of text states that it is too short; and one that stopped INSIDE
/// the text states the remainder it stopped on. A text far longer than the point it failed at is
/// quoted up to [`SAMPLED_PAST_THE_FAILURE`] characters past it, with an ellipsis, so the
/// statement is about the part of it the parse reached.
fn invalid_format(text: &str, stopped: usize) -> String {
    let sample = sampled(text, stopped);
    if stopped == 0 {
        return format!("Invalid format: \"{sample}\"");
    }
    if stopped >= text.len() {
        return format!("Invalid format: \"{sample}\" is too short");
    }
    format!(
        "Invalid format: \"{sample}\" is malformed at \"{}\"",
        sample.get(stopped..).unwrap_or_default()
    )
}

/// How much of the text past the point a parse stopped at a statement about it quotes.
const SAMPLED_PAST_THE_FAILURE: usize = 32;

/// How much of the text past [`SAMPLED_PAST_THE_FAILURE`] a statement quotes rather than
/// eliding: the ellipsis is three characters, so a text within three of the sample is quoted
/// whole rather than replaced by a longer rendering of itself.
const ELLIPSIS: &str = "...";

/// `text` as a statement about a parse that stopped at `stopped` quotes it.
fn sampled(text: &str, stopped: usize) -> String {
    let sample_len = stopped.saturating_add(SAMPLED_PAST_THE_FAILURE);
    if text.len() <= sample_len.saturating_add(ELLIPSIS.len()) {
        return text.to_string();
    }
    // A character boundary, so a multi-byte character is never cut in half.
    let mut cut = sample_len;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{ELLIPSIS}", &text[..cut])
}

/// The byte offset at which reading `body` as the format's timestamp stops, or `None` when every
/// field that format declares is there.
///
/// The format is `yyyy-MM-dd'T'HH:mm:ss`: a numeric field, then a literal, alternating, with
/// nothing after the last field. Each numeric field reads the digits that stand there, so a
/// field written with fewer digits than the pattern pads to is still read, and a field written
/// with none stops the parse where it should have begun; a literal that is not the character the
/// pattern declares stops it there too, as does text left over once the last field is read.
fn stopped_at(body: &str) -> Option<usize> {
    /// The literal between one numeric field of the format and the next, in order: the two
    /// date separators, the designator between the date and the time, and the two time
    /// separators.
    const SEPARATORS: [char; 5] = ['-', '-', 'T', ':', ':'];

    let mut at = 0usize;
    for separator in SEPARATORS {
        let Some(past) = past_the_digits(body, at) else {
            // Nothing of this field is there, so the parse stops where it should have begun.
            return Some(at);
        };
        at = past;
        match body[at..].chars().next() {
            Some(character) if character == separator => at += character.len_utf8(),
            // Another character, or no more text at all: the parse stops where the separator
            // the format declares should have stood.
            _ => return Some(at),
        }
    }
    let Some(past) = past_the_digits(body, at) else {
        return Some(at);
    };
    at = past;
    (at < body.len()).then_some(at)
}

/// The offset past the ASCII digits standing at `at`, or `None` when none stand there.
fn past_the_digits(body: &str, at: usize) -> Option<usize> {
    let digits = body[at..].chars().take_while(char::is_ascii_digit).count();
    (digits > 0).then_some(at + digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a body that is not the format's timestamp is reported by the position the date-time
    /// parse stopped at — the text alone when it read nothing, "too short" when it ran out, and
    /// the remainder it stopped on otherwise — while a body carrying every field the format
    /// declares is left to the reading that judges those fields' values.
    ///
    /// The rows differ along what the rule generalises over: where in the text the parse stops
    /// (a trailing designator, a separator of the wrong character, a missing field, an empty
    /// body), how much text is left, and a body the format admits.
    #[test]
    fn a_body_that_is_not_the_formats_timestamp_is_reported_where_the_parse_stopped() {
        /// (case, the body, the detail it is refused with)
        type Row<'a> = (&'a str, &'a str, Option<&'a str>);
        let rows: &[Row<'_>] = &[
            (
                "a timestamp the format admits",
                "2035-06-15T04:30:00",
                None,
            ),
            (
                "fields written with fewer digits than the format pads to",
                "2035-6-5T4:3:0",
                None,
            ),
            (
                "a timestamp whose fields are outside the calendar, which this does not judge",
                "2035-13-45T99:99:99",
                None,
            ),
            (
                "a Zulu designator after the seconds",
                "2035-06-15T04:30:00Z",
                Some(
                    "Invalid schedule at DateTime expression: Invalid format: \
                     \"2035-06-15T04:30:00Z\" is malformed at \"Z\"",
                ),
            ),
            (
                "an offset after the seconds",
                "2035-06-15T04:30:00+02:00",
                Some(
                    "Invalid schedule at DateTime expression: Invalid format: \
                     \"2035-06-15T04:30:00+02:00\" is malformed at \"+02:00\"",
                ),
            ),
            (
                "a space where the designator between date and time belongs",
                "2035-06-15 04:30:00",
                Some(
                    "Invalid schedule at DateTime expression: Invalid format: \
                     \"2035-06-15 04:30:00\" is malformed at \" 04:30:00\"",
                ),
            ),
            (
                "a timestamp that stops after the minutes",
                "2035-06-15T04:30",
                Some(
                    "Invalid schedule at DateTime expression: Invalid format: \
                     \"2035-06-15T04:30\" is too short",
                ),
            ),
            (
                "a body that is no timestamp at all",
                "tomorrow",
                Some(
                    "Invalid schedule at DateTime expression: Invalid format: \"tomorrow\"",
                ),
            ),
            (
                "an empty body",
                "",
                Some("Invalid schedule at DateTime expression: Invalid format: \"\""),
            ),
        ];
        for (case, body, expected) in rows {
            let actual = date_time_failure(body);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the one-shot form's body is what stands between its keyword's parentheses, and an
    /// expression of another form has none. The rows differ along the form the expression takes.
    #[test]
    fn the_body_is_what_stands_between_the_forms_parentheses() {
        /// (case, the expression, the body it carries)
        type Row<'a> = (&'a str, &'a str, Option<&'a str>);
        let rows: &[Row<'_>] = &[
            (
                "the one-shot form",
                "at(2035-06-15T04:30:00)",
                Some("2035-06-15T04:30:00"),
            ),
            ("a body padded with spaces", "at( 2035-06-15T04:30:00 )", Some("2035-06-15T04:30:00")),
            ("an empty body", "at()", Some("")),
            ("a rate expression", "rate(5 minutes)", None),
            ("a cron expression", "cron(0 10 * * ? *)", None),
            ("no expression at all", "nightly", None),
            ("the keyword without its parentheses", "at", None),
        ];
        for (case, expression, expected) in rows {
            let actual = at_body(expression);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a text far longer than the point the parse stopped at is quoted up to the sample the
    /// statement carries, with an ellipsis — so the statement is about the part of it the parse
    /// reached. The rows differ along the length of the text past that point.
    #[test]
    fn a_long_text_is_quoted_up_to_the_sample_the_statement_carries() {
        let stopped = 19usize;
        let short = format!("2035-06-15T04:30:00{}", "Z".repeat(30));
        let long = format!("2035-06-15T04:30:00{}", "Z".repeat(100));
        let quoted_whole = invalid_format(&short, stopped);
        assert!(
            quoted_whole.contains(&short),
            "case \"a text within the sample\": expected it quoted whole, got {quoted_whole:?}"
        );
        let elided = invalid_format(&long, stopped);
        assert!(
            elided.contains(&format!("{}...", &long[..stopped + SAMPLED_PAST_THE_FAILURE])),
            "case \"a text past the sample\": expected the sample and an ellipsis, got {elided:?}"
        );
        assert!(
            !elided.contains(&long),
            "case \"a text past the sample\": expected it not quoted whole, got {elided:?}"
        );
    }
}
