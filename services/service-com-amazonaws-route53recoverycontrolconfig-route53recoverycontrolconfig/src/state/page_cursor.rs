// SPDX-License-Identifier: CC0-1.0

//! How a list operation of this service carries a position from one page to the next.
//!
//! Every list operation here publishes a `NextToken` beside a truncated page and is handed
//! that value back on the call that continues the walk. Two things follow from what such a
//! token IS.
//!
//! A token is OPAQUE: a caller reads no position out of it and hands it back exactly as it
//! arrived. So the position travels INSIDE it, authenticated under a secret the store that
//! issued it draws from the system's randomness and never reveals
//! ([`::service_common::page_tokens::PageTokenKey`], this workspace's one reading of an
//! authenticated cursor). A value no listing of this store minted therefore names no
//! position at all, which is what each list operation answers with its modelled client
//! error — and that is the ONLY value it answers that way.
//!
//! A token names a POSITION in the listing's own total order, not the item that happened to
//! sit there when the page was cut. A continuation resumes at the first item still at or
//! after that position, so an item removed between two calls is simply one the walk no
//! longer reports: the items after it are still reported, which is what makes a token the
//! handle on "the rest of this listing" that a client pages with. The position is the
//! record's creation-order number for the four listings of this service's own resources
//! ([`creation_position`]) and the health check's id for the one listing of Route 53's —
//! each of them the very value its listing is ordered by, so the order a position is
//! compared in is the order the page is cut in.
//!
//! A position means something only in the sequence it was taken from, so a cursor carries
//! the identity of that sequence beside it ([`page_scope`]) and a read refuses a token of
//! another sequence rather than seeking into one the position means nothing in.
//!
//! The authenticated bytes are rendered in the URL-SAFE base64 alphabet, unpadded: every
//! list operation of this service carries `NextToken` as an `httpQuery` member and answers
//! one bounded `length 1..8096, pattern ^[\S]*$`
//! (`smithy_query(query="operation",operation="ListClusters")`). In a query string a `+` of
//! the standard alphabet is read as a space; the alphabet this renders in needs no escaping
//! there at all, and satisfies the answered member's bounds.

use ::base64::Engine as _;

use ::service_common::page_tokens::{scope_digest, PageTokenKey};

use super::{CreatedInScope, DEFAULT_PAGE_SIZE};

/// One page of a list operation: the items to return and the `NextToken` that resumes
/// after them (`None` when this page is the last one).
#[derive(Debug)]
pub struct Page<'a, T> {
    pub items: Vec<&'a T>,
    pub next_token: Option<String>,
}

/// The sequence a cursor names a position in: the operation that walks it and the parent or
/// filter it is walked under — the empty scope for an account-wide walk.
///
/// Two listings that publish different sets of items are two sequences, so a token minted by
/// one of them names no position in the other.
pub fn page_scope(operation: &str, parent: Option<&str>) -> String {
    format!("{operation}#{}", parent.unwrap_or_default())
}

/// The position text a record's place in creation order travels as.
///
/// Zero-padded to the width of the widest creation-order number (`u64::MAX` is 20 decimal
/// digits), so comparing two positions as TEXT orders them as the numbers they are and one
/// comparison serves every listing's position, whatever it is spelled from.
pub fn creation_position(seq: u64) -> String {
    format!("{seq:020}")
}

/// The `NextToken` that resumes the listing `scope` names at `position`: the cursor behind
/// the authenticator this store's key computes over it
/// ([`::service_common::page_tokens::PageTokenKey::mint`]), rendered as one unpadded
/// URL-safe base64 string.
pub fn page_token(key: &PageTokenKey, scope: &str, position: &str) -> String {
    TOKEN_ALPHABET.encode(key.mint(&cursor_text(scope, position)))
}

/// The coding the authenticated bytes travel in, for the reason the module doc gives.
const TOKEN_ALPHABET: ::base64::engine::GeneralPurpose =
    ::base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// What a token carries: the sequence it was minted in, then the position in it. The digest
/// is hexadecimal, so the separator cannot be read inside it however the position is spelled.
fn cursor_text(scope: &str, position: &str) -> String {
    format!("{}:{position}", scope_digest(scope))
}

/// The position a token of the listing `scope` names, or `None` for any value that listing
/// did not mint: one this store never authenticated, and one minted for another sequence.
pub fn page_position(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let cursor = key.cursor_of(&TOKEN_ALPHABET.decode(token).ok()?)?;
    let (digest, position) = cursor.split_once(':')?;
    (digest == scope_digest(scope)).then(|| position.to_string())
}

/// Cut the page `next_token` and `max_results` select out of `ordered`, which is ascending
/// by `position` — the one order the listing publishes its items in.
///
/// `None` only when `next_token` is a value this store's listing of `scope` did not mint,
/// which the caller answers with the list operation's modelled client error. A token it DID
/// mint always names a page: the items that remain at or after the position it carries, so
/// removing the item a page stopped at drops that item from the walk and nothing else.
pub fn paginate<'a, T, P>(
    key: &PageTokenKey,
    scope: &str,
    ordered: &[&'a T],
    position: P,
    next_token: Option<&str>,
    max_results: Option<i32>,
) -> Option<Page<'a, T>>
where
    P: Fn(&T) -> String,
{
    let start = match next_token {
        None => 0,
        Some(token) => {
            let cursor = page_position(key, scope, token)?;
            ordered.partition_point(|item| position(item) < cursor)
        }
    };
    let page_size = match max_results {
        Some(n) if n > 0 => n as usize,
        _ => DEFAULT_PAGE_SIZE,
    };
    let end = start.saturating_add(page_size).min(ordered.len());
    Some(Page {
        items: ordered[start..end].to_vec(),
        next_token: ordered
            .get(end)
            .map(|item| page_token(key, scope, &position(item))),
    })
}

/// [`paginate`] over this service's OWN records, whose order is the creation order the store
/// handed them ([`super::in_creation_order`]): the one place that order is read as a cursor
/// position, so the four listings of records cannot drift apart on what a token of theirs
/// resumes at.
pub fn paginate_records<'a, R: CreatedInScope>(
    key: &PageTokenKey,
    scope: &str,
    ordered: &[&'a R],
    next_token: Option<&str>,
    max_results: Option<i32>,
) -> Option<Page<'a, R>> {
    paginate(
        key,
        scope,
        ordered,
        |record| creation_position(record.creation_seq()),
        next_token,
        max_results,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A token round-trips to the position it was minted for, under the key and the sequence
    /// that minted it and no other, and the position is not legible in it.
    ///
    /// The rows span what a position of this service is spelled from: a creation-order
    /// number (the four listings of its own records, at the first, a middle and the widest
    /// number a store could count to) and a Route 53 health check id (the one listing of
    /// another service's records).
    #[test]
    fn a_token_names_its_own_position_under_its_own_key_and_sequence() {
        let key = PageTokenKey::new();
        let other_store = PageTokenKey::new();
        let scope = page_scope("ListClusters", None);
        let other_scope = page_scope(
            "ListClusters",
            Some("arn:aws:route53-recovery-control::000000000000:cluster/abc"),
        );
        for position in [
            creation_position(0),
            creation_position(7),
            creation_position(u64::MAX),
            "09d3e0a1-9c6d-4c3f-9b0a-4a1d2f3e4b5c".to_string(),
        ] {
            let token = page_token(&key, &scope, &position);
            assert_eq!(
                page_position(&key, &scope, &token),
                Some(position.clone()),
                "case {position}: expected the token to name its own position, got {:?}",
                page_position(&key, &scope, &token)
            );
            assert_eq!(
                page_position(&other_store, &scope, &token),
                None,
                "case {position}: a token of another store names no position, got {:?}",
                page_position(&other_store, &scope, &token)
            );
            assert_eq!(
                page_position(&key, &other_scope, &token),
                None,
                "case {position}: a token of another sequence names no position, got {:?}",
                page_position(&key, &other_scope, &token)
            );
            assert!(
                !token.contains(&position),
                "case {position}: the position must not be legible in {token}"
            );
            // `NextToken` is answered under `length 1..8096, pattern ^[\S]*$` by every list
            // operation of this service
            // (`smithy_query(query="operation",operation="ListClusters")`), and it travels
            // back on the query string, so a token holds no character that needs escaping
            // there.
            assert!(
                (1..=8096).contains(&token.len())
                    && token
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "case {position}: expected a token of a modelled length in the URL-safe \
                 alphabet, got {token:?}"
            );
        }
    }

    /// A value this store's listing did not mint names no position: the bare position a
    /// caller might assemble, the item key the page reported, text that is not base64, and a
    /// value with the SHAPE of a minted token.
    #[test]
    fn a_token_this_store_did_not_mint_names_no_position() {
        let key = PageTokenKey::new();
        let scope = page_scope("ListClusters", None);
        let forged = TOKEN_ALPHABET.encode(
            [
                vec![0_u8; ::service_common::page_tokens::AUTHENTICATOR_BYTES].as_slice(),
                cursor_text(&scope, &creation_position(1)).as_bytes(),
            ]
            .concat(),
        );
        for (case, token) in [
            ("the bare position", creation_position(1)),
            (
                "the item key a page reports",
                "arn:aws:route53-recovery-control::000000000000:cluster/abc".to_string(),
            ),
            ("text that is not base64", "not-a-cursor".to_string()),
            ("an empty token", String::new()),
            ("a minted token's shape with a forged authenticator", forged),
        ] {
            let named = page_position(&key, &scope, &token);
            assert_eq!(
                named, None,
                "case {case}: expected no position, got {named:?}"
            );
        }
    }

    /// Paging walks every item once in the listing's order, and a position whose item is
    /// gone resumes at what remains after it rather than refusing the walk.
    ///
    /// The rows span the page size against the population and WHICH item is removed between
    /// the two calls: the one the token names and the one before it.
    #[test]
    fn a_cursor_resumes_at_what_remains_at_or_after_its_position() {
        let key = PageTokenKey::new();
        let scope = page_scope("ListAssociatedRoute53HealthChecks", Some("a-routing-control"));
        let items: Vec<String> = (0..5).map(|n| format!("check-{n}")).collect();
        let position = |item: &String| item.clone();

        for page_size in [1_i32, 2, 5, 6] {
            let ordered: Vec<&String> = items.iter().collect();
            let page = paginate(&key, &scope, &ordered, position, None, Some(page_size))
                .expect("no token asks for the first page");
            let first: Vec<String> = page.items.iter().map(|item| (*item).clone()).collect();
            assert_eq!(
                first,
                items[..(page_size as usize).min(items.len())].to_vec(),
                "case MaxResults={page_size}: expected the first page in order, got {first:?}"
            );
            let Some(token) = page.next_token else {
                continue;
            };

            for removed in [first.len(), first.len().saturating_sub(1)] {
                let left: Vec<String> = items
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| *at != removed)
                    .map(|(_, item)| item.clone())
                    .collect();
                let ordered: Vec<&String> = left.iter().collect();
                let page = paginate(&key, &scope, &ordered, position, Some(&token), Some(1000))
                    .unwrap_or_else(|| {
                        panic!(
                            "case MaxResults={page_size} without {}: a token this listing \
                             minted names a page",
                            items[removed]
                        )
                    });
                let rest: Vec<String> = page.items.iter().map(|item| (*item).clone()).collect();
                let expected: Vec<String> = left
                    .iter()
                    .filter(|item| item.as_str() >= items[first.len()].as_str())
                    .cloned()
                    .collect();
                assert_eq!(
                    rest, expected,
                    "case MaxResults={page_size} without {}: expected the items at or after \
                     the cursor, got {rest:?}",
                    items[removed]
                );
            }
        }
    }
}
