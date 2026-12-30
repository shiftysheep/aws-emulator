// SPDX-License-Identifier: CC0-1.0

//! What IAM holds a policy DOCUMENT member to at its front door, and what it does not.
//!
//! `policyDocumentType` declares two statements about a document's text — a character class
//! and a maximum of [`MAX_POLICY_DOCUMENT_CHARACTERS`] characters — and IAM enforces them
//! differently:
//!
//! * the CLASS is enforced, and a value outside it is refused with the one sentence IAM
//!   answers a value outside a published character class with
//!   ([`super::pattern_refusal`]). It answers for an EMPTY document as well: the expression
//!   requires at least one character, so a document with no characters at all is outside the
//!   form rather than under a length bound;
//! * the character MAXIMUM is not a bound on the text a request may carry. What bounds a
//!   policy is its SIZE, and IAM "doesn't count whitespace when calculating the size of a
//!   policy against this limitation" ("IAM and STS character quotas", IAM User Guide) — the
//!   measure [`super::policy_document_characters`] takes and the policy-size quotas of this
//!   crate are taken against ([`super::MAX_MANAGED_POLICY_CHARACTERS`] and its peers). A
//!   document laid out past the modelled character count with whitespace carries a policy
//!   inside every size IAM publishes, so it is ACCEPTED and the policy is created; a document
//!   whose own characters pass the size quota is refused for that QUOTA, which is the bound
//!   IAM states and the refusal it states it in.
//!
//! The model-level constraint walk can do neither: it counts the text as it arrived, against
//! the declared maximum, and refuses a padded document the service accepts. So a member held
//! to this reading is held OUT of that walk (`skip_validation` on the input shape) and the
//! boundary verdict is reached here instead — one reading for every operation that takes such
//! a document, so two of them cannot judge one document differently.

#[allow(unused_imports)]
use super::*;

/// The maximum `policyDocumentType` declares, in characters: `@length 1..131072`
/// (`smithy_query(query="shape", shape="policyDocumentType")`). Carried for the module docs
/// above — it is the count this reading does NOT hold a document's text to.
pub const MAX_POLICY_DOCUMENT_CHARACTERS: usize = 131_072;

/// The `@pattern` `policyDocumentType` publishes, as the model declares it
/// (`smithy_query(query="shape", shape="policyDocumentType")`) — the key the sentence IAM
/// answers a value outside it with is carried under ([`super::pattern_refusal`]).
const POLICY_DOCUMENT_PATTERN: &str = r"^[\u0009\u000A\u000D\u0020-\u00FF]+$";

/// Whether every character of `document` is one `policyDocumentType`'s published class
/// admits: the tab, the line feed, the carriage return, and the range from the space to
/// U+00FF.
///
/// Read as the class itself rather than through a regular expression; the expression the
/// REFUSAL quotes stays [`POLICY_DOCUMENT_PATTERN`], the one the model declares.
fn inside_the_published_class(document: &str) -> bool {
    document.chars().all(|character| {
        matches!(character, '\u{0009}' | '\u{000A}' | '\u{000D}')
            || ('\u{0020}'..='\u{00FF}').contains(&character)
    })
}

/// How IAM refuses a policy document supplied at `member` whose text is outside the form
/// `policyDocumentType` publishes, and `None` for one inside it — whatever the document is
/// laid out to, since what a policy's size is measured against is its own characters (see the
/// module docs).
///
/// `member` is the member path a refusal names the member by (lowerCamel, as
/// `aws_smithy_schema_server::constraints::path::member` builds it), so the sentence names
/// whichever member of whichever operation carried the document.
pub fn policy_document_refusal(member: &str, document: &str) -> Option<String> {
    if document.is_empty() || !inside_the_published_class(document) {
        return pattern_refusal(member, POLICY_DOCUMENT_PATTERN);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a document's text is held to the published CLASS and not to the published
    /// character count — a document laid out past that count with whitespace is admitted,
    /// however it is padded, because what a policy's size is measured against is its own
    /// characters.
    #[test]
    fn the_published_character_count_does_not_bound_the_text() {
        let statement = r#"{"Version":"2012-10-17","Statement":[]}"#;
        // Rows: how the document is laid out, each one past the published count in a
        // different way, plus the compact document the padding is of.
        let rows: [(&str, String); 5] = [
            ("a compact document", statement.to_string()),
            (
                "a document padded to exactly the published count",
                format!(
                    "{statement}{}",
                    " ".repeat(MAX_POLICY_DOCUMENT_CHARACTERS - statement.len())
                ),
            ),
            (
                "a document padded one character past the published count",
                format!(
                    "{statement}{}",
                    " ".repeat(MAX_POLICY_DOCUMENT_CHARACTERS + 1 - statement.len())
                ),
            ),
            (
                "a document padded far past it with every whitespace character the class admits",
                format!(
                    "{}{statement}{}",
                    "\t\n\r ".repeat(MAX_POLICY_DOCUMENT_CHARACTERS),
                    " ".repeat(MAX_POLICY_DOCUMENT_CHARACTERS)
                ),
            ),
            (
                "a document whose own characters pass the published count",
                format!("\"{}\"", "a".repeat(MAX_POLICY_DOCUMENT_CHARACTERS)),
            ),
        ];
        for (case, document) in rows {
            let refusal = policy_document_refusal("policyDocument", &document);
            assert!(
                refusal.is_none(),
                "case {case:?}: the text is inside the published class, got {refusal:?}"
            );
        }
    }

    /// RULE: a document outside the published character class — an empty one included, since
    /// the expression requires at least one character — is refused with the sentence IAM
    /// answers a value outside a published class with, naming the member it arrived at and
    /// nothing of the document.
    #[test]
    fn a_document_outside_the_published_class_is_refused_by_its_form() {
        // Rows: the document, and the member it arrived at.
        let rows: [(&str, String, &str); 4] = [
            ("an empty document", String::new(), "policyDocument"),
            (
                "a document carrying a character above the class",
                format!("{{\"Version\":\"{}\"}}", '\u{0100}'),
                "policyDocument",
            ),
            (
                "a document carrying a control character the class leaves out",
                format!("{{\"Version\":\"{}\"}}", '\u{0001}'),
                "assumeRolePolicyDocument",
            ),
            (
                "an empty document at another member",
                String::new(),
                "attestationPolicy",
            ),
        ];
        for (case, document, member) in rows {
            let refusal = policy_document_refusal(member, &document);
            let expected = Some(format!(
                "The specified value for {member} is invalid. It must contain only printable \
                 ASCII characters."
            ));
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// RULE (the boundary of the class): the last character the class admits is admitted and
    /// the first one past it is not, so the class is the range the model declares rather than
    /// plain ASCII.
    #[test]
    fn the_published_class_runs_to_the_end_of_its_declared_range() {
        // Rows: the character the document carries, and whether the class admits it.
        let rows: [(&str, char, bool); 8] = [
            ("the tab", '\u{0009}', true),
            ("the line feed", '\u{000A}', true),
            ("the carriage return", '\u{000D}', true),
            ("the vertical tab, which the class leaves out", '\u{000B}', false),
            ("the space, the first of the declared range", '\u{0020}', true),
            ("the unit separator, one below that range", '\u{001F}', false),
            ("U+00FF, the last of the declared range", '\u{00FF}', true),
            ("U+0100, one past that range", '\u{0100}', false),
        ];
        for (case, character, admitted) in rows {
            let document = format!("{{\"Sid\":\"{character}\",\"Statement\":[]}}");
            let refusal = policy_document_refusal("policyDocument", &document);
            assert_eq!(
                refusal.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {refusal:?}"
            );
        }
    }
}
