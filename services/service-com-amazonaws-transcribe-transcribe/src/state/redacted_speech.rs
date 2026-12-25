// SPDX-License-Identifier: CC0-1.0

//! What a job that asked for CONTENT REDACTION serves: the same transcript with the
//! personally identifiable information in it taken out.
//!
//! THE RULE: `ContentRedaction` "makes it possible to redact specified personally
//! identifiable information (PII) in your transcript", `RedactionType` names "the category
//! of information you want to redact; `PII` ... is the only valid value",
//! `PiiEntityTypes` names "which types of personally identifiable information (PII) you
//! want to redact in your transcript. You can include as many types as you'd like, or you
//! can select `ALL`. If you do not include `PiiEntityTypes` in your request, all PII is
//! redacted" (`smithy_query(query="shape", shape="ContentRedaction")`). So a redacted
//! transcript is the transcript with each redacted entity replaced by [`REDACTED_CONTENT`]
//! (recorded behaviour: the document's schema is not modelled), and the unredacted one is
//! the transcript as it was written.
//!
//! WHAT IS RECOGNISED AS PII: what a written token of the transcript EVIDENCES on its own
//! ([`entity_type_of`]) — a telephone or account number dictated as its digits, a social
//! security number, a payment card number, an e-mail address. A type whose entity only the
//! sense of a sentence could place (a person's name, a postal address) is not recognised,
//! so a word of one reaches the redacted transcript rather than being guessed at: nothing
//! here understands a sentence, and redacting a word because it might be a name would take
//! that.

use super::*;

/// What a redacted entity is replaced by in the redacted transcript.
pub const REDACTED_CONTENT: &str = "[PII]";

/// `PiiEntityType` values this module recognises, from the model's enum
/// (`smithy_query(query="shape", shape="PiiEntityType")`).
const PII_ENTITY_TYPE_ALL: &str = "ALL";
/// See [`PII_ENTITY_TYPE_ALL`].
const PII_ENTITY_TYPE_PHONE: &str = "PHONE";
/// See [`PII_ENTITY_TYPE_ALL`].
const PII_ENTITY_TYPE_SSN: &str = "SSN";
/// See [`PII_ENTITY_TYPE_ALL`].
const PII_ENTITY_TYPE_EMAIL: &str = "EMAIL";
/// See [`PII_ENTITY_TYPE_ALL`].
const PII_ENTITY_TYPE_CREDIT_DEBIT_NUMBER: &str = "CREDIT_DEBIT_NUMBER";

/// How many digits a number dictated as a telephone or account number runs to, at the
/// shortest and the longest: a local number without its area code at one end, an
/// international number with its country code at the other (the E.164 numbering plan's own
/// ceiling of fifteen digits, taken here up to where the longer PAYMENT CARD reading
/// begins, so one run of digits is read as one kind of entity).
const PHONE_DIGITS: ::std::ops::RangeInclusive<usize> = 7..=12;
/// How many digits a social security number has.
const SSN_DIGITS: usize = 9;
/// How many digits a payment card number runs to, at the shortest and the longest (the
/// ISO/IEC 7812 primary account number).
const CREDIT_DEBIT_DIGITS: ::std::ops::RangeInclusive<usize> = 13..=19;

/// The `PiiEntityType` a written token evidences on its own, or `None` for a token that
/// evidences none.
///
/// A number reaches the transcript written as the digits it was dictated as
/// ([`super::written_speech`]), so how many digits a token holds is what it evidences: a
/// payment card number and a social security number each have their own length, and a
/// telephone or account number is a run of digits inside [`PHONE_DIGITS`]. An address is
/// recognised by the `@` it is written with.
pub fn entity_type_of(token: &str) -> Option<&'static str> {
    let token = token.trim_matches(|character: char| !character.is_alphanumeric() && character != '@');
    if token.is_empty() {
        return None;
    }
    if is_email_address(token) {
        return Some(PII_ENTITY_TYPE_EMAIL);
    }
    let digits = token.chars().filter(char::is_ascii_digit).count();
    if digits != token.chars().count() {
        return None;
    }
    // The longer, more specific readings first: a card number and a social security number
    // are each a run of digits of their own length, and every other run inside the
    // telephone bounds is a number somebody is reached or identified on.
    if CREDIT_DEBIT_DIGITS.contains(&digits) {
        return Some(PII_ENTITY_TYPE_CREDIT_DEBIT_NUMBER);
    }
    if digits == SSN_DIGITS {
        return Some(PII_ENTITY_TYPE_SSN);
    }
    PHONE_DIGITS
        .contains(&digits)
        .then_some(PII_ENTITY_TYPE_PHONE)
}

/// Whether `token` is written as an e-mail address: a local part and a domain either side
/// of one `@`, each holding something.
fn is_email_address(token: &str) -> bool {
    let mut parts = token.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

/// The redaction one job asked for: which entity types its transcript has taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiiRedaction {
    /// The `PiiEntityTypes` the request named, or EVERY modelled type for a request that
    /// named none ("If you do not include `PiiEntityTypes` in your request, all PII is
    /// redacted").
    types: Vec<String>,
}

impl PiiRedaction {
    /// The redaction `content_redaction` asks for, or `None` for a job that asked for
    /// none.
    ///
    /// `RedactionType` is the category to redact and `PII` is its only modelled value, so a
    /// request carrying the member asks for PII redaction; a value outside the enum is one
    /// the boundary has already refused.
    pub fn of(content_redaction: Option<&ContentRedaction>) -> Option<Self> {
        let redaction = content_redaction?;
        let types = match redaction.pii_entity_types.as_deref() {
            Some(types) if !types.is_empty() => types.to_vec(),
            // "If you do not include `PiiEntityTypes` in your request, all PII is
            // redacted", which is the enum's own value for every type.
            _ => vec![PII_ENTITY_TYPE_ALL.to_string()],
        };
        Some(Self { types })
    }

    /// Whether this redaction takes out an entity of `entity_type`.
    fn redacts(&self, entity_type: &str) -> bool {
        self.types.iter().any(|named| {
            named.eq_ignore_ascii_case(entity_type) || named.eq_ignore_ascii_case(PII_ENTITY_TYPE_ALL)
        })
    }

    /// `token` as the redacted transcript writes it: [`REDACTED_CONTENT`] for a token
    /// evidencing an entity this redaction takes out, and the token itself for every
    /// other.
    pub fn written(&self, token: &str) -> String {
        match entity_type_of(token) {
            Some(entity_type) if self.redacts(entity_type) => REDACTED_CONTENT.to_string(),
            _ => token.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a written token evidences a PII entity by what it is written as, and a token
    /// that evidences none is not one.
    ///
    /// The catalog of types is the model's own `PiiEntityType` enum; the rows cover the
    /// ones a written token can evidence, each at its own length, with a row past each
    /// published bound of the telephone and card readings.
    #[test]
    fn a_written_token_evidences_the_entity_it_is_written_as() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a dictated telephone number", "2065550147", Some("PHONE")),
            ("the shortest telephone number", "5550147", Some("PHONE")),
            ("one digit short of one", "555014", None),
            (
                "an international number at the longest",
                "441234567890",
                Some("PHONE"),
            ),
            ("a social security number", "123456789", Some("SSN")),
            (
                "a payment card number",
                "4111111111111111",
                Some("CREDIT_DEBIT_NUMBER"),
            ),
            (
                "the shortest payment card number",
                "4111111111111",
                Some("CREDIT_DEBIT_NUMBER"),
            ),
            (
                "the longest payment card number",
                "4111111111111111111",
                Some("CREDIT_DEBIT_NUMBER"),
            ),
            ("one digit past the longest", "41111111111111111111", None),
            ("an e-mail address", "someone@example.com", Some("EMAIL")),
            ("a word", "metformin", None),
            ("a small figure", "500", None),
            ("a word holding an at sign but no domain", "at@home", None),
        ];
        for (case, token, expected) in rows {
            let actual = entity_type_of(token);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a redaction takes out the entity types the request named — every type for a
    /// request that named none — and leaves every other word of the transcript as it was.
    #[test]
    fn a_redaction_takes_out_the_types_the_request_named() {
        let redaction = |types: Option<Vec<&str>>| {
            PiiRedaction::of(Some(&ContentRedaction {
                redaction_type: "PII".to_string(),
                redaction_output: REDACTION_OUTPUT_REDACTED_AND_UNREDACTED.to_string(),
                pii_entity_types: types
                    .map(|types| types.into_iter().map(str::to_string).collect()),
            }))
            .expect("a request carrying the member asks for redaction")
        };
        /// case, the types the request named, the token, what the redacted transcript
        /// writes.
        type Row<'a> = (&'a str, Option<Vec<&'a str>>, &'a str, &'a str);
        let rows: Vec<Row<'_>> = vec![
            (
                "no types named, so all PII",
                None,
                "2065550147",
                REDACTED_CONTENT,
            ),
            (
                "the type of the entity",
                Some(vec!["PHONE"]),
                "2065550147",
                REDACTED_CONTENT,
            ),
            (
                "another type than the entity's",
                Some(vec!["EMAIL"]),
                "2065550147",
                "2065550147",
            ),
            (
                "ALL, which is every type",
                Some(vec!["ALL"]),
                "someone@example.com",
                REDACTED_CONTENT,
            ),
            (
                "a word that is no entity",
                None,
                "metformin",
                "metformin",
            ),
        ];
        for (case, types, token, expected) in rows {
            let actual = redaction(types).written(token);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        assert_eq!(
            PiiRedaction::of(None),
            None,
            "a job that asked for no redaction has none"
        );
    }
}
