// SPDX-License-Identifier: CC0-1.0

//! The LAYOUT AWS stores a catalog policy's document in, and so the text a read of one
//! of its versions serves.
//!
//! `GetPolicyVersion` returns "the policy document", URL-encoded per RFC 3986, as the
//! service holds it — the bytes, not an equivalent document: a client that hashes,
//! diffs or displays a managed policy's text compares those bytes with AWS's.
//!
//! A managed policy's document is held as the TEXT its version was created with, so the
//! layout belongs to the POLICY and not to the catalog as a whole: AWS writes its own
//! catalog's documents one member of an object per line, a space after each member's
//! name and ONE TAB of indentation per nesting level, the entries it created before
//! that convention are still held with two spaces per level, and a few are held on one
//! line with no spacing at all. Which entries those are is a
//! fact about the policy, carried beside the catalog here ([`TWO_SPACE_POLICIES`],
//! [`COMPACT_POLICIES`]) the way
//! a published description is carried beside it ([`super::published_description`]) — not
//! read off the entry's row, and not one layout imposed on every policy alike.
//!
//! The catalog's tables carry each policy's document as its CONTENT — the statements
//! AWS publishes for it ([`super::AwsManagedPolicy::document`]) — and this writes that
//! content out in that policy's layout, so the convention is stated once instead of each
//! row carrying its own copy of it. The content itself is untouched: the member order,
//! the values and the statement structure are the entry's.
//!
//! Only AWS's OWN catalog is laid out here. A policy this account created is held as
//! the account wrote it, which is a different store and a different rule.

// This emulator's reading of a JSON document that keeps every object's members in the
// order the text declares them, which is what makes the layout below a re-layout of the
// same document rather than a reordering of it (a general-purpose JSON value sorts an
// object's members, so `Version` would follow `Statement`).
use ::service_common::ordered_json::Document;

/// One tab per nesting level: the indentation AWS's policy tooling writes, and so the one
/// a catalog entry's stored text carries unless that policy is one of the few below.
const TAB_INDENT: &[u8] = b"\t";

/// Two spaces per nesting level: the indentation the oldest entries of AWS's catalog are
/// stored with.
const TWO_SPACE_INDENT: &[u8] = b"  ";

/// The policies of AWS's catalog whose stored document is held two spaces per nesting
/// level rather than one tab.
///
/// SOURCE, for every entry: the text AWS itself serves for that policy — the bytes a read
/// of its version carries — which is the only thing that settles a stored document's
/// layout, the model saying nothing about it. Each entry below is a policy whose served
/// text has been read at that indentation through a read of this catalog's versions; every
/// other entry of the catalog carries the tab layout AWS's policy tooling writes, which is
/// why this is the exception list and not the rule. An entry is added here when that
/// policy's served text is read as two-space indented, and for no other reason: a catalog
/// entry's own content and instants say nothing about its layout.
///
/// Matched by friendly name, the identifier of one policy in AWS's namespace
/// ([`super::aws_managed_policy_named`]), and without regard to ASCII case, the folding
/// every IAM name is keyed under.
const TWO_SPACE_POLICIES: &[&str] = &[
    // Read as two-space indented in a read of its own default version.
    "AdministratorAccess",
    "AWSLambdaBasicExecutionRole",
    "AWSLambdaSQSQueueExecutionRole",
    "AmazonEC2ContainerRegistryReadOnly",
    "AmazonS3FullAccess",
    "AmazonSSMManagedInstanceCore",
    "CloudWatchLambdaInsightsExecutionRolePolicy",
];

/// The policies of AWS's catalog whose stored document is held on ONE line, with no spacing
/// between its tokens at all.
///
/// SOURCE, for every entry: the text AWS itself serves for that policy. A read of this
/// catalog's versions carries the document percent-encoded, and the encoding of the served
/// text for each policy below opens `%7B%22` — an object brace immediately followed by its
/// first member's quote — where an indented document opens `%7B%0A` and then its indentation.
/// So these policies are stored with no line breaks and no indentation, which is a third
/// layout beside the two above and not an indentation width.
///
/// Matched by friendly name, the identifier of one policy in AWS's namespace
/// ([`super::aws_managed_policy_named`]), and without regard to ASCII case.
const COMPACT_POLICIES: &[&str] = &[
    // Read as compact in a read of its own default version.
    "ReadOnlyAccess",
];

/// Whether `policy_name`'s stored document is held on one line with no spacing.
fn is_compact_policy(policy_name: &str) -> bool {
    COMPACT_POLICIES
        .iter()
        .any(|held| held.eq_ignore_ascii_case(policy_name))
}

/// The indentation one nesting level of `policy_name`'s stored document is written with.
fn published_document_indent(policy_name: &str) -> &'static [u8] {
    if TWO_SPACE_POLICIES
        .iter()
        .any(|held| held.eq_ignore_ascii_case(policy_name))
    {
        TWO_SPACE_INDENT
    } else {
        TAB_INDENT
    }
}

/// `document` in the layout AWS stores the catalog policy `policy_name`'s document in: for a
/// policy AWS holds on one line, the same statements with the insignificant whitespace between
/// their tokens removed ([`COMPACT_POLICIES`]); otherwise every member of an object on its own
/// line, a space after each member's name, each element of an array on its own line, and that
/// policy's own indentation per nesting level ([`published_document_indent`]).
///
/// Neither layout is written by hand: the indented one is the maintained serializer's pretty
/// form over the order-preserving reading above, and the one-line one is this workspace's
/// single reading of a document reported with its whitespace removed
/// ([`::service_common::json_document::minified`]), which keeps the member order, the string
/// literals and the number literals the entry carries. Text that is not JSON at all is
/// returned as it stands: this is a layout, not a validation, and nothing in the catalog may
/// be laid out into something a client could not parse.
#[must_use]
pub fn published_document_layout(policy_name: &str, document: &str) -> String {
    if is_compact_policy(policy_name) {
        return ::service_common::json_document::minified(document);
    }
    laid_out(document, published_document_indent(policy_name))
        .unwrap_or_else(|| document.to_string())
}

/// `document` written out with `indent` per nesting level, or `None` when it is not a JSON
/// document at all.
fn laid_out(document: &str, indent: &[u8]) -> Option<String> {
    let parsed = Document::read(document).ok()?;
    let mut written = Vec::new();
    let mut serializer = ::serde_json::Serializer::with_formatter(
        &mut written,
        ::serde_json::ser::PrettyFormatter::with_indent(indent),
    );
    ::serde::Serialize::serialize(&parsed, &mut serializer).ok()?;
    String::from_utf8(written).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a catalog policy's document is stored in the layout AWS holds THAT policy's
    /// text in — a member of an object per line, a space after each member's name, and
    /// that policy's own indentation per nesting level, or one line with no spacing for a
    /// policy AWS holds that way — with the document's own content, order included,
    /// untouched.
    #[test]
    fn a_catalog_document_is_laid_out_as_aws_stores_it() {
        // The rows differ along what the rule generalises over: the nesting of the
        // document (a flat object, a statement list, a list of values, a condition block),
        // the number of statements, an empty collection, text that is no document at all,
        // and which of the three stored layouts the policy is held in — including the same
        // document under a tab-stored policy, under a two-space-stored one and under a
        // compact-stored one, so the layout is shown to follow the policy and not the text.
        let rows: [(&str, &str, &str, &str); 10] = [
            (
                "one statement whose values are strings",
                "ReadOnlyAccess",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
            ),
            (
                "the same document, under a policy AWS stores one member per line",
                "PowerUserAccess",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
                "{\n\t\"Version\": \"2012-10-17\",\n\t\"Statement\": [\n\t\t{\n\t\t\t\
                 \"Effect\": \"Allow\",\n\t\t\t\"Action\": \"*\",\n\t\t\t\
                 \"Resource\": \"*\"\n\t\t}\n\t]\n}",
            ),
            (
                "a compact-stored document spelled with spacing is stored without it",
                "readonlyaccess",
                "{ \"Statement\": [ { \"Effect\": \"Allow\" } ] }",
                r#"{"Statement":[{"Effect":"Allow"}]}"#,
            ),
            (
                "the same document, under a policy AWS stores two spaces per level",
                "AdministratorAccess",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
                "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \
                 \"Effect\": \"Allow\",\n      \"Action\": \"*\",\n      \"Resource\": \"*\"\n    \
                 }\n  ]\n}",
            ),
            (
                "a name spelled in another case still names that policy",
                "administratoraccess",
                r#"{"Statement":[{"Effect":"Allow"}]}"#,
                "{\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\"\n    }\n  ]\n}",
            ),
            (
                "an action list, whose elements stand one per line",
                "AmazonS3ReadOnlyAccess",
                r#"{"Statement":[{"Action":["s3:Get*","s3:List*"]}]}"#,
                "{\n\t\"Statement\": [\n\t\t{\n\t\t\t\"Action\": [\n\t\t\t\t\"s3:Get*\",\n\t\t\t\t\
                 \"s3:List*\"\n\t\t\t]\n\t\t}\n\t]\n}",
            ),
            (
                "two statements",
                "PowerUserAccess",
                r#"{"Statement":[{"Effect":"Allow"},{"Effect":"Deny"}]}"#,
                "{\n\t\"Statement\": [\n\t\t{\n\t\t\t\"Effect\": \"Allow\"\n\t\t},\n\t\t{\n\t\t\t\
                 \"Effect\": \"Deny\"\n\t\t}\n\t]\n}",
            ),
            (
                "a condition block, which nests one level further",
                "PowerUserAccess",
                r#"{"Statement":[{"Condition":{"StringEquals":{"aws:PrincipalOrgID":"o-1"}}}]}"#,
                "{\n\t\"Statement\": [\n\t\t{\n\t\t\t\"Condition\": {\n\t\t\t\t\
                 \"StringEquals\": {\n\t\t\t\t\t\"aws:PrincipalOrgID\": \"o-1\"\n\t\t\t\t}\n\t\t\t\
                 }\n\t\t}\n\t]\n}",
            ),
            (
                "an empty statement list",
                "PowerUserAccess",
                r#"{"Version":"2012-10-17","Statement":[]}"#,
                "{\n\t\"Version\": \"2012-10-17\",\n\t\"Statement\": []\n}",
            ),
            (
                "text that is not a JSON document at all",
                "PowerUserAccess",
                "not a document",
                "not a document",
            ),
        ];

        for (case, policy_name, carried, expected) in rows {
            let actual = published_document_layout(policy_name, carried);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the stored layout {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE as an invariant: the layout is a fixed point — laying out a document already
    /// stored in it changes nothing — and it never changes the document's content, so the
    /// text parses to the same policy it was carried as.
    #[test]
    fn laying_out_a_stored_document_changes_nothing_about_it() {
        // Every document the catalog carries is a case, so the invariant is asserted over
        // the whole table rather than over a row of it.
        for entry in super::super::AWS_MANAGED_POLICIES {
            let Some(carried) = entry.document else {
                continue;
            };
            let case = entry.arn();
            let stored = published_document_layout(entry.policy_name, carried);
            let again = published_document_layout(entry.policy_name, &stored);
            assert_eq!(
                again, stored,
                "case {case:?}: laying out a stored document must change nothing, got \
                 {again:?}"
            );
            let carried_value: ::serde_json::Value = ::serde_json::from_str(carried)
                .unwrap_or_else(|error| panic!("case {case:?}: the carried document must be JSON: {error}"));
            let stored_value: ::serde_json::Value = ::serde_json::from_str(&stored)
                .unwrap_or_else(|error| panic!("case {case:?}: the stored document must be JSON: {error}"));
            assert_eq!(
                stored_value, carried_value,
                "case {case:?}: the layout must not change what the document says, got \
                 {stored:?}"
            );
            assert!(
                stored.contains('\n') || is_compact_policy(entry.policy_name),
                "case {case:?}: a stored document is written one member per line, got \
                 {stored:?}"
            );
        }
    }

    /// RULE: the two-space entries and the compact entries are the EXCEPTIONS — every other
    /// policy of the catalog is stored in the tab layout AWS's policy tooling writes.
    #[test]
    fn only_the_entries_carried_as_two_space_are_stored_with_spaces() {
        for entry in super::super::AWS_MANAGED_POLICIES {
            let Some(stored) = entry.stored_document() else {
                continue;
            };
            let case = entry.arn();
            if is_compact_policy(entry.policy_name) {
                assert!(
                    !stored.contains('\n'),
                    "case {case:?}: this entry is stored on one line, got {stored:?}"
                );
                continue;
            }
            let two_space = TWO_SPACE_POLICIES
                .iter()
                .any(|held| held.eq_ignore_ascii_case(entry.policy_name));
            let second = stored
                .lines()
                .nth(1)
                .unwrap_or_else(|| panic!("case {case:?}: a stored document spans lines"));
            if two_space {
                assert!(
                    second.starts_with("  "),
                    "case {case:?}: this entry is stored two spaces per level, got {second:?}"
                );
            } else {
                assert!(
                    second.starts_with('\t'),
                    "case {case:?}: this entry is stored one tab per level, got {second:?}"
                );
            }
        }
    }
}
