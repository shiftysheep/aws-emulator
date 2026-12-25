// SPDX-License-Identifier: CC0-1.0

//! The opaque `nextToken` every paginated LISTING of this service hands out, and the
//! one page of a key-ordered walk a token resumes.
//!
//! A listing's cursor is the service's own state, not a value a client composes: the
//! only token that resumes a walk is one a page of that listing ISSUED, and anything
//! else — a corrupted token, a truncated one, one another listing minted, one a
//! caller built to look like a cursor — names no position in the sequence of pages and
//! is refused ([`super::invalid_next_token`]). That is one decision for every listing,
//! so every listing asks it here ([`resume_at`]) rather than spelling it out again.
//!
//! A position means something only inside the ONE sequence it was taken in, so what a
//! cursor belongs to is the walked collection TOGETHER WITH the filters that were in
//! force when the page stopped there ([`page_scope`]): a request whose filters differ
//! walks another sequence, in which the records ahead of that position are not the
//! ones the page already reported, so its cursor is a token that walk never issued and
//! is refused rather than seeked into.
//!
//! What tells the two apart is the workspace's sealed-cursor rendering
//! ([`::service_common::page_tokens`]): the position travels SEALED inside the token
//! under a secret this store drew and never reveals ([`PageTokenKey`]), so a caller
//! cannot produce a token that opens to a position the store did not hand it. Every
//! cursor of this service is the NAME of a stored record — a `monitorName` or a
//! `scopeId` — so it is sealed rather than carried in the clear behind an
//! authenticator: a cursor in a client log or a request trace then spells out no
//! stored name. The position stays readable to the service that sealed it, which is
//! what lets a listing resume from a token it issued even after the record the
//! previous page stopped at was deleted — the cursor is compared as a lower bound on
//! the walk's key order rather than looked up.

use super::*;

pub use ::service_common::page_tokens::PageTokenKey;

/// The identity of the one SEQUENCE a cursor names a position in: the listing's `tag`
/// and the `filters` in force, the second rendered as the fixed-width stand-in the
/// workspace vends for a paging scope
/// ([`::service_common::page_tokens::scope_digest`]).
///
/// Each filter is its member's name as the model spells it, with the value the request
/// carried for it or `None` where the request named none — which is a sequence of its
/// own, the unfiltered walk, and not the same as any value. The rendering is
/// length-prefixed, so no value can spell out another filter's name or value and two
/// different filter sets never name one sequence.
///
/// Digested rather than carried verbatim because a scope is built from REQUEST text:
/// the digest keeps the SIZE of an issued token a property of this service rather than
/// of the request that asked for it, and nothing ever reads a scope back out of a
/// cursor — a reader only compares the scope a token was sealed under with the scope of
/// the read replaying it.
pub fn page_scope(tag: &str, filters: &[(&str, Option<&str>)]) -> String {
    let mut sequence = String::from(tag);
    for (member, value) in filters {
        match value {
            None => sequence.push_str(&format!("{member}=;")),
            Some(value) => sequence.push_str(&format!("{member}={}:{value};", value.len())),
        }
    }
    format!(
        "{tag}{}",
        ::service_common::page_tokens::scope_digest(&sequence)
    )
}

/// The `nextToken` that resumes the `scope` listing at `key`.
///
/// `nextToken` is a plain `String` in the model with no documented form, so it is this
/// service's to choose: the sequence the position belongs to ([`page_scope`]) and the
/// key the next page starts at, SEALED under this store's key, hex-coded. Sealed
/// rather than authenticated in the clear
/// because the key is a stored record's name. Hex rather than base64 because the
/// token travels back in a query string (`?nextToken=...`), where hex needs no
/// escaping while base64's `+` would arrive as a space; the codec is the `hex` crate
/// this crate already renders digests with, not a codec written here.
///
/// The seal is deterministic, so one position of one listing always travels as the
/// same token and a read repeated answers the same way.
pub fn page_token(token_key: &PageTokenKey, scope: &str, key: &str) -> String {
    ::hex::encode(token_key.seal(&format!("{scope}{key}")))
}

/// The key a `nextToken` resumes the `scope` listing at, or `None` when the token is not
/// one this walk issued: a value that is not hex, one whose seal this store's key
/// does not open (a value a caller assembled, one another store issued, one changed on
/// the way back), one this store sealed for a DIFFERENT sequence — another listing, or
/// the same listing under other filters — one naming no key at all, and any RE-SPELLING
/// of a token this walk issued.
///
/// The last of those is why the decoded position is resolved only from the one string
/// [`page_token`] would itself write for it: `::hex::decode` reads the upper-case and
/// mixed-case hex digits `::hex::encode` never emits, so a value whose characters
/// differ from the token this listing wrote is a value this listing did not issue.
pub fn decode_page_token(token_key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let raw = ::hex::decode(token).ok()?;
    let cursor = token_key.unseal(&raw)?;
    let key = cursor.strip_prefix(scope).filter(|key| !key.is_empty())?;
    (page_token(token_key, scope, key) == token).then(|| key.to_string())
}

/// The position an incoming `nextToken` resumes the `scope` listing at: `Ok(None)` for a
/// request that carries no cursor, which asks for the FIRST page; `Ok(Some(key))` for a
/// token a page of this listing issued; and the modelled refusal
/// ([`super::invalid_next_token`]) for every other value, which names no position in
/// this listing's sequence of pages ([`decode_page_token`]).
///
/// This is the WHOLE of the decision a paginated listing of this service makes about an
/// incoming cursor, so it is made once here, beside the codec whose rule it is, rather
/// than once per listing: a handler names its own page tag and lifts the refusal into
/// its own `ValidationException` variant, and a change to how an unissued cursor is
/// treated then reaches every listing at once.
pub fn resume_at(
    token_key: &PageTokenKey,
    scope: &str,
    next_token: Option<&str>,
) -> Result<Option<String>, ValidationException> {
    match next_token {
        None => Ok(None),
        Some(token) => decode_page_token(token_key, scope, token)
            .map(Some)
            .ok_or_else(invalid_next_token),
    }
}

/// One page of a `@paginated` list over key-ordered `(key, item)` pairs: at most
/// `max_results` items (never more than [`MAX_PAGE_SIZE`]) starting at `after`, and
/// the token that resumes after them.
///
/// An absent `max_results` asks for everything, which this service answers with at
/// most [`MAX_PAGE_SIZE`] items plus a resume token: no single call returns the whole
/// store. The returned token is `None` on the last page, so paging through yields
/// every item exactly once.
pub fn page<'a, T, I>(
    items: I,
    token_key: &PageTokenKey,
    scope: &str,
    after: Option<&str>,
    max_results: Option<i32>,
) -> (Vec<&'a T>, Option<String>)
where
    I: Iterator<Item = (&'a String, &'a T)>,
{
    // `after` is a key this listing itself handed out ([`decode_page_token`]), so it is
    // applied as a lower bound on the walk's key order rather than looked up: the walk
    // resumes even if the record the previous page stopped at is gone.
    let cursor = after.unwrap_or_default().to_string();
    let mut remaining = items.skip_while(move |(key, _)| key.as_str() < cursor.as_str());
    // A `maxResults` outside 1..25 is refused by the boundary validator before a
    // handler runs; the clamp is what makes an ABSENT one a bounded page.
    let limit = max_results.map_or(MAX_PAGE_SIZE, |value| value.clamp(1, MAX_PAGE_SIZE)) as usize;
    let page: Vec<&T> = remaining
        .by_ref()
        .take(limit)
        .map(|(_, item)| item)
        .collect();
    let next = remaining
        .next()
        .map(|(key, _)| page_token(token_key, scope, key));
    (page, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every listing's tag, so the rules below are asserted for all three rather than
    /// for whichever one a caller reached first.
    const TAGS: [&str; 3] = [
        MONITORS_PAGE_TAG,
        SCOPES_PAGE_TAG,
        PERFORMANCE_MONITORS_PAGE_TAG,
    ];

    /// Every filtered sequence a cursor of this service can be taken in: each listing's
    /// tag with the filters its own `@httpQuery` members declare, over every value the
    /// model declares for them —
    /// `smithy_query(query="operation",operation="ListMonitors,ListPerformanceMonitors,ListScopes")`:
    /// `ListScopes` takes none, `ListMonitors` takes `monitorStatus` (MonitorStatus:
    /// ACTIVE | DELETING | ERROR | INACTIVE | PENDING) and `ListPerformanceMonitors`
    /// takes that and `monitorType` (PerformanceMonitorType: VPC). `None` is the
    /// request that names the filter not at all.
    fn sequences() -> Vec<(String, String)> {
        let statuses = [
            None,
            Some("ACTIVE"),
            Some("DELETING"),
            Some("ERROR"),
            Some("INACTIVE"),
            Some("PENDING"),
        ];
        let mut sequences = vec![(
            "ListScopes".to_string(),
            page_scope(SCOPES_PAGE_TAG, &[]),
        )];
        for status in statuses {
            sequences.push((
                format!("ListMonitors monitorStatus={status:?}"),
                page_scope(MONITORS_PAGE_TAG, &[("monitorStatus", status)]),
            ));
            for monitor_type in [None, Some("VPC")] {
                sequences.push((
                    format!(
                        "ListPerformanceMonitors monitorStatus={status:?} \
                         monitorType={monitor_type:?}"
                    ),
                    page_scope(
                        PERFORMANCE_MONITORS_PAGE_TAG,
                        &[("monitorStatus", status), ("monitorType", monitor_type)],
                    ),
                ));
            }
        }
        sequences
    }

    #[test]
    fn one_cursor_names_one_filtered_sequence() {
        let token_key = PageTokenKey::new();
        let sequences = sequences();

        // The filters in force are part of what a cursor belongs to, so no two of
        // them name one sequence — and a sequence is named the same way every time it
        // is walked, so a client paging it twice is handed the same cursor.
        for (case, scope) in &sequences {
            for (other_case, other) in &sequences {
                assert_eq!(
                    scope == other,
                    case == other_case,
                    "case {case} vs {other_case}: two filtered sequences are one exactly \
                     when their filters are, got {scope} and {other}"
                );
            }
        }

        for (case, scope) in &sequences {
            for key in keys() {
                let issued = page_token(&token_key, scope, &key);
                assert_eq!(
                    resume_at(&token_key, scope, Some(&issued)).map_err(|error| error.message),
                    Ok(Some(key.clone())),
                    "case {case} {key:?}: a cursor resumes the sequence it was taken in, got {:?}",
                    resume_at(&token_key, scope, Some(&issued)).map_err(|error| error.message)
                );
                // Every OTHER sequence — another listing, and the same listing under
                // other filters — never issued this cursor, so it is refused rather
                // than seeked into.
                for (other_case, other) in &sequences {
                    if other == scope {
                        continue;
                    }
                    assert_eq!(
                        decode_page_token(&token_key, other, &issued),
                        None,
                        "case {case} -> {other_case} {key:?}: a cursor of one filtered \
                         sequence resumes no other, got {:?}",
                        decode_page_token(&token_key, other, &issued)
                    );
                }
            }
        }
    }

    #[test]
    fn a_filtered_sequence_is_named_in_the_width_of_the_service_not_of_the_request() {
        // A scope is built from request text, which the model leaves unbounded, so it
        // is named by a fixed-width stand-in: the token a page hands out is the same
        // size whatever the request that asked for it carried.
        let token_key = PageTokenKey::new();
        let key = "monitor";
        let short = page_scope(MONITORS_PAGE_TAG, &[("monitorStatus", Some("ACTIVE"))]);
        for width in [1usize, 64, 4096] {
            let long = "v".repeat(width);
            let wide = page_scope(MONITORS_PAGE_TAG, &[("monitorStatus", Some(&long))]);
            assert_eq!(
                page_token(&token_key, &wide, key).len(),
                page_token(&token_key, &short, key).len(),
                "case filter of {width} characters: a cursor's size is the service's, got {}",
                page_token(&token_key, &wide, key).len()
            );
        }
    }

    /// The positions a cursor can name, differing in the form and the size of the key:
    /// a minted `scopeId`, a one-character resource name, one carrying the tags' own
    /// punctuation, a non-ASCII one, and one far longer than any record's key.
    fn keys() -> Vec<String> {
        vec![
            "00000000-0000-4000-8000-000000000001".to_string(),
            "a".to_string(),
            "monitors/1:scopes/1:".to_string(),
            "naïve-monitor-\u{1F600}".to_string(),
            "k".repeat(512),
        ]
    }

    /// Whether `haystack` carries `needle` anywhere in it.
    fn carries(haystack: &[u8], needle: &[u8]) -> bool {
        !needle.is_empty()
            && haystack.len() >= needle.len()
            && haystack
                .windows(needle.len())
                .any(|window| window == needle)
    }

    /// The shortest needle whose PRESENCE in a token means the token spelled it out: a
    /// run of one or two bytes turns up in sealed output by chance, so finding it there
    /// says nothing, while four bytes land by chance in a token of this size less than
    /// once in a hundred million times. The shorter keys of [`keys`] are held to the
    /// resume and refusal rules below instead.
    const DISCLOSED_NEEDLE_BYTES: usize = 4;

    #[test]
    fn a_token_spells_out_nothing_of_the_position_it_names() {
        let token_key = PageTokenKey::new();
        for tag in TAGS {
            for key in keys() {
                let token = page_token(&token_key, tag, &key);
                let raw = ::hex::decode(&token).expect("an issued token is hex");
                if key.len() >= DISCLOSED_NEEDLE_BYTES {
                    assert!(
                        !carries(&raw, key.as_bytes()),
                        "case {tag} {key:?}: the key must not be readable in the token, got {token}"
                    );
                }
                assert!(
                    !carries(&raw, tag.as_bytes()),
                    "case {tag} {key:?}: the tag must not be readable in the token, got {token}"
                );
                // Repeating the read answers the same token, so a client paging the
                // same position twice is handed the same cursor.
                assert_eq!(
                    page_token(&token_key, tag, &key),
                    token,
                    "case {tag} {key:?}: one position travels as one token, got {:?}",
                    page_token(&token_key, tag, &key)
                );
            }
        }
    }

    #[test]
    fn a_minted_token_resumes_the_position_it_names() {
        let token_key = PageTokenKey::new();
        for tag in TAGS {
            for key in keys() {
                let token = page_token(&token_key, tag, &key);
                assert_eq!(
                    decode_page_token(&token_key, tag, &token),
                    Some(key.clone()),
                    "case {tag} {key:?}: expected the token to resume its own position, got {:?}",
                    decode_page_token(&token_key, tag, &token)
                );
                for other in TAGS {
                    if other == tag {
                        continue;
                    }
                    assert_eq!(
                        decode_page_token(&token_key, other, &token),
                        None,
                        "case {tag} -> {other} {key:?}: one listing's token resumes no other, got {:?}",
                        decode_page_token(&token_key, other, &token)
                    );
                }
            }
        }
    }

    #[test]
    fn a_token_this_store_did_not_issue_resumes_nothing() {
        let token_key = PageTokenKey::new();
        // A second store: its tokens are sealed under its own key, so neither
        // store resumes the other's walk.
        let other_store = PageTokenKey::new();

        for tag in TAGS {
            for key in keys() {
                let issued = page_token(&token_key, tag, &key);
                let raw = ::hex::decode(&issued).expect("an issued token is hex");
                // A sealed cursor leaves a caller no piece of an issued token it can
                // re-position, so the nearest forgery it can build is some LEADING
                // run of an issued token with a position spelled behind it. The rows
                // vary how much of the token it keeps: none of it, half of it, all of
                // it.
                let spliced = |kept: usize, position: String| {
                    ::hex::encode([&raw[..kept], position.as_bytes()].concat())
                };
                let rows = [
                    ("not hex at all", "not-a-token".to_string()),
                    ("the empty token", String::new()),
                    ("the tag alone, in the clear", ::hex::encode(tag)),
                    (
                        "the tag and the key, in the clear",
                        spliced(0, format!("{tag}{key}")),
                    ),
                    (
                        "half of this token ahead of the tag with no key",
                        spliced(raw.len() / 2, tag.to_string()),
                    ),
                    (
                        "half of this token ahead of another key",
                        spliced(raw.len() / 2, format!("{tag}{key}-elsewhere")),
                    ),
                    (
                        "the whole of this token ahead of another key",
                        spliced(raw.len(), format!("{tag}{key}-elsewhere")),
                    ),
                    (
                        "half of this token ahead of another listing's tag",
                        spliced(
                            raw.len() / 2,
                            format!(
                                "{}{key}",
                                TAGS.iter()
                                    .find(|other| **other != tag)
                                    .expect("another listing's tag")
                            ),
                        ),
                    ),
                    (
                        "the token with its last byte dropped",
                        issued[..issued.len() - 2].to_string(),
                    ),
                    (
                        "the token re-spelled in upper-case hex",
                        issued.to_uppercase(),
                    ),
                    (
                        "another store's token for the same position",
                        page_token(&other_store, tag, &key),
                    ),
                ];
                for (case, token) in rows {
                    // The one row that can fail to be a forgery: an upper-case
                    // re-spelling of a token whose own hex carries no letters is that
                    // same token, which this listing did issue.
                    if token == issued {
                        continue;
                    }
                    assert_eq!(
                        decode_page_token(&token_key, tag, &token),
                        None,
                        "case {tag} {key:?}: {case} ({token:?}) must resume nothing, got {:?}",
                        decode_page_token(&token_key, tag, &token)
                    );
                }
            }
        }
    }

    #[test]
    fn one_decision_answers_every_listing_an_incoming_cursor() {
        let token_key = PageTokenKey::new();
        let refusal = invalid_next_token().message;
        for tag in TAGS {
            for key in keys() {
                let issued = page_token(&token_key, tag, &key);
                // A request carrying no cursor asks for the first page: a position of
                // `None` rather than a refusal.
                assert_eq!(
                    resume_at(&token_key, tag, None).map_err(|error| error.message),
                    Ok(None),
                    "case {tag} {key:?}: an absent cursor starts the walk, got {:?}",
                    resume_at(&token_key, tag, None).map_err(|error| error.message)
                );
                assert_eq!(
                    resume_at(&token_key, tag, Some(&issued)).map_err(|error| error.message),
                    Ok(Some(key.clone())),
                    "case {tag} {key:?}: an issued cursor resumes its own position, got {:?}",
                    resume_at(&token_key, tag, Some(&issued)).map_err(|error| error.message)
                );
                // The forms a cursor can arrive in that this listing never issued:
                // not a token at all, the empty one, one carrying the position in the
                // clear, a re-spelling of an issued one, and one of ANOTHER listing.
                let unissued = [
                    ("not hex at all", "not-a-token".to_string()),
                    ("the empty token", String::new()),
                    (
                        "the tag and the key, in the clear",
                        ::hex::encode(format!("{tag}{key}")),
                    ),
                    (
                        "the token re-spelled in upper-case hex",
                        issued.to_uppercase(),
                    ),
                    (
                        "another listing's token for the same position",
                        page_token(
                            &token_key,
                            TAGS.iter()
                                .find(|other| **other != tag)
                                .expect("another listing's tag"),
                            &key,
                        ),
                    ),
                ];
                for (case, token) in unissued {
                    if token == issued {
                        continue;
                    }
                    assert_eq!(
                        resume_at(&token_key, tag, Some(&token))
                            .map(|_| String::new())
                            .map_err(|error| error.message.unwrap_or_default()),
                        Err(refusal.clone().unwrap_or_default()),
                        "case {tag} {key:?}: {case} ({token:?}) is refused with the one \
                         sentence, got {:?}",
                        resume_at(&token_key, tag, Some(&token)).map_err(|error| error.message)
                    );
                }
            }
        }
    }
}
