// SPDX-License-Identifier: CC0-1.0

//! The CONTINUATION VALUE this plane's listings hand a caller, and how one they issued is
//! told from one a caller made up.
//!
//! A paginated read of this plane answers a page and, while entries remain, a `nextToken`
//! the caller sends back to continue. The position that token names travels INSIDE it —
//! there is no page kept on the side to look up — so a listing that reads the token as a
//! plain position honours any value of that shape: a caller (or a test) can write `2`, `3`,
//! … and page from a position the service never offered it, and nothing distinguishes a
//! value the listing issued from one that was invented. What these APIs answer such a value
//! with is a refusal, which a listing cannot give at all while every well-formed position is
//! acceptable.
//!
//! So a token carries its cursor behind an AUTHENTICATOR computed under a secret this store
//! drew from the system's randomness and never reveals — the one minting this workspace has
//! ([`::service_common::page_tokens`]) — and is rendered in the padded base64 these APIs
//! issue their continuation values in. A caller can read such a token, which is no secret,
//! and cannot produce one: a forged value, an issued value with a character changed, and a
//! value another store minted all fail the same check, and each listing refuses them in its
//! own fixed sentence.
//!
//! A cursor also names the SEQUENCE it belongs to — which listing, and which resource that
//! listing was asked about — so a token issued for one client's subscriptions names no
//! position in another client's, and none in another listing of this plane. The sequence
//! travels as a digest of fixed width ([`::service_common::page_tokens::scope_digest`]), so
//! a token carries no name a caller passed and no position of another read.

use ::service_common::page_tokens::{page_cursor, page_token, scope_digest, PageTokenKey};

/// The LISTINGS of this plane that continue a page with `nextToken`, as the name each one
/// identifies its own cursors by.
///
/// Source: `smithy_query(query="operation", operation="ListSubscriptions,
/// ListRetainedMessages,ListNamedShadowsForThing")` — the three operations of this service
/// whose input binds a `nextToken`, each the operation's own name as the routing table names
/// it.
pub const SUBSCRIPTION_LISTING: &str = "ListSubscriptions";

/// See [`SUBSCRIPTION_LISTING`].
pub const RETAINED_MESSAGE_LISTING: &str = "ListRetainedMessages";

/// See [`SUBSCRIPTION_LISTING`].
pub const NAMED_SHADOW_LISTING: &str = "ListNamedShadowsForThing";

/// The RESOURCE a listing that addresses none was asked about, which is the whole collection:
/// the retained-message listing pages over the broker's topics rather than over one
/// resource's entries.
pub const WHOLE_COLLECTION: &str = "";

/// The separator between the two fields a cursor carries. A unit separator, which neither the
/// sequence digest (hexadecimal) nor the position (decimal) can contain, so the two are read
/// back exactly as they were written.
const CURSOR_FIELD_SEPARATOR: char = '\u{1f}';

/// The `nextToken` that continues `listing` over `resource` at `position`, authenticated
/// under `key` — the token a listing hands back while entries remain.
///
/// `position` is the index the NEXT page starts at, counted over the ordered entries the
/// listing walks, and `resource` the identifier that listing was asked about
/// ([`WHOLE_COLLECTION`] for one that addresses none).
#[must_use]
pub fn issued_page_token(
    key: &PageTokenKey,
    listing: &str,
    resource: &str,
    position: usize,
) -> String {
    page_token(key, &cursor(listing, resource, position))
}

/// The position `token` names in `listing` over `resource`, or `None` for every value this
/// store did not issue for exactly that sequence: a value that is not a minted token at all,
/// one whose cursor was rewritten, one minted by another store, and one minted for another
/// listing or another resource.
///
/// The caller refuses such a token in its listing's own sentence rather than answering some
/// other position's page.
#[must_use]
pub fn issued_page_position(
    key: &PageTokenKey,
    listing: &str,
    resource: &str,
    token: &str,
) -> Option<usize> {
    let read = page_cursor(key, token)?;
    let (sequence, position) = read.split_once(CURSOR_FIELD_SEPARATOR)?;
    (sequence == listing_sequence(listing, resource))
        .then(|| position.parse::<usize>().ok())
        .flatten()
}

/// What an authenticated token carries: the sequence the position belongs to, then the
/// position itself.
fn cursor(listing: &str, resource: &str, position: usize) -> String {
    format!(
        "{}{CURSOR_FIELD_SEPARATOR}{position}",
        listing_sequence(listing, resource)
    )
}

/// The fixed-width stand-in for the sequence a cursor belongs to: one listing of this plane
/// over one resource it was asked about.
fn listing_sequence(listing: &str, resource: &str) -> String {
    scope_digest(&format!("{listing}{CURSOR_FIELD_SEPARATOR}{resource}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest padded-base64 run these APIs issue a continuation value as, which is what
    /// a client reading one sees: groups of four characters drawn from the base64 alphabet,
    /// with `=` only as padding at the end.
    fn is_padded_base64(token: &str) -> bool {
        let padding = token.chars().rev().take_while(|c| *c == '=').count();
        let body = &token[..token.len() - padding];
        token.len().is_multiple_of(4)
            && padding <= 2
            && body
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/')
    }

    /// Every sequence a row below pages: each listing of this plane, over the resources it is
    /// asked about — including a resource name carrying the characters a cursor's own fields
    /// use, and a long one.
    fn sequences() -> Vec<(&'static str, &'static str)> {
        vec![
            (SUBSCRIPTION_LISTING, "a-client"),
            (SUBSCRIPTION_LISTING, "another-client"),
            (SUBSCRIPTION_LISTING, "client\u{1f}with-a-separator"),
            (SUBSCRIPTION_LISTING, ""),
            (RETAINED_MESSAGE_LISTING, WHOLE_COLLECTION),
            (NAMED_SHADOW_LISTING, "a-thing"),
            (NAMED_SHADOW_LISTING, "a-thing-named-rather-at-length-0123456789"),
        ]
    }

    /// The positions a row below continues from: the first, the ones around it, and sizes far
    /// past any page a store of this emulator holds.
    const POSITIONS: [usize; 6] = [0, 1, 2, 20, 200, 4_000_000_000];

    /// RULE: a token this store issued for a sequence names exactly the position it was minted
    /// for, is opaque padded base64, and names no position in any other sequence.
    #[test]
    fn an_issued_token_names_its_own_position_and_no_other_sequences() {
        let key = PageTokenKey::new();
        for (listing, resource) in sequences() {
            for position in POSITIONS {
                let case = format!("{listing} over {resource:?} at {position}");
                let token = issued_page_token(&key, listing, resource, position);
                assert!(
                    is_padded_base64(&token) && token.len() >= 16,
                    "case {case:?}: expected an opaque padded-base64 cursor, got {token:?}"
                );
                assert!(
                    !token.contains(resource) || resource.is_empty(),
                    "case {case:?}: expected the token to carry no name of the request, got \
                     {token:?}"
                );
                assert_eq!(
                    issued_page_position(&key, listing, resource, &token),
                    Some(position),
                    "case {case:?}: expected the token to name the position it was minted for"
                );
                for (other_listing, other_resource) in sequences() {
                    if (other_listing, other_resource) == (listing, resource) {
                        continue;
                    }
                    assert_eq!(
                        issued_page_position(&key, other_listing, other_resource, &token),
                        None,
                        "case {case:?}: expected no position in {other_listing} over \
                         {other_resource:?}"
                    );
                }
            }
        }
    }

    /// RULE: a value this store did not mint names no position at all — a plain index, a
    /// forged base64 value, a token with one character changed, a token of a token, and one
    /// another store minted for the same cursor.
    #[test]
    fn a_token_this_store_did_not_mint_names_no_position() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        let issued = issued_page_token(&key, SUBSCRIPTION_LISTING, "a-client", 1);

        // One character of the issued token changed, at each end and in the middle: the
        // authenticator is over the whole cursor, so each is a value this store never issued.
        let altered: Vec<String> = [0usize, issued.len() / 2, issued.len() - 1]
            .into_iter()
            .map(|at| {
                let mut characters: Vec<char> = issued.chars().collect();
                characters[at] = if characters[at] == 'A' { 'B' } else { 'A' };
                characters.into_iter().collect()
            })
            .collect();

        let mut rows: Vec<(String, String)> = vec![
            ("a plain page index".to_string(), "1".to_string()),
            ("the first index".to_string(), "0".to_string()),
            ("a negative index".to_string(), "-1".to_string()),
            ("no value at all".to_string(), String::new()),
            ("text that is no cursor".to_string(), "not-a-token".to_string()),
            (
                "a forged base64 value".to_string(),
                "c2ltMnJlYWwtbmV2ZXItaXNzdWVkLXBhZ2U".to_string(),
            ),
            (
                "another store's token for the same cursor".to_string(),
                issued_page_token(&another_store, SUBSCRIPTION_LISTING, "a-client", 1),
            ),
            (
                "the issued token with a character appended".to_string(),
                format!("{issued}A"),
            ),
        ];
        rows.extend(
            altered
                .into_iter()
                .enumerate()
                .map(|(index, token)| (format!("the issued token, character {index} changed"), token)),
        );

        for (case, token) in rows {
            assert_eq!(
                issued_page_position(&key, SUBSCRIPTION_LISTING, "a-client", &token),
                None,
                "case {case:?}: expected {token:?} to name no position"
            );
        }

        // The refusals changed nothing: the token this store did issue still names its own
        // position.
        assert_eq!(
            issued_page_position(&key, SUBSCRIPTION_LISTING, "a-client", &issued),
            Some(1),
            "expected the issued token to go on naming its position"
        );
    }
}
