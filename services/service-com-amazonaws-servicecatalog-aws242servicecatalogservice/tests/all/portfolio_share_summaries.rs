// SPDX-License-Identifier: CC0-1.0

//! What `DescribePortfolioShares` SUMMARIZES: one stored portfolio's own shares.
//!
//! The rule under test: `DescribePortfolioShares` reports a summary of each share stored
//! for the portfolio the request names whose kind is the `DescribePortfolioShareType` the
//! request filters on, each summary carrying the recipient the share is addressed to, the
//! sharing flags the offer was made with and whether the recipient imported it, paged like
//! every other paged read of this service.
//!
//! Every row is one share in a different state — a different recipient, different sharing
//! flags, accepted or still outstanding — so the suite spans the class rather than the one
//! shape of request a client happens to send.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::harness::{call, create_portfolio, emulator, error_code, message, ACCOUNT_ID};

/// The `DescribePortfolioShareType` values the model declares
/// (`smithy_query query="shape" shape="DescribePortfolioShareType"`): `ACCOUNT`,
/// `ORGANIZATION`, `ORGANIZATIONAL_UNIT` and `ORGANIZATION_MEMBER_ACCOUNT`.
const DESCRIBE_SHARE_TYPES: [&str; 4] = [
    "ACCOUNT",
    "ORGANIZATION",
    "ORGANIZATIONAL_UNIT",
    "ORGANIZATION_MEMBER_ACCOUNT",
];

/// The type an account-to-account share is summarized under: "ACCOUNT - Represents an
/// external account to account share"
/// (`smithy_query query="doc" shape="DescribePortfolioSharesInput" member="Type"`).
const ACCOUNT_SHARE_TYPE: &str = "ACCOUNT";

/// Offer `portfolio_id` to `account_id`, with the sharing flags a row names.
async fn share_portfolio(
    router: &smithy_server_runtime::MultiServiceRouter,
    portfolio_id: &str,
    account_id: &str,
    share_tag_options: bool,
    share_principals: bool,
) -> (u16, Value) {
    call(
        router,
        "CreatePortfolioShare",
        &json!({
            "PortfolioId": portfolio_id,
            "AccountId": account_id,
            "ShareTagOptions": share_tag_options,
            "SharePrincipals": share_principals,
        }),
    )
    .await
}

/// One request for the summaries of `portfolio_id`'s shares of kind `share_type`.
async fn describe_shares(
    router: &smithy_server_runtime::MultiServiceRouter,
    portfolio_id: &str,
    share_type: &str,
    page_size: Option<u32>,
    page_token: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({"PortfolioId": portfolio_id, "Type": share_type});
    if let Some(page_size) = page_size {
        request["PageSize"] = json!(page_size);
    }
    if let Some(token) = page_token {
        request["PageToken"] = json!(token);
    }
    call(router, "DescribePortfolioShares", &request).await
}

/// Every summary of `portfolio_id`'s shares of kind `share_type`, read over every page and
/// keyed by the recipient each one names.
async fn share_summaries(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    portfolio_id: &str,
    share_type: &str,
    page_size: Option<u32>,
) -> BTreeMap<String, Value> {
    let mut summaries = BTreeMap::new();
    let mut page_token: Option<String> = None;
    loop {
        let (status, body) =
            describe_shares(router, portfolio_id, share_type, page_size, page_token.as_deref())
                .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the share summaries, got {status} with {body}"
        );
        let page = body["PortfolioShareDetails"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no PortfolioShareDetails in {body}"));
        for detail in page {
            let principal = detail["PrincipalId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a summary has no PrincipalId: {detail}"))
                .to_string();
            assert!(
                summaries.insert(principal.clone(), detail.clone()).is_none(),
                "case {case:?}: {principal} is summarized twice over the pages, got {body}"
            );
        }
        match body["NextPageToken"].as_str() {
            Some(token) => page_token = Some(token.to_string()),
            None => break,
        }
        assert!(
            summaries.len() <= 50,
            "case {case:?}: the cursor must terminate, got {summaries:?}"
        );
    }
    summaries
}

/// RULE: each stored share of the named portfolio is summarized from what the share IS —
/// the recipient it is addressed to, the sharing flags the offer carries, and whether the
/// recipient imported it.
#[tokio::test]
async fn every_stored_share_is_summarized_from_the_stored_offer() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "shared catalog", "acme", &[], "tok-sum").await;

    // Rows differ along the recipient, the two sharing flags the offer was made with, and
    // whether that recipient accepted it (only this emulator's own account can, since that
    // is the account every request it serves speaks for).
    let rows: [(&str, &str, bool, bool, bool); 5] = [
        ("outstanding, neither flag", "111111111111", false, false, false),
        ("outstanding, TagOptions shared", "222222222222", true, false, false),
        ("outstanding, principals shared", "333333333333", false, true, false),
        ("outstanding, both flags", "444444444444", true, true, false),
        ("accepted by this account", ACCOUNT_ID, false, false, true),
    ];

    for (case, recipient, share_tag_options, share_principals, accept) in rows {
        let (status, body) = share_portfolio(
            &router,
            &portfolio_id,
            recipient,
            share_tag_options,
            share_principals,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the share to be made, got {status} with {body}"
        );
        if accept {
            let (status, body) =
                call(&router, "AcceptPortfolioShare", &json!({"PortfolioId": portfolio_id})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the share to be accepted, got {status} with {body}"
            );
        }
    }

    let summaries = share_summaries(
        &router,
        "every share state",
        &portfolio_id,
        ACCOUNT_SHARE_TYPE,
        None,
    )
    .await;
    assert_eq!(
        summaries.len(),
        rows.len(),
        "every stored share is summarized exactly once, got {summaries:?}"
    );
    for (case, recipient, share_tag_options, share_principals, accepted) in rows {
        let summary = summaries
            .get(recipient)
            .unwrap_or_else(|| panic!("case {case:?}: no summary for {recipient}: {summaries:?}"));
        assert_eq!(
            summary["Type"].as_str(),
            Some(ACCOUNT_SHARE_TYPE),
            "case {case:?}: an account-to-account share is summarized under {ACCOUNT_SHARE_TYPE}, \
             got {summary}"
        );
        assert_eq!(
            summary["ShareTagOptions"].as_bool(),
            Some(share_tag_options),
            "case {case:?}: expected ShareTagOptions {share_tag_options}, got {summary}"
        );
        assert_eq!(
            summary["SharePrincipals"].as_bool(),
            Some(share_principals),
            "case {case:?}: expected SharePrincipals {share_principals}, got {summary}"
        );
        assert_eq!(
            summary["Accepted"].as_bool(),
            Some(accepted),
            "case {case:?}: expected Accepted {accepted}, got {summary}"
        );
    }

    // A portfolio nothing was ever shared with summarizes nothing, under every declared
    // type: an empty set of shares, not a refusal.
    let unshared = create_portfolio(&router, "private catalog", "acme", &[], "tok-private").await;
    for share_type in DESCRIBE_SHARE_TYPES {
        let case = format!("an unshared portfolio under {share_type}");
        let summaries = share_summaries(&router, &case, &unshared, share_type, None).await;
        assert!(
            summaries.is_empty(),
            "case {case:?}: a portfolio with no shares summarizes none, got {summaries:?}"
        );
    }
}

/// RULE: `Type` filters by what the STORED share is. Every share this emulator can store is
/// addressed to one recipient account by account-to-account sharing, so the three
/// organization-addressed types summarize none of them, and a value the enum does not
/// declare is a bad parameter.
#[tokio::test]
async fn the_requested_type_filters_by_the_kind_each_stored_share_is() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "typed shares", "acme", &[], "tok-type").await;
    let recipient = "555555555555";
    let (status, body) = share_portfolio(&router, &portfolio_id, recipient, true, true).await;
    assert_eq!(
        status, 200,
        "expected the share to be made, got {status} with {body}"
    );

    // Rows: every declared `DescribePortfolioShareType`, including the two this issue did
    // not cite.
    for share_type in DESCRIBE_SHARE_TYPES {
        let case = format!("the {share_type} type");
        let summaries = share_summaries(&router, &case, &portfolio_id, share_type, None).await;
        let reported: BTreeSet<String> = summaries.keys().cloned().collect();
        let expected: BTreeSet<String> = if share_type == ACCOUNT_SHARE_TYPE {
            [recipient.to_string()].into_iter().collect()
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?} summarized, got {reported:?}"
        );
    }

    // Rows: values outside the declared enum, which name no kind of share and are refused
    // against the modelled value set before the handler runs.
    for bad_type in ["account", "ORGANIZATION_UNIT", "IMPORTED", ""] {
        let case = format!("the type {bad_type:?}");
        let (status, body) = describe_shares(&router, &portfolio_id, bad_type, None, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a type the enum does not declare is refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: unexpected error in {body}"
        );
    }
}

/// RULE: a portfolio nothing stored carries has no shares to summarize — it is the modelled
/// not-found naming the portfolio the request addressed, and reading the summaries changes
/// nothing a later caller sees.
#[tokio::test]
async fn summarizing_the_shares_of_a_portfolio_nothing_stored_carries_is_refused() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "read twice", "acme", &[], "tok-read").await;
    let (status, body) = share_portfolio(&router, &portfolio_id, ACCOUNT_ID, false, false).await;
    assert_eq!(
        status, 200,
        "expected the share to be made, got {status} with {body}"
    );

    // Rows differ along the shape of the id nothing stored carries.
    for unknown in ["port-aaaaaaaaaaaaa", "port-1", "not-a-portfolio-id"] {
        let case = format!("the id {unknown:?}");
        let (status, body) = describe_shares(&router, unknown, ACCOUNT_SHARE_TYPE, None, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled not-found, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: unexpected error in {body}"
        );
        assert_eq!(
            message(&body),
            format!("Portfolio {unknown} not found."),
            "case {case:?}: the refusal names the portfolio the request addressed, got {body}"
        );
    }

    // The read reports the same thing however often it is asked, and the offer it reports
    // is still outstanding afterwards: nothing about the share moved because it was read.
    let first = share_summaries(&router, "first read", &portfolio_id, ACCOUNT_SHARE_TYPE, None)
        .await;
    let second = share_summaries(&router, "second read", &portfolio_id, ACCOUNT_SHARE_TYPE, None)
        .await;
    assert_eq!(
        first, second,
        "a read reports the same summaries: expected {first:?}, got {second:?}"
    );
    let (status, listed) = call(&router, "ListAcceptedPortfolioShares", &json!({})).await;
    assert_eq!(
        status, 200,
        "expected the accepted shares, got {status} with {listed}"
    );
    assert_eq!(
        listed["PortfolioDetails"].as_array().map(Vec::len),
        Some(0),
        "reading the summaries accepts nothing, got {listed}"
    );
}

/// RULE: the summaries are paged like every other paged read of this service — each page
/// holds at most `PageSize` records, the token resumes where the page stopped, the last page
/// carries none, and a token this service did not mint is a bad parameter.
#[tokio::test]
async fn the_share_summaries_are_paged_by_the_requested_page_size() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "many shares", "acme", &[], "tok-page").await;
    let mut recipients = BTreeSet::new();
    for seed in 1..=5 {
        let recipient = format!("{seed}{seed}{seed}{seed}{seed}{seed}{seed}{seed}{seed}{seed}{seed}{seed}");
        let (status, body) =
            share_portfolio(&router, &portfolio_id, &recipient, false, false).await;
        assert_eq!(
            status, 200,
            "recipient {recipient}: expected the share to be made, got {status} with {body}"
        );
        recipients.insert(recipient);
    }

    // Rows: a page size smaller than the set, one that is exactly it, one larger, and the
    // bounds of the page this service serves — 0 asks for no caller-imposed bound, and 20
    // is the largest page any paginated read of this service answers.
    for page_size in [None, Some(0), Some(1), Some(2), Some(5), Some(6), Some(20)] {
        let case = format!("PageSize {page_size:?}");
        let summaries =
            share_summaries(&router, &case, &portfolio_id, ACCOUNT_SHARE_TYPE, page_size).await;
        let walked: BTreeSet<String> = summaries.keys().cloned().collect();
        assert_eq!(
            walked, recipients,
            "case {case:?}: every share is summarized exactly once over the pages, got {walked:?}"
        );
    }

    // One page of 2 of the 5 stops with a cursor; the request that resumes at it answers
    // the records the first page did not.
    let (status, first) =
        describe_shares(&router, &portfolio_id, ACCOUNT_SHARE_TYPE, Some(2), None).await;
    assert_eq!(
        status, 200,
        "expected the first page, got {status} with {first}"
    );
    assert_eq!(
        first["PortfolioShareDetails"].as_array().map(Vec::len),
        Some(2),
        "a PageSize of 2 bounds the page at 2, got {first}"
    );
    let token = first["NextPageToken"]
        .as_str()
        .unwrap_or_else(|| panic!("5 shares do not fit one page of 2: {first}"))
        .to_string();
    let (status, second) = describe_shares(
        &router,
        &portfolio_id,
        ACCOUNT_SHARE_TYPE,
        Some(3),
        Some(&token),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the resumed page, got {status} with {second}"
    );
    assert_eq!(
        second["PortfolioShareDetails"].as_array().map(Vec::len),
        Some(3),
        "the resumed page answers the 3 records the first did not, got {second}"
    );
    assert!(
        second["NextPageToken"].is_null(),
        "the last page carries no cursor, got {second}"
    );

    // Rows: values no page token of this service decodes to a key, and the empty token that
    // asks for the first page.
    let rows: [(&str, &str, bool); 5] = [
        ("the empty token", "", true),
        ("a token that is not hex", "not-a-token", false),
        ("hex of a value no recipient can be", "2a2a2a", false),
        ("an odd number of hex digits", "abc", false),
        ("hex of a key no map of this service holds", "6e6f742d6d696e652f", false),
    ];
    for (case, token, served) in rows {
        let (status, body) = describe_shares(
            &router,
            &portfolio_id,
            ACCOUNT_SHARE_TYPE,
            None,
            Some(token),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the first page, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: a token this service did not mint is refused, got {status} \
             with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: unexpected error in {body}"
        );
    }

    // `PageSize` past the modelled `0..100` range is refused before the handler.
    let (status, body) =
        describe_shares(&router, &portfolio_id, ACCOUNT_SHARE_TYPE, Some(101), None).await;
    assert_eq!(
        status, 400,
        "a PageSize past the modelled bound is refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "a PageSize past the modelled bound is a validation refusal, got {body}"
    );
}
