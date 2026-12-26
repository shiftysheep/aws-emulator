// SPDX-License-Identifier: CC0-1.0

//! The `fieldSelectionCriteria` a filter selects the log events it processes by, and whether
//! the service can READ one.
//!
//! Both filter writes that take the member describe it the same way
//! (`PutMetricFilter$fieldSelectionCriteria`, `PutSubscriptionFilter$fieldSelectionCriteria`):
//! "A filter expression that specifies which log events should be processed by this metric
//! filter based on system fields such as source account and source region. Uses selection
//! criteria syntax with operators like =, !=, AND, OR, IN, NOT IN. Example: `@aws.region =
//! "us-east-1"` or `@aws.account IN ["123456789012", "987654321098"]`."
//!
//! So a criteria is an EXPRESSION in that syntax: comparisons of a field against a value, or
//! against a list of values, joined by the two boolean operators. A criteria the service cannot
//! read as one selects nothing it could process a log event by, so it is refused where the
//! filter is configured ([`check_field_selection_criteria`]) rather than silently stored and
//! reported back as a selection that never selects.
//!
//! Which FIELDS a criteria may name is not judged here: the member names "system fields such as
//! source account and source region", an open class the operators are the same over, so the
//! syntax is what this reads.
//!
//! This is NOT the account-level `selectionCriteria` grammar
//! ([`super::check_selection_criteria`]): that one selects LOG GROUPS by a closed set of fields
//! with `IN`, `NOT IN` and `=` joined by `AND` alone, while this one selects LOG EVENTS by the
//! system fields of their source and adds `!=` and `OR`. The two are read apart because they
//! admit different strings; neither syntax is published as a format any crate parses, so each is
//! read where its member is documented.
//!
//! WHAT BOUNDS IT: the whole criteria is read in ONE left-to-right pass over at most
//! [`MAX_FIELD_SELECTION_CRITERIA_CHARS`] characters — the longest the member admits — with no
//! recursion and no nesting (a list holds values and never another list), so the work is linear
//! in the length the boundary validator already bounds.

/// The longest `fieldSelectionCriteria` either filter write admits. Source: the member's own
/// `@length(0..2000)` ("Maximum length: 2000 characters"), which the boundary validator refuses
/// past; stated here as well so nothing longer is ever scanned.
pub const MAX_FIELD_SELECTION_CRITERIA_CHARS: usize = 2_000;

/// How CloudWatch Logs refuses a `fieldSelectionCriteria` it cannot read.
///
/// The whole message for the error class: fixed text that carries nothing of the request — not
/// the criteria, not the member and not the filter — so every unreadable criteria is refused
/// with exactly this sentence, whichever of the two filter writes carried it.
pub const INVALID_FIELD_SELECTION_CRITERIA_MESSAGE: &str =
    "The provided field selection criteria is invalid";

/// The boolean operators a criteria joins its comparisons with, as the member documents them
/// (`AND`, `OR`), matched the way the syntax's keywords are: without regard to case.
const JOINING_OPERATORS: [&str; 2] = ["AND", "OR"];

/// The comparison operators a criteria states one of its comparisons with, as the member
/// documents them (`=`, `!=`, `IN`, `NOT IN`).
const COMPARISON_OPERATORS: [&str; 4] = ["=", "!=", "IN", "NOT IN"];

/// Whether `criteria` is written in the selection criteria syntax, answering the message to
/// refuse the filter write with.
///
/// `Ok(())` for a criteria the service reads as an expression of that syntax — and for the
/// EMPTY criteria, which selects on nothing and is the same request as one that omits the
/// member, so the filter carries none and a reader reports none.
pub fn check_field_selection_criteria(criteria: &str) -> Result<(), String> {
    if criteria.is_empty() {
        return Ok(());
    }
    if criteria.chars().count() > MAX_FIELD_SELECTION_CRITERIA_CHARS {
        return Err(INVALID_FIELD_SELECTION_CRITERIA_MESSAGE.to_string());
    }
    if reads_as_an_expression(criteria) {
        return Ok(());
    }
    Err(INVALID_FIELD_SELECTION_CRITERIA_MESSAGE.to_string())
}

/// Whether the whole criteria reads as an expression: one comparison, or several joined by the
/// boolean operators, in the order they are written — the syntax states no precedence between
/// the two joins and no brackets, so a criteria is a flat sequence of comparisons.
fn reads_as_an_expression(criteria: &str) -> bool {
    let tokens = tokens(criteria);
    if tokens.is_empty() {
        return false;
    }
    let mut remaining = tokens.as_slice();
    loop {
        let Some(after) = reads_as_a_comparison(remaining) else {
            return false;
        };
        remaining = after;
        match remaining.split_first() {
            // The expression ends where its last comparison does.
            None => return true,
            Some((joining, rest))
                if JOINING_OPERATORS
                    .iter()
                    .any(|operator| joining.eq_ignore_ascii_case(operator)) =>
            {
                remaining = rest;
            }
            // Anything else standing after a comparison joins nothing to it.
            Some(_) => return false,
        }
    }
}

/// The tokens left after reading ONE comparison — a field, an operator and the value or list of
/// values it is compared against — or `None` where the tokens do not spell one.
fn reads_as_a_comparison(tokens: &[String]) -> Option<&[String]> {
    let (field, rest) = tokens.split_first()?;
    if !is_a_field(field) {
        return None;
    }
    // `NOT IN` is the one operator written as two words, so it is read as the pair it is.
    let (operator, rest) = match rest.split_first()? {
        (first, following) if first.eq_ignore_ascii_case("NOT") => {
            let (second, after) = following.split_first()?;
            (format!("{first} {second}"), after)
        }
        (first, following) => (first.clone(), following),
    };
    if !COMPARISON_OPERATORS
        .iter()
        .any(|known| operator.eq_ignore_ascii_case(known))
    {
        return None;
    }
    let (value, rest) = rest.split_first()?;
    // A list stands where the operator takes one: `IN` and `NOT IN` compare against the values a
    // list holds, and `=` and `!=` against one value.
    let takes_a_list =
        operator.eq_ignore_ascii_case("IN") || operator.eq_ignore_ascii_case("NOT IN");
    if takes_a_list != value.starts_with('[') {
        return None;
    }
    is_a_value(value).then_some(rest)
}

/// Whether one token names a FIELD: text carrying none of the syntax's own punctuation, which is
/// how the member writes the system fields it names (`@aws.region`).
fn is_a_field(token: &str) -> bool {
    !token.is_empty()
        && !token.starts_with(['[', '"', '\''])
        && token
            .chars()
            .all(|character| !matches!(character, '=' | '!' | ',' | '[' | ']'))
}

/// Whether one token states a VALUE the comparison is made against: a quoted string, a bare word
/// carrying none of the syntax's punctuation, or a bracketed list of such values, which is what
/// the list operators compare against.
fn is_a_value(token: &str) -> bool {
    if let Some(inside) = token
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        let values: Vec<&str> = inside.split(',').map(str::trim).collect();
        return !values.is_empty()
            && values
                .iter()
                .all(|value| !value.is_empty() && is_a_scalar_value(value));
    }
    is_a_scalar_value(token)
}

/// Whether one token states a single value: a `"…"` or `'…'` string, or a bare word.
fn is_a_scalar_value(token: &str) -> bool {
    for delimiter in ['"', '\''] {
        if let Some(inside) = token.strip_prefix(delimiter) {
            return inside.ends_with(delimiter) && !inside.is_empty();
        }
    }
    is_a_field(token)
}

/// The criteria split into the tokens the syntax is written from: the fields, operators, values
/// and lists, with the blanks between them dropped.
///
/// A `"…"` or `'…'` string is ONE token however many blanks it carries, and so is a `[ … ]`
/// list, because the values inside it are the list's own. The two comparison operators written
/// as punctuation (`=`, `!=`) delimit a token wherever they stand, so a comparison written
/// without blanks around its operator reads as the same three tokens as one written with them.
fn tokens(criteria: &str) -> Vec<String> {
    let characters: Vec<char> = criteria.chars().collect();
    let mut found: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut at = 0usize;
    while let Some(character) = characters.get(at).copied() {
        match character {
            _ if character.is_whitespace() => {
                push(&mut found, &mut current);
                at += 1;
            }
            '"' | '\'' => {
                push(&mut found, &mut current);
                let (text, next) = read_until(&characters, at, character);
                found.push(text);
                at = next;
            }
            '[' => {
                push(&mut found, &mut current);
                let (text, next) = read_until(&characters, at, ']');
                found.push(text);
                at = next;
            }
            '=' => {
                push(&mut found, &mut current);
                found.push(character.to_string());
                at += 1;
            }
            '!' => {
                push(&mut found, &mut current);
                let bang = if characters.get(at + 1) == Some(&'=') {
                    at += 2;
                    "!=".to_string()
                } else {
                    at += 1;
                    "!".to_string()
                };
                found.push(bang);
            }
            _ => {
                current.push(character);
                at += 1;
            }
        }
    }
    push(&mut found, &mut current);
    found
}

/// Close off the token read so far, where there is one.
fn push(found: &mut Vec<String>, current: &mut String) {
    if !current.is_empty() {
        found.push(std::mem::take(current));
    }
}

/// The group opening at `at` — a quoted string or a bracketed list — read up to and including
/// its closing delimiter, with the offset to continue from. A group the criteria never closes
/// runs to the end of the text, which is what makes it unreadable.
fn read_until(characters: &[char], at: usize, close: char) -> (String, usize) {
    let mut text = String::new();
    if let Some(opening) = characters.get(at) {
        text.push(*opening);
    }
    let mut index = at + 1;
    while let Some(character) = characters.get(index).copied() {
        text.push(character);
        index += 1;
        if character == close {
            return (text, index);
        }
    }
    (text, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a criteria the service reads as an expression of the selection criteria syntax is
    /// accepted, and one it cannot read is refused with the class's fixed sentence.
    #[test]
    fn a_criteria_is_read_in_the_selection_criteria_syntax() {
        // (case, the criteria, whether the service reads it)
        let rows: &[(&str, &str, bool)] = &[
            // The two forms the member's own documentation writes.
            ("the documented equality", r#"@aws.region = "us-east-1""#, true),
            (
                "the documented list membership",
                r#"@aws.account IN ["123456789012", "987654321098"]"#,
                true,
            ),
            ("a negated list", r#"@aws.region NOT IN ["cn-north-1"]"#, true),
            ("an inequality", r#"@aws.account != "123456789012""#, true),
            (
                "two comparisons joined",
                r#"@aws.account = "123456789012" AND @aws.region = "us-east-1""#,
                true,
            ),
            (
                "three comparisons, both joins",
                r#"@aws.region = "us-east-1" OR @aws.region = "us-west-2" AND @source.log = "x""#,
                true,
            ),
            ("an unquoted value", "level = ERROR", true),
            ("no blanks around the operator", "level=ERROR", true),
            ("the empty criteria, which selects on nothing", "", true),
            // What the service cannot read as an expression.
            ("two words and no operator", "bogus criteria", false),
            ("one word", "criteria", false),
            ("blank space alone", "   ", false),
            ("a field and an operator with nothing to compare", "level =", false),
            ("an operator with no field", "= ERROR", false),
            ("a list where one value is compared", r#"level = ["a"]"#, false),
            ("one value where a list is compared", "level IN a", false),
            ("a list the criteria never closes", r#"level IN ["a""#, false),
            ("a string the criteria never closes", r#"level = "a"#, false),
            ("a join with nothing after it", "level = ERROR AND", false),
            ("two comparisons with no join", "level = ERROR level = WARN", false),
            ("an empty list", "level IN []", false),
            ("a list holding an empty value", r#"level IN ["a", ]"#, false),
        ];
        for (case, criteria, readable) in rows {
            let answered = check_field_selection_criteria(criteria);
            assert_eq!(
                answered.is_ok(),
                *readable,
                "case {case:?}: expected readable={readable}, got {answered:?}"
            );
            if let Err(message) = answered {
                assert_eq!(
                    message, INVALID_FIELD_SELECTION_CRITERIA_MESSAGE,
                    "case {case:?}: expected the class's fixed sentence, got {message:?}"
                );
            }
        }
    }

    /// RULE: the reading is bounded — a criteria longer than the member admits is refused rather
    /// than scanned, and text truncated anywhere inside a well-formed criteria is refused rather
    /// than read as the part that arrived.
    #[test]
    fn an_oversized_or_truncated_criteria_is_refused() {
        // One comparison repeated past the member's maximum length, and the same string cut to
        // exactly that maximum, which is still read.
        let comparison = r#"@aws.region = "us-east-1" AND "#;
        let mut oversized = comparison.repeat(MAX_FIELD_SELECTION_CRITERIA_CHARS);
        oversized.push_str(r#"@aws.region = "us-east-1""#);
        assert!(
            oversized.chars().count() > MAX_FIELD_SELECTION_CRITERIA_CHARS,
            "case \"oversized\": the case has to exceed the bound, it is {} characters",
            oversized.chars().count()
        );
        let answered = check_field_selection_criteria(&oversized);
        assert_eq!(
            answered.as_ref().err().map(String::as_str),
            Some(INVALID_FIELD_SELECTION_CRITERIA_MESSAGE),
            "case \"oversized\": expected the fixed sentence, got {answered:?}"
        );

        // Every truncation of a well-formed criteria: each prefix either reads as a criteria in
        // its own right (the first comparison alone) or is refused, and none of them panics.
        let whole = r#"@aws.account IN ["123456789012"] AND @aws.region != "us-east-1""#;
        let characters: Vec<char> = whole.chars().collect();
        for cut in 1..characters.len() {
            let truncated: String = characters.iter().take(cut).collect();
            if let Err(message) = check_field_selection_criteria(&truncated) {
                assert_eq!(
                    message, INVALID_FIELD_SELECTION_CRITERIA_MESSAGE,
                    "case truncated at {cut}: expected the fixed sentence, got {message:?}"
                );
            }
        }
        // The whole string reads.
        assert!(
            check_field_selection_criteria(whole).is_ok(),
            "case \"the whole criteria\": expected it to read, got {:?}",
            check_field_selection_criteria(whole)
        );
    }
}
