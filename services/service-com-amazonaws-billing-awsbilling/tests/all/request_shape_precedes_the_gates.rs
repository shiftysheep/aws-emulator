// SPDX-License-Identifier: CC0-1.0

//! What this service decides about a request BEFORE it decides anything about
//! the caller or about what the store holds.
//!
//! One rule, driven through the three places this crate took it in the wrong
//! order or worded it its own way: a request that does not satisfy the contract
//! of the operation it was sent to is refused as invalid — `ValidationException`
//! (HTTP 400) — ahead of every gate that asks who is calling or whether the
//! addressed resource exists, and in the wording the service states for that
//! refusal class, the same wording whichever operation answered.
//!
//! - `CreateBillingView` requires an idempotency token, so a request carrying
//!   none is refused for the missing field whatever the caller's standing in an
//!   organization is, and stores nothing.
//! - Every paginated read refuses a `nextToken` it cannot resume from with ONE
//!   sentence, carried by the envelope and by the `fieldList` entry alike, under
//!   the `reason` a refusal of one request member carries.
//! - `UntagResource` acts on the tag keys the request names, so a request that
//!   names none is refused before the `resourceArn` is resolved — whether it
//!   names a view the store holds, a view AWS manages, nothing at all, or
//!   another account's resource.
//!
//! The rows of each table differ along what the rule generalises over: the
//! caller's standing and the rest of the request's members for the create, which
//! read answers and how the token fails for the page walks, and what the ARN
//! resolves to for the removal.

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    PAGE_TOKEN_MEMBER, PAGE_TOKEN_REFUSAL, VALIDATION_REASON_FIELD,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{
    call, call_with_headers, emulator_with_engine, error_code, plant_source_views,
    set_organization_management_account, standalone_emulator_with_engine, ACCOUNT_ID, PRIMARY_ARN,
};

/// The modeled refusal of a request this service will not accept: HTTP 400 and
/// the shape every operation of this service declares for it.
const REFUSED: (u16, &str) = (400, "ValidationException");

/// The sentence `CreateBillingView` refuses a request carrying no idempotency
/// token with — the fixed text and the member it names.
const MISSING_CLIENT_TOKEN: &str = "Missing required field clientToken";

/// The sentence `UntagResource` refuses a removal naming no tag key with.
const EMPTY_TAG_KEYS: &str = "List of tag keys can't be empty";

/// The content type a request this service REFUSED is answered in: the version
/// the model declares (`awsJson1_0`), which the request-validation layer in
/// front of every operation answers in.
const REFUSAL_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// Two further billing views of the caller's account, so the view walk has more
/// than one entry and a page of one leaves another behind.
const EXTRA_VIEWS: [&str; 2] = [
    "arn:aws:billing::000000000000:billingview/alpha-request-shape",
    "arn:aws:billing::000000000000:billingview/zeta-request-shape",
];

/// An account that is not the one these requests authenticate as.
const OTHER_ACCOUNT: &str = "111111111111";

/// The `message` an error body carries.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Every billing-view ARN `ListBillingViews` reports, so a test can show that a
/// refused create stored nothing.
async fn listed_views(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "ListBillingViews", &json!({})).await;
    assert_eq!(
        status, 200,
        "reading the views back must succeed, got {status} {body:?}"
    );
    body.get("billingViews")
        .and_then(Value::as_array)
        .map(|views| {
            views
                .iter()
                .map(|view| {
                    view.get("arn")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One `CreateBillingView` request that carries NO `clientToken`, differing in
/// every other member the operation takes — source:
/// `smithy_query(query="operation", operation="CreateBillingView")`.
fn tokenless_creates() -> Vec<(&'static str, Value)> {
    vec![
        (
            "only the required members",
            json!({ "name": "no-token-minimal", "sourceViews": [PRIMARY_ARN] }),
        ),
        (
            "a description as well",
            json!({
                "name": "no-token-described",
                "description": "a view the service must not mint",
                "sourceViews": [PRIMARY_ARN],
            }),
        ),
        (
            "several source views",
            json!({
                "name": "no-token-many-sources",
                "sourceViews": [PRIMARY_ARN, EXTRA_VIEWS[0], EXTRA_VIEWS[1]],
            }),
        ),
        (
            "resource tags as well",
            json!({
                "name": "no-token-tagged",
                "sourceViews": [PRIMARY_ARN],
                "resourceTags": [{ "key": "owner", "value": "billing" }],
            }),
        ),
        (
            "a data filter expression as well",
            json!({
                "name": "no-token-filtered",
                "sourceViews": [PRIMARY_ARN],
                "dataFilterExpression": {
                    "dimensions": { "key": "LINKED_ACCOUNT", "values": [ACCOUNT_ID] },
                },
            }),
        ),
        (
            "a source view that resolves to no view of this plane",
            json!({
                "name": "no-token-absent-source",
                "sourceViews": ["arn:aws:billing::000000000000:billingview/not-a-view"],
            }),
        ),
        (
            "a resourceTags list naming one key twice",
            json!({
                "name": "no-token-duplicate-tag-key",
                "sourceViews": [PRIMARY_ARN],
                "resourceTags": [
                    { "key": "owner", "value": "billing" },
                    { "key": "owner", "value": "finance" },
                ],
            }),
        ),
    ]
}

/// A create carrying no `clientToken` is refused for the missing field — before
/// the management-account gate, so the refusal is the same whichever standing
/// the caller has in an organization, and before anything is stored.
#[tokio::test]
async fn a_create_without_an_idempotency_token_is_refused_before_the_organization_gate() {
    // Every standing the gate distinguishes: the caller manages no organization
    // at all (how a fresh emulator stands up), another account manages the one
    // it is in, and the caller manages it — the only standing that reaches the
    // create at all.
    for standing in [None, Some(OTHER_ACCOUNT), Some(ACCOUNT_ID)] {
        let (router, engine) = standalone_emulator_with_engine();
        set_organization_management_account(&engine, standing);
        plant_source_views(
            &engine,
            &EXTRA_VIEWS.iter().map(|arn| arn.to_string()).collect::<Vec<_>>(),
        );
        let before = listed_views(&router).await;

        for (case, body) in tokenless_creates() {
            let case = format!("{case} (organization managed by {standing:?})");
            let (status, refused) = call(&router, "CreateBillingView", &body).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                REFUSED,
                "case {case:?}: expected {REFUSED:?}, got {status} {refused:?}"
            );
            assert_eq!(
                message(&refused),
                MISSING_CLIENT_TOKEN,
                "case {case:?}: expected the missing-field refusal, got {refused:?}"
            );
            assert_eq!(
                listed_views(&router).await,
                before,
                "case {case:?}: a refused create must mint no view"
            );
        }

        // The gate itself still answers the request it is about: a caller that
        // sends the token and does not manage the organization is refused for
        // THAT, which is what makes the order above observable.
        let (status, answered) = call(
            &router,
            "CreateBillingView",
            &json!({
                "name": "with-a-token",
                "sourceViews": [PRIMARY_ARN],
                "clientToken": "with-a-token",
            }),
        )
        .await;
        let manages = standing == Some(ACCOUNT_ID);
        assert_eq!(
            status == 200,
            manages,
            "a create carrying a token is served exactly when the caller manages the \
             organization (managed by {standing:?}), got {status} {answered:?}"
        );
        assert_ne!(
            message(&answered),
            MISSING_CLIENT_TOKEN,
            "a create carrying a token is never refused for a missing one, got {answered:?}"
        );
    }
}

/// A create whose idempotency token travels in the HEADER the member is bound
/// to rather than in the body is served: `clientToken` is modeled
/// `@httpHeader("X-Amzn-Client-Token")`, and what the missing-field refusal is
/// about is a request that carries one in NEITHER place.
#[tokio::test]
async fn a_token_sent_in_the_header_the_member_is_bound_to_is_a_token() {
    let (router, _engine) = emulator_with_engine();
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", "AWSBilling.CreateBillingView")
        .header("x-amzn-client-token", "header-carried-token")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/billing/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&json!({ "name": "header-token", "sourceViews": [PRIMARY_ARN] }))
                .expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    assert_eq!(
        (status, body["arn"].as_str().is_some()),
        (200, true),
        "a token in the bound header is the request's token, got {status} {body:?}"
    );
}

/// One paginated read, named as the wire names it, with the request that walks
/// its sequence.
struct PagedRead {
    operation: &'static str,
    request: Value,
}

/// The paginated reads this table drives, each reached through a different
/// handler: the preference walk (whose tokens are spelled in base64), the view
/// walk, and the source walk of the view `sourced_view` names.
fn paged_reads(sourced_view: &str) -> Vec<PagedRead> {
    vec![
        PagedRead {
            operation: "GetBillingPreferences",
            request: json!({ "features": ["RI_SHARING"] }),
        },
        PagedRead {
            operation: "ListBillingViews",
            request: json!({}),
        },
        PagedRead {
            operation: "ListSourceViewsForBillingView",
            request: json!({ "arn": sourced_view }),
        },
    ]
}

/// The first page of one entry of `read`, and the `nextToken` it hands back.
async fn issued_token(router: &MultiServiceRouter, read: &PagedRead) -> String {
    let mut first = read.request.clone();
    first["maxResults"] = json!(1);
    let (status, page) = call(router, read.operation, &first).await;
    assert_eq!(
        status, 200,
        "setup: expected a first page of one entry from {}, got {status} {page:?}",
        read.operation
    );
    page.get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "setup: a page of one of several entries of {} must carry a nextToken, got {page:?}",
                read.operation
            )
        })
        .to_string()
}

/// The same token with its first character replaced by another the modelled
/// `PageToken` pattern admits, so what travels is a value this service
/// authenticated nothing for.
///
/// The replacement changes the character's VALUE, not its case: a hex-spelled
/// token reads back the same bytes from either case, so an upper-cased digit
/// would still be the very token the read minted.
fn tampered(token: &str) -> String {
    let mut characters: Vec<char> = token.chars().collect();
    characters[0] = match characters[0] {
        '0' => '1',
        _ => '0',
    };
    characters.into_iter().collect()
}

/// Every paginated read refuses a `nextToken` it cannot resume from with the ONE
/// refusal this service states for that class: the same sentence in the envelope
/// and in the `fieldList` entry naming the member, under the reason a refusal of
/// a request member carries.
///
/// Every token below is INSIDE the modelled `PageToken` (`@length` 1..4095,
/// pattern `^[-a-zA-Z0-9+=/_]+$`), so none of them is refused by the
/// request-validation layer for a modelled constraint instead: what each row
/// exercises is the acceptance rule the reads share.
#[tokio::test]
async fn every_paginated_read_states_one_refusal_for_a_token_it_cannot_resume_from() {
    let (router, engine) = emulator_with_engine();
    plant_source_views(
        &engine,
        &EXTRA_VIEWS.iter().map(|arn| arn.to_string()).collect::<Vec<_>>(),
    );
    // A view of the caller's own drawing from several sources, so the source
    // walk has entries of its own; the preference walk needs keys written under
    // the feature it pages.
    let (status, created) = call(
        &router,
        "CreateBillingView",
        &json!({
            "name": "paged-sources",
            "sourceViews": [PRIMARY_ARN, EXTRA_VIEWS[0], EXTRA_VIEWS[1]],
            "clientToken": "paged-sources",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the view to be created, got {status} {created:?}"
    );
    let sourced_view = created["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create answered no arn, got {created:?}"))
        .to_string();
    let (status, written) = call(
        &router,
        "UpdateBillingPreferences",
        &json!({
            "feature": "RI_SHARING",
            "billingPreferencesPerKey": [
                { "key": "request/shape/a", "value": "ENABLED" },
                { "key": "request/shape/b", "value": "ENABLED" },
            ],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the preferences to be written, got {status} {written:?}"
    );

    let reads = paged_reads(&sourced_view);
    let mut minted: Vec<String> = Vec::with_capacity(reads.len());
    for read in &reads {
        minted.push(issued_token(&router, read).await);
    }

    for (index, read) in reads.iter().enumerate() {
        // A token of another READ of this service, and one of this read's own
        // with a character changed: both are values this read cannot resume
        // from, as are three a caller simply made up — the shortest and the
        // longest the modelled member admits among them.
        let another_read = minted[(index + 1) % minted.len()].clone();
        let rows: Vec<(&str, String)> = vec![
            ("a token no read ever issued", "aGVsbG8-dGhlcmU_".to_string()),
            ("the shortest token the member admits", "a".to_string()),
            ("the longest token the member admits", "a".repeat(4095)),
            ("a token another read of this service issued", another_read),
            ("this read's own token, tampered with", tampered(&minted[index])),
        ];
        for (why, token) in rows {
            let case = format!("{} handed {why}", read.operation);
            let mut request = read.request.clone();
            request["nextToken"] = json!(token);
            let (status, refused) = call(&router, read.operation, &request).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                REFUSED,
                "case {case:?}: expected {REFUSED:?}, got {status} {refused:?}"
            );
            assert_eq!(
                message(&refused),
                PAGE_TOKEN_REFUSAL,
                "case {case:?}: expected the one unusable-token sentence, got {refused:?}"
            );
            assert_eq!(
                refused["reason"].as_str(),
                Some(VALIDATION_REASON_FIELD),
                "case {case:?}: expected the reason of a refusal naming a member, got {refused:?}"
            );
            assert_eq!(
                (
                    refused["fieldList"][0]["name"].as_str(),
                    refused["fieldList"][0]["message"].as_str()
                ),
                (Some(PAGE_TOKEN_MEMBER), Some(PAGE_TOKEN_REFUSAL)),
                "case {case:?}: expected the fieldList to name the member and repeat the \
                 sentence, got {refused:?}"
            );
            // The refusal does not echo the token back. Asked of the rows whose
            // token is long enough to tell from the sentence's own characters:
            // a one-character token is a substring of any text at all.
            if token.len() > 8 {
                assert!(
                    !refused.to_string().contains(token.as_str()),
                    "case {case:?}: a refusal never echoes the token back, got {refused:?}"
                );
            }
        }

        // The token this read DID mint still resumes its own walk, so none of
        // the rows above refused a token the rule admits.
        let mut resumed = read.request.clone();
        resumed["maxResults"] = json!(1);
        resumed["nextToken"] = json!(minted[index].clone());
        let (status, page) = call(&router, read.operation, &resumed).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the minting walk to resume, got {status} {page:?}",
            read.operation
        );
    }
}

/// A removal naming no tag key is refused for the empty list — whatever the
/// `resourceArn` resolves to, so the refusal is decided before the lookup and
/// before the caller is placed, and the stored tags are left alone.
#[tokio::test]
async fn a_removal_naming_no_tag_key_is_refused_before_the_resource_is_resolved() {
    let (router, engine) = emulator_with_engine();
    let (status, created) = call(
        &router,
        "CreateBillingView",
        &json!({
            "name": "untag-shape-rule",
            "sourceViews": [PRIMARY_ARN],
            "clientToken": "untag-shape-rule",
            "resourceTags": [{ "key": "owner", "value": "billing" }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the view to be created, got {status} {created:?}"
    );
    let custom_arn = created["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create answered no arn, got {created:?}"))
        .to_string();
    let _ = &engine;

    // What the ARN resolves to, spanning every answer the lookup and the account
    // boundary could have given instead: a stored CUSTOM view the caller owns, a
    // view AWS manages (refused as not taggable once reached), an ARN under
    // which nothing is stored (404 once reached), and a resource of another
    // account (403 once reached).
    let rows: Vec<(&str, String)> = vec![
        ("a stored view of the caller's own account", custom_arn.clone()),
        ("the managed PRIMARY view", PRIMARY_ARN.to_string()),
        (
            "an ARN under which nothing is stored",
            "arn:aws:billing::000000000000:billingview/not-a-view".to_string(),
        ),
        (
            "a resource of another account",
            format!("arn:aws:billing::{OTHER_ACCOUNT}:billingview/another-account"),
        ),
    ];
    for (case, resource_arn) in rows {
        let (status, headers, refused) = call_with_headers(
            &router,
            "UntagResource",
            &json!({ "resourceArn": resource_arn, "resourceTagKeys": [] }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            REFUSED,
            "case {case:?}: expected {REFUSED:?}, got {status} {refused:?}"
        );
        assert_eq!(
            message(&refused),
            EMPTY_TAG_KEYS,
            "case {case:?}: expected the empty-list refusal, got {refused:?}"
        );
        assert_eq!(
            headers
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some(REFUSAL_CONTENT_TYPE),
            "case {case:?}: expected a refusal in the model's own envelope, got {headers:?}"
        );
    }

    // The refusal removed nothing, and the keys the request names are still
    // removed when it names any.
    let (status, tags) = call(
        &router,
        "ListTagsForResource",
        &json!({ "resourceArn": custom_arn }),
    )
    .await;
    assert_eq!(
        (status, tags["resourceTags"][0]["key"].as_str()),
        (200, Some("owner")),
        "a refused removal leaves the stored tags alone, got {status} {tags:?}"
    );
    let (status, removed) = call(
        &router,
        "UntagResource",
        &json!({ "resourceArn": custom_arn, "resourceTagKeys": ["owner"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a removal naming a key is served, got {status} {removed:?}"
    );
    let (status, tags) = call(
        &router,
        "ListTagsForResource",
        &json!({ "resourceArn": custom_arn }),
    )
    .await;
    assert_eq!(
        (status, tags["resourceTags"].as_array().map(Vec::len)),
        (200, Some(0)),
        "the named key is gone, got {status} {tags:?}"
    );
}
