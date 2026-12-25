// SPDX-License-Identifier: CC0-1.0

//! `ListAPIKeys`' continuation marker, end to end over the wire.
//!
//! A `NextMarker` is handed out BY a listing — "if the number of objects that are
//! still available for retrieval exceeds the limit, WAF returns a NextMarker value
//! in the response. To retrieve the next batch of objects, provide the marker from
//! the prior call in your next request" (`ListAPIKeysRequest$NextMarker`) — so the
//! RULE these suites assert is: a listing resumes ONLY from a marker this service
//! issued, and a value it never issued names no position at all and earns the
//! modelled `WAFInvalidParameterException` (HTTP 400, `Reason` that the parameter's
//! formatting is not valid, `Parameter` echoing the rejected marker and a `message`
//! composed from those) rather than a first page the caller never asked for.
//!
//! Each suite drives that over a TABLE spanning the class rather than one request:
//! the refused rows differ in the FORM of the rejected marker (an opaque base64-ish
//! token, a short decimal, a cursor one digit too narrow and one too wide, a cursor
//! of the right width carrying something other than digits, a key value, a position
//! past every cursor issued), and the accepted rows are every marker a walk of the
//! listing was actually handed, in both scopes and at several page sizes, including
//! one handed out for a key that has since been deleted.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{SCOPE_CLOUDFRONT, SCOPE_REGIONAL};

use crate::web_acl_lifecycle::Waf;

/// The operation under test, named once.
const OPERATION: &str = "ListAPIKeys";

/// `WAFInvalidParameterException`'s `Reason` for a parameter WAF cannot read in the
/// form that parameter has to take, as recorded from WAF. Spelled out here
/// independently of the service's own constant, so this suite pins the text and not
/// merely its reuse.
const FORMAT_NOT_VALID: &str = "The parameter contains formatting that is not valid.";

/// The longest `NextMarker` the model allows
/// (`smithy_query(query="operation",operation="ListAPIKeys")` → `length 1..256`,
/// `pattern \S`), which is the width a row of the table stays inside so the HANDLER is
/// what refuses it rather than the member's own constraint.
const MAX_MARKER_LENGTH: usize = 256;

/// Mint `count` API keys in `scope` through `CreateAPIKey`, each over its own token
/// domain set so each mint answers a key of its own, and answer the key values in
/// the order they were minted.
async fn mint_keys(waf: &Waf, scope: &str, count: usize) -> Vec<String> {
    let mut minted = Vec::new();
    for index in 0..count {
        let domain = format!("key-{index}.example.com");
        let created = waf
            .ok(
                "CreateAPIKey",
                json!({ "Scope": scope, "TokenDomains": [domain] }),
            )
            .await;
        minted.push(
            created["APIKey"]
                .as_str()
                .unwrap_or_else(|| panic!("CreateAPIKey must answer a key, got {created}"))
                .to_string(),
        );
    }
    minted
}

/// One `ListAPIKeys` call for `scope`, with the `Limit` and `NextMarker` the page
/// asks for.
fn page_request(scope: &str, limit: Option<i64>, marker: Option<&str>) -> Value {
    let mut request = json!({ "Scope": scope });
    if let Some(limit) = limit {
        request["Limit"] = json!(limit);
    }
    if let Some(marker) = marker {
        request["NextMarker"] = json!(marker);
    }
    request
}

/// The key values a page reports, in the order it reported them.
fn reported_keys(page: &Value) -> Vec<String> {
    page["APIKeySummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| summary["APIKey"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Every marker a walk of `scope`'s listing at `limit` keys a page is handed, in the
/// order it was handed them.
async fn markers_handed_out(waf: &Waf, scope: &str, limit: i64, keys: usize) -> Vec<String> {
    let mut handed = Vec::new();
    let mut marker: Option<String> = None;
    // One page per key plus the empty page that ends the loop is the most a caller
    // can need; running past that is a paginator that never ends.
    for _ in 0..=keys + 1 {
        let page = waf
            .ok(OPERATION, page_request(scope, Some(limit), marker.as_deref()))
            .await;
        match page["NextMarker"].as_str() {
            Some(next) => {
                handed.push(next.to_string());
                marker = Some(next.to_string());
            }
            None => return handed,
        }
    }
    panic!("the walk of {scope} at {limit} a page did not end");
}

/// A marker this service never issued is refused as the parameter it is: 400
/// `WAFInvalidParameterException` carrying the format `Reason`, the rejected marker
/// as `Parameter`, the composed `message` and no page at all — in both scopes,
/// whether or not the scope holds keys.
#[tokio::test]
async fn a_marker_this_service_never_issued_is_refused() {
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        let waf = Waf::new();
        let minted = mint_keys(&waf, scope, 3).await;

        // Every row satisfies `NextMarker`'s own modelled constraints
        // (`smithy_query(query="operation",operation="ListAPIKeys")` → `length
        // 1..256`, pattern `\S`), so the handler is what refuses each of them: an
        // opaque token of the kind another service's paginator carries, a bare
        // decimal, a cursor one digit too narrow and one too wide, a cursor of the
        // right width carrying something other than digits, as much of a key value as the
        // marker's own length admits, and a position no cursor was ever issued at.
        let refused: Vec<(&str, String)> = vec![
            ("an opaque base64-ish token", "bm90LWEtcmVhbC1tYXJrZXI".to_string()),
            ("a bare decimal position", "1".to_string()),
            ("a cursor one digit too narrow", "0000000000000000001".to_string()),
            ("a cursor one digit too wide", "000000000000000000001".to_string()),
            ("a cursor of the right width with a letter in it", "0000000000000000000a".to_string()),
            ("a cursor of the right width with a sign in it", "-0000000000000000001".to_string()),
            (
                "the leading characters of a key value",
                minted[0].chars().take(MAX_MARKER_LENGTH).collect(),
            ),
            ("a position no cursor was issued at", "00000000000000009999".to_string()),
            ("the position before the first key", "00000000000000000000".to_string()),
            ("the longest marker the model allows", "m".repeat(MAX_MARKER_LENGTH)),
        ];

        for (case, marker) in refused {
            let case = format!("{scope}: {case}");
            let (status, body) = waf
                .call(OPERATION, page_request(scope, None, Some(&marker)))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: a marker this service never issued must be refused, \
                 got status {status} and body {body}"
            );
            assert!(
                body["__type"]
                    .as_str()
                    .unwrap_or_default()
                    .ends_with("WAFInvalidParameterException"),
                "case {case:?}: expected WAFInvalidParameterException, got {body}"
            );
            assert_eq!(
                body["Reason"].as_str(),
                Some(FORMAT_NOT_VALID),
                "case {case:?}: expected the format reason, got {body}"
            );
            assert_eq!(
                body["Parameter"].as_str(),
                Some(marker.as_str()),
                "case {case:?}: Parameter must echo the rejected marker, got {body}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(
                    format!("Error reason: {FORMAT_NOT_VALID}, field: null, parameter: {marker}")
                        .as_str()
                ),
                "case {case:?}: the message must be composed from the refusal's own \
                 members, got {body}"
            );
            assert!(
                body["Field"].is_null(),
                "case {case:?}: no ParameterExceptionField names a pagination marker, \
                 got {body}"
            );
            assert!(
                body["APIKeySummaries"].is_null() && body["ApplicationIntegrationURL"].is_null(),
                "case {case:?}: a refusal must carry no page, got {body}"
            );
        }

        // The refusals changed nothing: the whole listing still reports every minted
        // key, in the order they were minted.
        let whole = waf.ok(OPERATION, page_request(scope, None, None)).await;
        assert_eq!(
            reported_keys(&whole),
            minted,
            "case {scope:?}: a refused marker must leave the listing alone, got {whole}"
        );
    }
}

/// Every marker the service HANDS OUT is accepted and resumes the listing after the
/// summary it names: a walk at every page size enumerates each key exactly once, in
/// creation order, and ends on the page that carries no marker.
#[tokio::test]
async fn every_marker_the_service_hands_out_resumes_the_listing() {
    const KEYS: usize = 4;
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        let waf = Waf::new();
        let minted = mint_keys(&waf, scope, KEYS).await;

        for limit in 1..=KEYS as i64 {
            let case = format!("{scope} at {limit} a page");
            let handed = markers_handed_out(&waf, scope, limit, KEYS).await;
            assert!(
                !handed.is_empty(),
                "case {case:?}: a non-empty listing must hand back a marker"
            );

            // Each marker, replayed on its own, resumes exactly the keys that follow
            // the summary it names.
            let mut seen = 0_usize;
            for marker in &handed {
                let page = waf
                    .ok(OPERATION, page_request(scope, None, Some(marker)))
                    .await;
                seen += usize::try_from(limit).unwrap_or(KEYS);
                let expected: Vec<String> = minted.iter().skip(seen.min(KEYS)).cloned().collect();
                assert_eq!(
                    reported_keys(&page),
                    expected,
                    "case {case:?}: the marker {marker:?} must resume after the \
                     summary it names, got {page}"
                );
            }
        }
    }
}

/// A marker stays valid across a DELETE of the key it names: the creation sequence a
/// cursor is rendered from is never rewound, so a client paging across a delete
/// resumes after that position instead of being refused.
#[tokio::test]
async fn a_marker_outlives_the_key_it_names() {
    let waf = Waf::new();
    let minted = mint_keys(&waf, SCOPE_REGIONAL, 3).await;

    let first_page = waf
        .ok(OPERATION, page_request(SCOPE_REGIONAL, Some(1), None))
        .await;
    let marker = first_page["NextMarker"]
        .as_str()
        .expect("a non-empty page carries a marker")
        .to_string();

    waf.ok(
        "DeleteAPIKey",
        json!({ "Scope": SCOPE_REGIONAL, "APIKey": &minted[0] }),
    )
    .await;

    let resumed = waf
        .ok(
            OPERATION,
            page_request(SCOPE_REGIONAL, None, Some(&marker)),
        )
        .await;
    assert_eq!(
        reported_keys(&resumed),
        minted[1..].to_vec(),
        "case {:?}: a marker issued for a deleted key must still resume after its \
         position, got {resumed}",
        "a marker across a delete"
    );
}
