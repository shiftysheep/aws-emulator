// SPDX-License-Identifier: CC0-1.0

//! What a list operation does with a `nextToken` it never issued, driven end to end over
//! the wire.
//!
//! RULE: a `nextToken` names a page only when it is a token THIS service issued, character
//! for character. Every other value — a free-form string, an issued token with a character
//! changed, one truncated or extended — names no page at all, so the call is refused 400
//! `ValidationException` with the `ValidationExceptionReason` the model carries for a
//! pagination token (`InvalidToken`) and the ONE sentence ARC words that class with, which
//! is fixed text in full: neither the offending token nor the member it arrived in appears
//! in it.
//!
//! The rule is the SERVICE's, not one operation's — both operations that page read their
//! token through one helper, over the one minting this workspace shares
//! (`service_common::page_tokens`) — so every row runs against each of them, and the rows
//! differ along HOW the value fails to be a token this service issued: its bytes are not a
//! token's at all, or they are an issued token's with one character of the authenticator,
//! of the cursor or of the encoding altered, at the front, in the middle and at the end.
//!
//! The other half of the rule is pinned beside it: a token this service DID issue is served
//! the page it names, so what is refused is the value's not having been issued rather than
//! the presence of a token.

use serde_json::Value;

use service_com_amazonaws_arczonalshift_percdataplane::state::{
    INVALID_NEXT_TOKEN_MESSAGE, INVALID_NEXT_TOKEN_REASON,
};
use smithy_server_runtime::MultiServiceRouter;

use super::zonal_shift_lifecycle::{call, emulator, encoded, error_code, seeded, start_body};

/// The two operations of this service that page, as `(what it lists, its path)`.
const PAGED_OPERATIONS: [(&str, &str); 2] = [
    ("ListZonalShifts", "/zonalshifts"),
    ("ListManagedResources", "/managedresources"),
];

/// One page of `path`, asked for with `max_results` items and the token given.
async fn page(
    router: &MultiServiceRouter,
    path: &str,
    max_results: u32,
    token: Option<&str>,
) -> (u16, Value) {
    let mut query = format!("?maxResults={max_results}");
    if let Some(token) = token {
        query.push_str(&format!("&nextToken={}", encoded(token)));
    }
    call(router, "GET", &format!("{path}{query}"), "").await
}

/// A base64 character that is NOT `character`, so replacing one with it changes the token.
fn another_base64_character(character: char) -> char {
    if character == 'A' {
        'B'
    } else {
        'A'
    }
}

/// `token` with the character at `index` replaced by another of the base64 alphabet: an
/// issued token a caller altered in exactly one place.
fn with_one_character_changed(token: &str, index: usize) -> String {
    token
        .chars()
        .enumerate()
        .map(|(position, character)| {
            if position == index {
                another_base64_character(character)
            } else {
                character
            }
        })
        .collect()
}

/// Every value this suite asserts is refused, built from `issued` — a token this service
/// really handed out — so the rows that alter one cover a token that would otherwise work.
///
/// The indices walk the token: its first character (where the authenticator this store's
/// key puts over the cursor begins), one in the middle and its last.
fn unissued_tokens(issued: &str) -> Vec<(String, String)> {
    let middle = issued.chars().count() / 2;
    let last = issued.chars().count().saturating_sub(1);
    let mut rows = vec![
        (
            "a free-form string".to_string(),
            "sim2real-never-issued-page-token".to_string(),
        ),
        ("the empty value".to_string(), String::new()),
        (
            "base64 of a cursor another store authenticated".to_string(),
            ::aws_smithy_types::base64::encode(
                service_common::page_tokens::PageTokenKey::new().mint("some-key"),
            ),
        ),
        (
            "base64 of a cursor carrying no authenticator at all".to_string(),
            ::aws_smithy_types::base64::encode("some-key"),
        ),
        (
            "an issued token with its first character changed".to_string(),
            with_one_character_changed(issued, 0),
        ),
        (
            "an issued token with a middle character changed".to_string(),
            with_one_character_changed(issued, middle),
        ),
        (
            "an issued token with its last character changed".to_string(),
            with_one_character_changed(issued, last),
        ),
        (
            "an issued token with a character appended".to_string(),
            format!("{issued}A"),
        ),
    ];
    // A truncated token, which is an issued one that stops early.
    let shortened: String = issued.chars().take(last).collect();
    rows.push(("an issued token truncated".to_string(), shortened));
    rows
}

/// A token `ListZonalShifts` really issued: two shifts are started — one per resource,
/// since a resource holds one customer-initiated shift — and the first page asked for one
/// item, so a second is waiting and a token names where it resumes.
async fn issued_zonal_shift_token(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
) -> String {
    for (resource, zones) in seeded(engine).into_iter().take(2) {
        let (status, started) = call(
            router,
            "POST",
            "/zonalshifts",
            &start_body(&resource, &zones[0], "30m", "a shift to page over"),
        )
        .await;
        assert_eq!(
            status, 201,
            "setup: a shift for {resource} must start, got {status} {started}"
        );
    }
    let (status, body) = page(router, "/zonalshifts", 1, None).await;
    assert_eq!(status, 200, "setup: the first page must be served, got {body}");
    body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: a second shift is waiting, so a token is issued: {body}"))
        .to_string()
}

/// A token `ListManagedResources` really issued: the store seeds more than one managed
/// resource, so a page of one leaves a second waiting.
async fn issued_managed_resource_token(router: &MultiServiceRouter) -> String {
    let (status, body) = page(router, "/managedresources", 1, None).await;
    assert_eq!(status, 200, "setup: the first page must be served, got {body}");
    body["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup: more than one resource is seeded, so a token is issued: {body}")
        })
        .to_string()
}

#[tokio::test]
async fn an_unissued_next_token_is_refused_with_arcs_one_sentence() {
    let (router, engine) = emulator();
    let issued_for = [
        issued_zonal_shift_token(&router, &engine).await,
        issued_managed_resource_token(&router).await,
    ];

    for ((operation, path), issued) in PAGED_OPERATIONS.into_iter().zip(issued_for.iter()) {
        for (how, token) in unissued_tokens(issued) {
            let case = format!("{operation}: {how}");
            let (status, body) = page(&router, path, 1, Some(&token)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {body}"
            );
            assert_eq!(
                body["reason"].as_str(),
                Some(INVALID_NEXT_TOKEN_REASON),
                "case {case:?}: expected reason {INVALID_NEXT_TOKEN_REASON:?}, got {body}"
            );
            let message = body["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, INVALID_NEXT_TOKEN_MESSAGE,
                "case {case:?}: expected {INVALID_NEXT_TOKEN_MESSAGE:?}, got {message:?}"
            );
            // The sentence is fixed text in full: it carries nothing of the request.
            assert!(
                token.is_empty() || !message.contains(&token),
                "case {case:?}: the refusal states nothing of the token, got {message:?}"
            );
            assert!(
                !message.contains('\'') && !message.contains("nextToken"),
                "case {case:?}: the refusal quotes no value and names no member, got \
                 {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_this_service_issued_is_served_the_page_it_names() {
    // The other side of the rule: what is refused above is the value's not having been
    // issued, so each operation's own issued token serves the page it names.
    let (router, engine) = emulator();
    let issued_for = [
        issued_zonal_shift_token(&router, &engine).await,
        issued_managed_resource_token(&router).await,
    ];

    for ((operation, path), issued) in PAGED_OPERATIONS.into_iter().zip(issued_for.iter()) {
        let case = format!("{operation}: the token it issued");
        let (status, body) = page(&router, path, 1, Some(issued)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an issued token names a page, got {status} {body}"
        );
        let items = body["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: the page it names holds the item that was waiting, got {body}"
        );
    }
}
