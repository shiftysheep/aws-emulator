// SPDX-License-Identifier: CC0-1.0

//! How large a key policy document a request may carry: KMS's key-policy quota, and WHAT
//! of a submitted document is counted against it.
//!
//! # The rule
//!
//! The quota bounds the POLICY, not the text a caller happened to write it in. Two
//! requests that state the same policy are one document and count the same, so the size
//! is measured on the policy as the policy language reads it rather than on the request's
//! characters:
//!
//! * the layout BETWEEN a document's tokens is not counted — the `Policy` member's
//!   modelled pattern (`^[\u0009\u000A\u000D\u0020-\u00FF]+$`,
//!   `smithy_query(query="shape",shape="PolicyType")`) admits tab, line feed, carriage
//!   return and space precisely so a document may be written out in any layout, and a
//!   document differing from another only by that layout is canonicalized to the same
//!   rendering when it is stored ([`super::attached_key_policy`]). So a valid document
//!   padded with layout up to the member's own `@length` maximum is still within the
//!   quota, while content past it is not;
//! * a value the language gives TWO spellings of is counted in the one spelling its
//!   reading gives it. The spelling a key policy carries is the account principal: the
//!   language names a whole account either by its 12-digit id or by that account's root
//!   ARN and defines the two as the same principal, which this tree reads in one place
//!   (`::service_common::iam_policy_principals::account_principal_id`). So an account
//!   principal counts as the account it names, whichever of the two the request wrote,
//!   and padding a document cannot be undone by re-spelling its principals.
//!
//! Counted in CHARACTERS, which is what the refusal says and what the member's pattern
//! admits — every character up to `\u00FF`, including the ones whose UTF-8 encoding takes
//! two bytes.
//!
//! One measurement for every operation that accepts a key policy — `CreateKey`,
//! `PutKeyPolicy` and `ReplicateKey` — so no two of them bound a document differently or
//! word the refusal differently.
//!
//! One concern of [`super`]'s store, in its own file: everything here is reached as
//! `crate::state::…`, because the parent re-exports it.

use super::*;

/// The characters of a key policy document that are LAYOUT rather than content: the three
/// control characters and the space the `Policy` member's modelled pattern admits (see the
/// module docs). Every other character the pattern admits is content.
const POLICY_LAYOUT_CHARACTERS: [char; 4] = ['\t', '\n', '\r', ' '];

/// How many characters of `policy` the key-policy quota counts: the policy the document
/// states, written as the policy language reads it (see the module docs) — its tokens with
/// no layout between them, and each account principal as the account it names.
///
/// Counted over the document the REQUEST carried rather than over the canonical rendering
/// the key stores ([`super::attached_key_policy`]): that rendering lays a document out
/// with a layout of its own, so measuring it would charge a caller for whitespace this
/// service wrote.
///
/// Text that is no JSON document at all — refused for its shape, not for its size — states
/// no policy to read, so what is counted is the characters it carries, its layout aside.
#[must_use]
pub fn measured_key_policy_characters(policy: &str) -> usize {
    let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(policy) else {
        return policy
            .chars()
            .filter(|character| !POLICY_LAYOUT_CHARACTERS.contains(character))
            .count();
    };
    counted_document(document).to_string().chars().count()
}

/// `document` with every account principal written as the account it names, which is the
/// form the quota counts it in (see the module docs).
///
/// WHERE a document names principals is the policy language's own
/// (`::service_common::iam_policy_principals::PRINCIPAL_STATEMENT_ELEMENTS` under
/// `AWS_PRINCIPAL_TYPE`), so a value standing anywhere else — a resource, an action, a
/// condition's values — is counted as it was written: the two spellings are equivalent for
/// a PRINCIPAL, and nowhere else.
fn counted_document(mut document: ::serde_json::Value) -> ::serde_json::Value {
    let Some(element) = document.get_mut(::service_common::iam_policy::REQUIRED_POLICY_ELEMENT)
    else {
        return document;
    };
    // "Statement" is either one statement or a list of them, the two forms the language
    // writes a document's statements in.
    let statements: &mut [::serde_json::Value] = match element {
        ::serde_json::Value::Array(statements) => statements.as_mut_slice(),
        statement => ::std::slice::from_mut(statement),
    };
    for statement in statements {
        for named in ::service_common::iam_policy_principals::PRINCIPAL_STATEMENT_ELEMENTS {
            if let Some(element) = statement.get_mut(named) {
                count_accounts_as_accounts(element);
            }
        }
    }
    document
}

/// One principal ELEMENT with each of the accounts it names written as that account: the
/// `AWS` type's values, which is where the language names an account, written either as one
/// value or as a list of them.
fn count_accounts_as_accounts(element: &mut ::serde_json::Value) {
    let Some(named) =
        element.get_mut(::service_common::iam_policy_principals::AWS_PRINCIPAL_TYPE)
    else {
        return;
    };
    match named {
        ::serde_json::Value::Array(values) => {
            for value in values {
                count_account_as_account(value);
            }
        }
        value => count_account_as_account(value),
    }
}

/// One principal VALUE written as the account it names, when it names one: an account's
/// root ARN is the account's own id, and every other value — the wildcard, an identity's
/// ARN, an account id already — names no other spelling and stands as it is.
fn count_account_as_account(value: &mut ::serde_json::Value) {
    if let ::serde_json::Value::String(principal) = value {
        if let Some(account) =
            ::service_common::iam_policy_principals::account_principal_id(principal)
        {
            *principal = account;
        }
    }
}

/// Why `policy` is past KMS's key-policy quota ([`MAX_KEY_POLICY_CHARACTERS`]), or `None`
/// when it is within it.
///
/// The sentence is KMS's own for this refusal: entirely fixed text but for the bound and
/// the size of the document the REQUEST carried, which is the one thing about the request
/// it reports — counted the way the quota counts it, so the two numbers of the sentence are
/// the same arithmetic.
#[must_use]
pub fn key_policy_quota_refusal(policy: &str) -> Option<String> {
    let counted = measured_key_policy_characters(policy);
    (counted > MAX_KEY_POLICY_CHARACTERS).then(|| {
        format!(
            "Keys support only policies up to {MAX_KEY_POLICY_CHARACTERS} characters long in \
             this region. The supplied policy was {counted} characters long."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document granting the account named by `principal` every KMS action, with `sid` as
    /// its statement id and `layout` written between its tokens — so a row differs from
    /// another only in the ONE thing it varies.
    fn document(sid: &str, principal: &::serde_json::Value, layout: &str) -> String {
        let statement = ::serde_json::json!({
            "Sid": sid,
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "kms:*",
            "Resource": "*",
        });
        let compact =
            ::serde_json::json!({"Version": "2012-10-17", "Statement": [statement]}).to_string();
        compact.replace(',', &format!(",{layout}"))
    }

    /// The quota counts the POLICY: the document's tokens with no layout between them, and
    /// an account principal as the account it names, so every spelling of one document
    /// counts the same.
    #[test]
    fn one_policy_counts_the_same_however_it_is_written() {
        let account = ::engine::emulator_account_id();
        let root = ::service_common::iam_policy_principals::account_root_arn(account);
        // (case, the principal as written, the layout between the tokens)
        let rows: [(&str, ::serde_json::Value, &str); 5] = [
            ("the account by its id", ::serde_json::json!(account), ""),
            ("the account by its root ARN", ::serde_json::json!(root), ""),
            ("the root ARN, laid out", ::serde_json::json!(root), "\n  "),
            ("the account id, laid out", ::serde_json::json!(account), "\t"),
            (
                "the root ARN, laid out with every layout character",
                ::serde_json::json!(root),
                "\r\n\t ",
            ),
        ];

        // The size of the first row, which every other row states the same policy as.
        let mut expected: Option<usize> = None;
        for (case, principal, layout) in rows {
            let counted = measured_key_policy_characters(&document("Sid", &principal, layout));
            let first = *expected.get_or_insert(counted);
            assert_eq!(
                counted, first,
                "case {case:?}: one policy counts {first} characters however it is written, \
                 got {counted}"
            );
        }
    }

    /// What the quota counts, row by row: layout is not counted, content is, an account
    /// principal counts as the account it names, and text that is no document at all counts
    /// its own characters.
    #[test]
    fn the_quota_counts_the_policy_rather_than_the_request_text() {
        let account = ::engine::emulator_account_id();
        let root = ::service_common::iam_policy_principals::account_root_arn(account);
        // The wrapper every row below shares, measured once so a row names only its own
        // size: the document with an empty statement id and the account's own id as its
        // principal.
        let wrapper = measured_key_policy_characters(&document(
            "",
            &::serde_json::json!(account),
            "",
        ));
        // (case, document, the characters the quota counts)
        let rows: [(&str, String, usize); 8] = [
            ("the smallest document", "{}".to_string(), 2),
            (
                "padded with every layout character",
                "\t\r\n {}\n\t  \r".to_string(),
                2,
            ),
            (
                "text that is no document, with layout past the quota",
                format!("{}{}", "A".repeat(8), " ".repeat(4_096)),
                8,
            ),
            (
                "an account principal by its id",
                document("", &::serde_json::json!(account), ""),
                wrapper,
            ),
            (
                // The root ARN spells the same account as `arn:aws:iam::<account>:root`,
                // which is the id with 18 characters of ARN written around it.
                "the same principal by its root ARN",
                document("", &::serde_json::json!(root), ""),
                wrapper,
            ),
            (
                "a statement id of its own content",
                document("A".repeat(64).as_str(), &::serde_json::json!(root), ""),
                wrapper + 64,
            ),
            (
                // A list is a spelling of its own — the brackets the language writes
                // around a value are the document's — and each value in it is still the
                // account it names.
                "the same principal written as a list of one",
                document("", &::serde_json::json!([root]), ""),
                wrapper + 2,
            ),
            (
                "two accounts in a list, one spelled each way",
                document(
                    "",
                    &::serde_json::json!([root, ::engine::emulator_account_id()]),
                    "",
                ),
                // The brackets, the comma between the two values, and the second account
                // written as its id in quotes.
                wrapper + 2 + 1 + (account.chars().count() + 2),
            ),
        ];

        for (case, policy, expected) in rows {
            let counted = measured_key_policy_characters(&policy);
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} counted characters, got {counted}"
            );
        }
    }

    /// The bound itself: a policy whose counted size sits AT the quota is within it, one
    /// character past it is refused, and the refusal names the bound and that counted size
    /// — never the request's own character count, which a laid-out document makes larger.
    #[test]
    fn the_refusal_names_the_bound_and_the_counted_size() {
        let root = ::serde_json::json!(::service_common::iam_policy_principals::account_root_arn(
            ::engine::emulator_account_id()
        ));
        // A document whose counted size is exactly `counted`, grown in its statement id.
        let sized = |counted: usize, layout: &str| {
            let wrapper = measured_key_policy_characters(&document("", &root, layout));
            document(
                &"p".repeat(counted - wrapper),
                &root,
                layout,
            )
        };

        // (case, the counted size, the layout written between the tokens)
        let rows: [(&str, usize, &str); 5] = [
            ("at the quota", MAX_KEY_POLICY_CHARACTERS, ""),
            ("at the quota, laid out", MAX_KEY_POLICY_CHARACTERS, "\n\t "),
            ("one character past the quota", MAX_KEY_POLICY_CHARACTERS + 1, ""),
            (
                "one character past the quota, laid out",
                MAX_KEY_POLICY_CHARACTERS + 1,
                "\n  ",
            ),
            ("well past the quota", MAX_KEY_POLICY_CHARACTERS + 4_096, ""),
        ];

        for (case, counted, layout) in rows {
            let policy = sized(counted, layout);
            let measured = measured_key_policy_characters(&policy);
            assert_eq!(
                measured, counted,
                "case {case:?}: the row's document must count {counted} characters, got \
                 {measured}"
            );
            let refusal = key_policy_quota_refusal(&policy);
            let expected = (counted > MAX_KEY_POLICY_CHARACTERS).then(|| {
                format!(
                    "Keys support only policies up to {MAX_KEY_POLICY_CHARACTERS} characters \
                     long in this region. The supplied policy was {counted} characters long."
                )
            });
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
}
