// SPDX-License-Identifier: CC0-1.0

//! How this service reads, and refuses, the values a request binds to its
//! REQUEST LINE — the `@httpLabel` segments of the path and the `@httpQuery`
//! parameters — whose documented form the model does not declare.
//!
//! A form a MODELLED constraint declares is checked ahead of every handler by
//! the framework's constraint walk. The forms collected here are stated by the
//! member's own DOCUMENTATION instead — a query parameter the member documents
//! as a Boolean, an id whose grammar the model pins only on the member a
//! response reports it in, a page size the operation documents a lower ceiling
//! for than the shape it shares, an account id — so no walk can derive them and
//! the handler that owns the member applies them itself.
//!
//! Two things are this module's, and both are the reason it exists rather than
//! each handler spelling its own sentence:
//!
//! * the CHECK, so one form is read one way wherever a member carries it
//!   ([`is_allow_list_id`], [`boolean_query_value`], and the tree's own reading
//!   of an account id, `::service_common::arn::is_account_id`);
//! * the REFUSAL, worded through the framework's own renderer — the envelope,
//!   the member path and the requirement all come from it — so a form this
//!   service enforces by hand reads exactly like one the model declares.
//!
//! WHEN the check runs is the handler's, and it is the same everywhere: a value
//! bound to the request line is read before the handler consults any state,
//! including whether Macie is enabled, because a request whose syntax is wrong
//! was never a request this service could act on.

use ::aws_smithy_schema_server::constraints::path;
use ::aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use ::service_common::validation::{quoted_echo, rendered_list};
use ::service_common::validation_message::{
    collection_clause, element_set_requirement, envelope_over, requirement,
};

/// The grammar of an allow list's id, as a refusal quotes the expression.
///
/// The model pins it on the member every allow-list RESPONSE reports the id in
/// (`GetAllowListResponse$id` -> `__stringMin22Max22PatternAZ0922`, length
/// 22..22, pattern `^[a-z0-9]{22}$`), while the member a REQUEST carries it in
/// is an unconstrained `__string`; the id is the same id either way, so the form
/// the response's member declares is the form a request has to spell it in. The
/// anchors are dropped because a clause quotes the expression a value has to
/// satisfy, not the whole-value spelling of it.
pub const ALLOW_LIST_ID_PATTERN: &str = "[a-z0-9]{22}";

/// Whether `value` is spelled as an allow list's id: exactly
/// [`crate::state::RESOURCE_ID_LEN`] characters, each a lowercase ASCII letter
/// or a digit — [`ALLOW_LIST_ID_PATTERN`] read as a test.
#[must_use]
pub fn is_allow_list_id(value: &str) -> bool {
    value.len() == crate::state::RESOURCE_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
}

/// The member an allow-list operation binds the list's id to, as a clause
/// spells the path: `GetAllowList`, `UpdateAllowList` and `DeleteAllowList`
/// each declare it `id` and bind it to the `{id}` label of their URI.
pub const ALLOW_LIST_ID_MEMBER: &str = "id";

/// The member a paginated read binds its page size to, as a clause spells the
/// path: every paginated operation of this service declares it `maxResults` and
/// binds it to the `maxResults` query parameter.
pub const MAX_RESULTS_MEMBER: &str = "maxResults";

/// The refusal `id` earns when it is not spelled as an allow list's id, or
/// `None` when it is.
///
/// The ONE place the allow-list id check and its wording meet, so every
/// operation that takes the id in its request line refuses the same values the
/// same way.
#[must_use]
pub fn allow_list_id_refusal(id: &str) -> Option<String> {
    (!is_allow_list_id(id))
        .then(|| pattern_refusal_message(ALLOW_LIST_ID_MEMBER, id, ALLOW_LIST_ID_PATTERN))
}

/// How many digits an Amazon Web Services account id has, which is the length
/// the requirements a clause states for such a member are written against.
pub const ACCOUNT_ID_DIGITS: usize = 12;

/// The digits an account id is spelled with, as a refusal quotes the
/// expression.
const ACCOUNT_ID_PATTERN: &str = "[0-9]*";

/// The refusal a list of account ids earns when an entry of it is not spelled
/// as an account id, or `None` when every entry is.
///
/// WHAT an account id is comes from the tree's one reading of that form,
/// [`::service_common::arn::is_account_id`], so this service cannot disagree
/// with another about it; only the clause is worded here.
#[must_use]
pub fn account_ids_refusal(member: &str, submitted: &[String]) -> Option<String> {
    submitted
        .iter()
        .any(|entry| !::service_common::arn::is_account_id(entry))
        .then(|| account_id_entries_message(member, submitted))
}

/// The member a clause names when the id addressing ONE member ACCOUNT does
/// not carry an account id's form. The operations that address such an account
/// bind the id to a `{id}` label, and what that label holds is the id of an
/// Amazon Web Services account, so a clause about its form is stated at the
/// account id it is.
pub const MEMBER_ACCOUNT_ID_MEMBER: &str = "accountId";

/// The grammar of an account id as a clause stating it as ONE requirement
/// quotes the expression: exactly [`ACCOUNT_ID_DIGITS`] decimal digits. The
/// length that expression repeats is checked against that constant by this
/// module's own test, so the two cannot drift apart.
///
/// This is the same form [`::service_common::arn::is_account_id`] reads, worded
/// as the single pattern a clause about ONE such value quotes — whereas
/// [`ACCOUNT_ID_PATTERN`] is the digits half of the three requirements a clause
/// about a LIST of them states together with the two length bounds.
const MEMBER_ACCOUNT_ID_PATTERN: &str = "[0-9]{12}";

/// The refusal an id addressing ONE member account earns when it is not spelled
/// as an account id, or `None` when it is.
///
/// WHAT an account id is comes from the tree's one reading of that form,
/// [`::service_common::arn::is_account_id`], the way
/// [`account_ids_refusal`] reads the entries of a list; only the clause is
/// worded here, and it quotes the value as sent.
#[must_use]
pub fn member_account_id_refusal(id: &str) -> Option<String> {
    (!::service_common::arn::is_account_id(id)).then(|| {
        pattern_refusal_message(MEMBER_ACCOUNT_ID_MEMBER, id, MEMBER_ACCOUNT_ID_PATTERN)
    })
}

/// The refusal `value` earns at `member` when it is above the `ceiling` the
/// operation documents for that member, or `None` when it is not.
#[must_use]
pub fn over_ceiling_refusal(member: &str, value: i32, ceiling: usize) -> Option<String> {
    (i64::from(value) > ceiling as i64).then(|| over_ceiling_message(member, value, ceiling))
}

/// `value` read as the Boolean its member documents, or the sentence refusing a
/// value that is neither of a Boolean's two spellings.
///
/// The member these values arrive in targets `__string`, so nothing before the
/// handler converts it: the conversion is made here, and a value that is not one
/// of the two words the member's documentation names ("set this value to true",
/// "set this value to false") is not a Boolean the service can act on. Case is
/// not part of the spelling.
///
/// # Errors
///
/// The sentence a failed conversion states, for the caller to refuse the request
/// with: the value it sent and the type that value could not become. WHICH class
/// that sentence travels in belongs to the operation that answers it — the layer
/// that READS a request ([`crate::scaffolded::Scaffolded::unreadable_request_value`])
/// where the protocol converts the member, and this service's modelled
/// `ValidationException` ("an error that occurred due to a syntax error in a
/// request") where the operation reads it itself — so this function states the
/// sentence alone.
pub fn boolean_query_value(value: &str) -> Result<bool, String> {
    if value.eq_ignore_ascii_case("true") {
        return Ok(true);
    }
    if value.eq_ignore_ascii_case("false") {
        return Ok(false);
    }
    Err(unconvertible_as_boolean_message(value))
}

/// The sentence a value that could not be read as a Boolean is refused with: the
/// value the request sent and the type it could not be converted to, which are
/// the two facts a caller has to reconcile. Built from the REQUEST — the value
/// is quoted as sent, held to the ceiling every clause of this service quotes a
/// value under, so no refusal is sized by the request that earned it.
#[must_use]
pub fn unconvertible_as_boolean_message(value: &str) -> String {
    format!("'{}' can not be converted to Boolean", quoted_echo(value))
}

/// AWS's constraint-violation refusal for `member`, whose value does not satisfy
/// the `pattern` its documentation states.
///
/// `value` is the value AS SENT, because the value half of the clause is where a
/// caller sees its own input reported back; the CHECK is the caller's to make
/// against the value itself, this only renders.
#[must_use]
pub fn pattern_refusal_message(member: &str, value: &str, pattern: &str) -> String {
    let violation = Violation {
        path: path::member(member),
        kind: ViolationKind::Pattern(pattern.to_string()),
        value: Some(quoted_echo(value).into_owned()),
        sensitive: false,
    };
    // One violation always renders an envelope; the fallback keeps this
    // infallible rather than answering a refusal with no sentence at all.
    envelope(&[violation]).unwrap_or_default()
}

/// AWS's constraint-violation refusal for `member`, a number the request filled
/// with a value above the `ceiling` the operation documents for it.
#[must_use]
pub fn over_ceiling_message(member: &str, value: i32, ceiling: usize) -> String {
    let violation = Violation {
        path: path::member(member),
        kind: ViolationKind::MaxValue(ceiling.to_string()),
        value: Some(value.to_string()),
        sensitive: false,
    };
    envelope(&[violation]).unwrap_or_default()
}

/// AWS's constraint-violation refusal for `member`, a list of account ids at
/// least one entry of which is not spelled as an account id.
///
/// A constraint an ELEMENT of a collection breaks is stated at the COLLECTION
/// member, with the whole set of requirements an entry has to satisfy nested
/// inside it and the submitted list quoted as a list renders — the grouping the
/// shared module words for every service that states such a clause. `submitted`
/// is the list AS SENT, every entry in request order, because one clause is
/// about the member rather than about whichever entry happened to fail.
#[must_use]
pub fn account_id_entries_message(member: &str, submitted: &[String]) -> String {
    let entries: Vec<&str> = submitted.iter().map(String::as_str).collect();
    let rendered = rendered_list(&entries);
    let requirements = [
        requirement(ViolationKind::MaxLength(ACCOUNT_ID_DIGITS as i64)),
        requirement(ViolationKind::MinLength(ACCOUNT_ID_DIGITS as i64)),
        requirement(ViolationKind::Pattern(ACCOUNT_ID_PATTERN.to_string())),
    ];
    let clause = collection_clause(
        &path::member(member),
        Some(&quoted_echo(&rendered)),
        &element_set_requirement(&requirements),
    );
    envelope_over(&[clause]).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{
        account_id_entries_message, account_ids_refusal, boolean_query_value, is_allow_list_id,
        member_account_id_refusal, over_ceiling_message, pattern_refusal_message,
        unconvertible_as_boolean_message, ACCOUNT_ID_DIGITS, ALLOW_LIST_ID_PATTERN,
        MEMBER_ACCOUNT_ID_PATTERN,
    };

    /// An id is an allow list's exactly when it is 22 lowercase letters and
    /// digits. The rows vary along length, case and the characters an id may
    /// not carry.
    #[test]
    fn an_allow_list_id_is_twenty_two_lowercase_letters_and_digits() {
        for (case, value, expected) in [
            ("22 lowercase letters", "abcdefghijklmnopqrstuv", true),
            ("22 digits", "0123456789012345678901", true),
            ("22 letters and digits", "zyxwvutsrq9876543210aa", true),
            ("an uppercase letter", "ABCDEFGHIJ0123456789ZZ", false),
            ("one uppercase letter only", "zyxwvutsrq9876543210aA", false),
            ("21 characters", "zyxwvutsrq9876543210a", false),
            ("23 characters", "zyxwvutsrq9876543210aaa", false),
            ("empty", "", false),
            ("a hyphen", "zyxwvutsrq-876543210aa", false),
            ("a multi-byte character", "zyxwvutsrq9876543210a\u{e9}", false),
        ] {
            let actual = is_allow_list_id(value);
            assert_eq!(
                actual, expected,
                "case {case:?} ({value:?}): expected is_allow_list_id == {expected}, \
                 got {actual}"
            );
        }
    }

    /// A list of account ids is refused exactly when an entry of it is not
    /// twelve digits — the tree's own reading of that form, applied per entry.
    /// The rows vary along length, the characters a digit is not, and which
    /// entry of the list breaks it.
    #[test]
    fn a_list_is_refused_exactly_when_an_entry_is_not_an_account_id() {
        for (case, submitted, refused) in [
            ("one account id", vec!["111122223333"], false),
            ("two account ids", vec!["111122223333", "000000000000"], false),
            ("a trailing letter", vec!["11112222333x"], true),
            ("a leading letter", vec!["x11112222333"], true),
            ("eleven digits", vec!["11112222333"], true),
            ("thirteen digits", vec!["1111222233334"], true),
            ("an empty entry", vec![""], true),
            ("a hyphenated id", vec!["1111-2222-333"], true),
            ("the second entry", vec!["111122223333", "short"], true),
            ("no entry at all", vec![], false),
        ] {
            let owned: Vec<String> = submitted.iter().map(|id| (*id).to_string()).collect();
            let actual = account_ids_refusal("accountIds", &owned);
            assert_eq!(
                actual.is_some(),
                refused,
                "case {case:?} ({submitted:?}): expected a refusal == {refused}, got {actual:?}"
            );
        }
    }

    /// An id addressing ONE member account is refused exactly when it is not
    /// twelve digits, and the clause quotes the value as sent at the account id
    /// it is. The rows vary along length, the characters a digit is not, and
    /// where in the value they sit.
    #[test]
    fn a_member_account_id_is_refused_exactly_when_it_is_not_twelve_digits() {
        for (case, id, refused) in [
            ("twelve digits", "111122223333", false),
            ("twelve zeroes", "000000000000", false),
            ("ten digits", "1234567890", true),
            ("eleven digits", "11112222333", true),
            ("thirteen digits", "1111222233334", true),
            ("a trailing letter", "11112222333x", true),
            ("a leading letter", "x11112222333", true),
            ("a hyphenated id", "1111-2222-333", true),
            ("a word", "not-an-account", true),
            ("nothing", "", true),
            ("twelve non-ASCII digits", "１１１１２２２２３３３３", true),
        ] {
            let actual = member_account_id_refusal(id);
            assert_eq!(
                actual.is_some(),
                refused,
                "case {case:?} ({id:?}): expected a refusal == {refused}, got {actual:?}"
            );
            if refused {
                let expected = format!(
                    "1 validation error detected: Value '{id}' at 'accountId' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: [0-9]{{12}}"
                );
                assert_eq!(
                    actual.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?} ({id:?}): expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// The expression a clause about one account id quotes repeats exactly the
    /// number of digits an account id carries, so the sentence and the check
    /// cannot state different lengths.
    #[test]
    fn the_quoted_account_id_expression_repeats_the_digits_an_account_id_carries() {
        let expected = format!("[0-9]{{{ACCOUNT_ID_DIGITS}}}");
        assert_eq!(
            MEMBER_ACCOUNT_ID_PATTERN, expected,
            "the quoted expression must repeat {ACCOUNT_ID_DIGITS} digits, \
             got {MEMBER_ACCOUNT_ID_PATTERN:?}"
        );
    }

    /// A query value converts to a Boolean exactly for the two words that spell
    /// one, in any case, and every other value is refused with the value it sent
    /// and the type it could not become.
    #[test]
    fn a_boolean_query_value_converts_only_for_the_two_words_that_spell_one() {
        for (case, value, expected) in [
            ("true", "true", Some(true)),
            ("false", "false", Some(false)),
            ("an upper-case true", "TRUE", Some(true)),
            ("a capitalised false", "False", Some(false)),
            ("a word that is neither", "sometimes", None),
            ("a numeric boolean", "1", None),
            ("an empty value", "", None),
            ("a padded true", " true", None),
            ("a negation", "no", None),
        ] {
            let actual = boolean_query_value(value);
            match expected {
                Some(flag) => assert_eq!(
                    actual.as_ref().ok(),
                    Some(&flag),
                    "case {case:?} ({value:?}): expected Ok({flag}), got {actual:?}"
                ),
                None => assert_eq!(
                    actual,
                    Err(unconvertible_as_boolean_message(value)),
                    "case {case:?} ({value:?}): expected the unconvertible sentence, \
                     got {actual:?}"
                ),
            }
        }
    }

    /// The unconvertible sentence quotes the value the request sent and names
    /// the type it could not become, whatever that value is.
    #[test]
    fn the_unconvertible_sentence_quotes_the_value_and_names_the_type() {
        for (case, value, expected) in [
            (
                "a word",
                "sometimes",
                "'sometimes' can not be converted to Boolean",
            ),
            ("a digit", "1", "'1' can not be converted to Boolean"),
            ("nothing", "", "'' can not be converted to Boolean"),
        ] {
            let actual = unconvertible_as_boolean_message(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A value far longer than any clause may quote is held to the shared
    /// ceiling, so the refusal is not sized by the request that earned it.
    #[test]
    fn a_quoted_value_past_the_ceiling_is_elided() {
        let huge = "x".repeat(64 * 1024);
        for (case, message) in [
            (
                "the unconvertible sentence",
                unconvertible_as_boolean_message(&huge),
            ),
            (
                "a pattern clause",
                pattern_refusal_message("id", &huge, ALLOW_LIST_ID_PATTERN),
            ),
        ] {
            assert!(
                message.contains("bytes]"),
                "case {case:?}: a value past the ceiling must be elided, got {} bytes",
                message.len()
            );
            assert!(
                message.len() < 17 * 1024,
                "case {case:?}: the refusal must not be sized by the request, got {} bytes",
                message.len()
            );
        }
    }

    /// Each refusal states AWS's envelope over one clause: the submitted value,
    /// the member it sat at and the requirement it broke — whatever the member,
    /// the value and the requirement are.
    #[test]
    fn each_refusal_states_the_envelope_the_member_and_the_requirement() {
        for (case, actual, expected) in [
            (
                "an id outside the allow-list grammar",
                pattern_refusal_message("id", "ABCDEFGHIJ0123456789ZZ", ALLOW_LIST_ID_PATTERN),
                "1 validation error detected: Value 'ABCDEFGHIJ0123456789ZZ' at 'id' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{22}"
                    .to_string(),
            ),
            (
                "another id, at another member",
                pattern_refusal_message("listId", "not-an-id", ALLOW_LIST_ID_PATTERN),
                "1 validation error detected: Value 'not-an-id' at 'listId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [a-z0-9]{22}"
                    .to_string(),
            ),
            (
                "a page size one past the ceiling",
                over_ceiling_message("maxResults", 11, 10),
                "1 validation error detected: Value '11' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 10"
                    .to_string(),
            ),
            (
                "a page size far past the ceiling",
                over_ceiling_message("maxResults", 25, 10),
                "1 validation error detected: Value '25' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 10"
                    .to_string(),
            ),
            (
                "one account id that is not one",
                account_id_entries_message("accountIds", &["11112222333x".to_string()]),
                "1 validation error detected: Value '[11112222333x]' at 'accountIds' failed to \
                 satisfy constraint: Member must satisfy constraint: [Member must have length \
                 less than or equal to 12, Member must have length greater than or equal to 12, \
                 Member must satisfy regular expression pattern: [0-9]*]"
                    .to_string(),
            ),
            (
                "a list whose second entry is not one",
                account_id_entries_message(
                    "accountIds",
                    &["111122223333".to_string(), "short".to_string()],
                ),
                "1 validation error detected: Value '[111122223333, short]' at 'accountIds' \
                 failed to satisfy constraint: Member must satisfy constraint: [Member must have \
                 length less than or equal to 12, Member must have length greater than or equal \
                 to 12, Member must satisfy regular expression pattern: [0-9]*]"
                    .to_string(),
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
