// SPDX-License-Identifier: CC0-1.0

//! The paging rule every paginated list of this service follows, written once.
//!
//! A paginated list of this service answers at most one page of its collection: it takes
//! `maxResults` entries (the model's own maximum when the request names none), hands out an
//! opaque `nextToken` naming the last entry of the page when the collection holds more, and
//! refuses a token it did not issue for that collection rather than silently answering a
//! first page. Every step of that rule lives here — the token's encoding, the cursor a
//! request resumes after, the refusal of a token from elsewhere, the page size and the
//! lookahead that decides whether a token is owed — so the four paginated operations share
//! one copy of it and no two of them can word or compute the same thing differently.

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The page a paginated list of this service returns when the caller names no `maxResults`,
/// so one small request cannot serialise an entire collection. It is `MaxResults`' own
/// documented maximum (range 1..100), and the caller pages on with `nextToken` exactly as it
/// would with an explicit `maxResults`.
pub const DEFAULT_PAGE_SIZE: usize = 100;

/// The `ValidationExceptionReason` a request refused because one of its fields could not be
/// read at all carries — a `nextToken` that is not a token this service issued for the
/// collection being listed. From the same catalogue as
/// [`super::FIELD_VALIDATION_FAILED`] (`crate::ops::types::VALIDATION_EXCEPTION_REASON_VALUES`).
pub const CANNOT_PARSE: &str = "CannotParse";

/// The opaque `nextToken` a paginated list of this service hands out: it carries the SCOPE
/// it was issued for — the registry whose records are being listed, or the name of the
/// collection ([`PUBLISHERS_PAGE_SCOPE`], [`ASSOCIATIONS_PAGE_SCOPE`]) — and the last key of
/// the page, hex-encoded (the `hex` crate this crate already depends on) so a caller reads
/// it as nothing but a cursor — and hex satisfies `NextToken`'s `^\S*$`, holding no
/// whitespace.
///
/// The scope is the part before the first `/`, so a cursor that itself carries `/` (a
/// record's ARN) survives the round trip.
pub fn encode_page_token(scope: &str, cursor: &str) -> String {
    ::hex::encode(format!("{scope}/{cursor}"))
}

/// The scope [`encode_page_token`] names a page of `ListPublishers` with. It is no registry
/// id (`RegistryId` is 12..16 alphanumerics), so one list's token cannot resume another's.
pub const PUBLISHERS_PAGE_SCOPE: &str = "publishers";

/// The scope [`encode_page_token`] names a page of `ListPublisherAssociations` with, for the
/// same reason as [`PUBLISHERS_PAGE_SCOPE`].
pub const ASSOCIATIONS_PAGE_SCOPE: &str = "associations";

/// The scope [`encode_page_token`] names a page of `ListRegistries` with, for the same reason
/// as [`PUBLISHERS_PAGE_SCOPE`]: it is no registry id, so a token issued for one list cannot
/// resume another's.
pub const REGISTRIES_PAGE_SCOPE: &str = "registries";

/// The cursor a page token resumes after, or `None` when the token is not one this
/// service issued for `scope` — which is a refusal, not an implicit first page.
pub fn decode_page_token(scope: &str, token: &str) -> Option<String> {
    let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    let (issued_for, cursor) = decoded.split_once('/')?;
    (issued_for == scope && !cursor.is_empty()).then(|| cursor.to_string())
}

/// How a token refusal names the scope the token would have had to be issued for, for a list
/// of a collection of the account: the collection itself is what a token belongs to.
pub const COLLECTION_SCOPE_NOUN: &str = "collection";

/// How a token refusal names the scope the token would have had to be issued for, for a list
/// whose collection belongs to ONE registry: the registry is what a token belongs to.
pub const REGISTRY_SCOPE_NOUN: &str = "registry";

/// How this service refuses a `nextToken` it did not issue for the collection being listed:
/// the field that could not be read, in a sentence naming what the value is not and the scope
/// a token would have had to be issued for (`collection` or `registry`, see
/// [`COLLECTION_SCOPE_NOUN`]). The ONE place this refusal is built, so no two paginated
/// operations word or classify the same failure differently.
fn invalid_page_token(scope_noun: &str) -> ValidationException {
    let detail = format!("not a pagination token this service issued for this {scope_noun}");
    ValidationException {
        message: format!("nextToken is {detail}"),
        reason: CANNOT_PARSE.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: "nextToken".to_string(),
            message: detail,
        }]),
    }
}

/// The cursor this request resumes after: `None` for a first page — an absent or empty
/// `nextToken` — the decoded cursor for a token this service issued for `scope`, and the
/// refusal [`invalid_page_token`] builds for anything else.
pub fn resume_after(
    scope: &str,
    scope_noun: &str,
    next_token: Option<&str>,
) -> Result<Option<String>, ValidationException> {
    match next_token.filter(|token| !token.is_empty()) {
        None => Ok(None),
        Some(token) => decode_page_token(scope, token)
            .map(Some)
            .ok_or_else(|| invalid_page_token(scope_noun)),
    }
}

/// How many entries one page carries: the `maxResults` the request named, or
/// [`DEFAULT_PAGE_SIZE`] when it named none. A value below the model's own minimum still
/// pages, one entry at a time, rather than answering an empty page for ever.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.map_or(DEFAULT_PAGE_SIZE, |requested| requested.max(1) as usize)
}

/// One page of `items`, with the `nextToken` the page owes.
///
/// `items` is the collection already narrowed to what this request selects and already
/// positioned after the cursor the request resumed at, in the order the collection is keyed
/// in. One entry beyond the page is looked at to decide whether anything is left: when there
/// is, it is dropped and the key of the page's LAST entry becomes the token, so the next page
/// resumes exactly where this one stopped and no entry is reported twice or skipped.
pub fn take_page<T>(
    scope: &str,
    page_size: usize,
    items: impl Iterator<Item = T>,
    key: impl Fn(&T) -> &str,
) -> (Vec<T>, Option<String>) {
    let mut page: Vec<T> = items.take(page_size.saturating_add(1)).collect();
    if page.len() <= page_size {
        return (page, None);
    }
    page.pop();
    let next_token = page.last().map(|last| encode_page_token(scope, key(last)));
    (page, next_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A token round-trips through its scope, and only through its scope: the four paginated
    /// listings each name their own, so a token issued for one resumes nothing in another.
    #[test]
    fn a_token_resumes_only_the_scope_it_was_issued_for() {
        // Rows differ along the SCOPE a token was issued for (the three collection scopes and
        // a registry id, which is what `ListRegistryRecords` scopes its tokens by) and along
        // the cursor's shape (a bare key, a domain, an ARN carrying `/` and `:`).
        let rows: Vec<(&str, &str)> = vec![
            (PUBLISHERS_PAGE_SCOPE, "example.com"),
            (ASSOCIATIONS_PAGE_SCOPE, "arn:aws:agent-registry::1:a/record/b"),
            (REGISTRIES_PAGE_SCOPE, "abcdefghijkl"),
            ("abcdefghijkl", "0123456789ab"),
        ];
        for (scope, cursor) in &rows {
            let token = encode_page_token(scope, cursor);
            assert_eq!(
                decode_page_token(scope, &token).as_deref(),
                Some(*cursor),
                "case {scope:?}/{cursor:?}: a token resumes at the cursor it was issued for, \
                 got {:?}",
                decode_page_token(scope, &token)
            );
            for (other, _) in &rows {
                if other == scope {
                    continue;
                }
                assert!(
                    decode_page_token(other, &token).is_none(),
                    "case {scope:?}/{cursor:?}: the token resumes nothing in scope {other:?}, \
                     got {:?}",
                    decode_page_token(other, &token)
                );
            }
        }
    }

    /// The page size is the request's `maxResults`, the model's maximum when it names none,
    /// and never zero.
    #[test]
    fn the_page_size_is_what_the_request_asked_for() {
        // Rows differ along the `maxResults` given: absent, the model's published bounds
        // (range 1..100, `smithy_query(query="shape", shape="MaxResults")`), one inside them,
        // values below the minimum, which still page one entry at a time, and one above the
        // maximum, which is passed through for the framework's own `@range` refusal to answer.
        let rows: Vec<(Option<i32>, usize)> = vec![
            (None, DEFAULT_PAGE_SIZE),
            (Some(1), 1),
            (Some(7), 7),
            (Some(100), 100),
            (Some(0), 1),
            (Some(-5), 1),
            (Some(1_000), 1_000),
        ];
        for (max_results, expected) in rows {
            let actual = page_size(max_results);
            assert_eq!(
                actual, expected,
                "case {max_results:?}: expected a page of {expected}, got {actual}"
            );
        }
    }

    /// A page carries at most `maxResults` entries and owes a token exactly when the
    /// collection holds more, and that token resumes at the page's last key.
    #[test]
    fn a_page_owes_a_token_only_when_entries_are_left() {
        // Rows differ along how many entries are left against the page size: fewer than a
        // page, exactly a page, and more than a page.
        let collection = ["a", "b", "c", "d", "e"];
        for size in 1..=6usize {
            let (page, token) = take_page(
                REGISTRIES_PAGE_SCOPE,
                size,
                collection.iter(),
                |entry| **entry,
            );
            let expected: Vec<&&str> = collection.iter().take(size).collect();
            assert_eq!(
                page, expected,
                "case page size {size}: expected the first {size} entries, got {page:?}"
            );
            let expected_token = (size < collection.len()).then(|| {
                encode_page_token(REGISTRIES_PAGE_SCOPE, page.last().expect("a non-empty page"))
            });
            assert_eq!(
                token, expected_token,
                "case page size {size}: a token is owed only with entries left, got {token:?}"
            );
        }
    }

    /// The refusal of a token from elsewhere is one sentence, built in one place, naming the
    /// scope the token would have had to be issued for.
    #[test]
    fn a_token_from_elsewhere_is_refused_in_one_wording() {
        // Rows differ along the scope noun the refusal names and along WHAT makes the token
        // unusable: not a token at all, a token of another collection, and an empty cursor.
        for scope_noun in [COLLECTION_SCOPE_NOUN, REGISTRY_SCOPE_NOUN] {
            for token in [
                "not-a-token",
                &encode_page_token(PUBLISHERS_PAGE_SCOPE, "example.com"),
                &encode_page_token(REGISTRIES_PAGE_SCOPE, ""),
            ] {
                let refusal = resume_after(REGISTRIES_PAGE_SCOPE, scope_noun, Some(token))
                    .expect_err("a token this service did not issue is refused");
                let expected_message = format!(
                    "nextToken is not a pagination token this service issued for this {scope_noun}"
                );
                assert_eq!(
                    (refusal.message.as_str(), refusal.reason.as_str()),
                    (expected_message.as_str(), CANNOT_PARSE),
                    "case {scope_noun:?}/{token:?}: expected the shared token refusal, got \
                     {refusal:?}"
                );
                let field = refusal
                    .field_list
                    .as_ref()
                    .and_then(|fields| fields.first())
                    .expect("the refusal names the field it could not read");
                assert_eq!(
                    field.name, "nextToken",
                    "case {scope_noun:?}/{token:?}: the refusal names nextToken, got {field:?}"
                );
            }
        }
        for first_page in [None, Some("")] {
            let resumed = resume_after(REGISTRIES_PAGE_SCOPE, COLLECTION_SCOPE_NOUN, first_page)
                .expect("an absent token is a first page, not a refusal");
            assert!(
                resumed.is_none(),
                "case {first_page:?}: an absent token resumes nothing, got {resumed:?}"
            );
        }
    }
}
