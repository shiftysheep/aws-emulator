// SPDX-License-Identifier: CC0-1.0

//! `ListWorkloadIdentityProviders`, end to end over the awsQuery wire.
//!
//! The rule under test: the listing REPORTS the providers the collection `ResourceScope` names
//! holds — "ACCOUNT lists the providers in your account and ORGANIZATION lists the providers in
//! your organization. If you do not include this parameter, it defaults to ACCOUNT" — each
//! entry carrying the identity and naming `CreateWorkloadIdentityProvider` persisted, in the
//! collection's own key order, and "if there are none, the operation returns an empty list". A
//! page carries at most `MaxItems` entries and hands back a `Marker` only when an entry is left
//! over, the next page resumes strictly after the position that marker names, and a token this
//! service did not issue is refused.
//!
//! Each suite is a TABLE whose rows differ along what that rule generalises over: how many
//! providers the collection holds, the page size asked for, the naming scheme and whether a
//! provider claims a domain or carries a description, which collection the scope selects, and
//! the shape of a token that names no page.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour of providers that were PERSISTED. The awsQuery harness (`call`, `element`,
//! `elements`, `error_code`, `param`, `borrowed`) is the one `tests/all/user_lifecycle.rs` and
//! `tests/all/role_lifecycle.rs` own and every suite in this crate shares.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::organizations_access_report_generation::record_organization;
use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, elements, error_code, router_with_engine};

/// The awsQuery error code and status `InvalidInputException` carries
/// (`smithy_query(query="operation", operation="ListWorkloadIdentityProviders")` ->
/// `awsQueryError {code: InvalidInput, httpResponseCode: 400}`).
const INVALID_INPUT_CODE: &str = "InvalidInput";
const INVALID_INPUT_STATUS: u16 = 400;

/// The ARN a provider named `name` in `collection` carries.
fn provider_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-provider/{name}")
}

/// Create a provider named `name`, with the scheme and domain the row exercises.
async fn create_provider(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    scheme: &str,
    domain: Option<&str>,
    scope: Option<&str>,
) -> String {
    let mut params = vec![param("ProviderName", name), param("Scheme", scheme)];
    if let Some(domain) = domain {
        params.push(param("WorkloadIdentityDomain", domain));
    }
    if let Some(scope) = scope {
        params.push(param("ResourceScope", scope));
    }
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture provider {name:?} must be created, got {status} with body \
         {body}"
    );
    element(&body, "ProviderId")
}

/// One page of the listing: the request members a row carries.
async fn list(
    router: &MultiServiceRouter,
    scope: Option<&str>,
    max_items: Option<u32>,
    marker: Option<&str>,
) -> (u16, String) {
    let mut params = Vec::new();
    if let Some(scope) = scope {
        params.push(param("ResourceScope", scope));
    }
    if let Some(max_items) = max_items {
        params.push(param("MaxItems", &max_items.to_string()));
    }
    if let Some(marker) = marker {
        params.push(param("Marker", marker));
    }
    call(
        router,
        "ListWorkloadIdentityProviders",
        &borrowed(&params),
    )
    .await
}

/// RULE: the listing reports every provider the account's collection holds, in the
/// collection's key order, whatever each provider's scheme, domain or description — and a
/// collection holding none is reported as the EMPTY list rather than refused.
#[tokio::test]
async fn the_listing_reports_the_collection_the_account_holds() {
    let (router, _engine) = router_with_engine();

    // An account that has created nothing holds no provider, which the listing reports as the
    // empty list with nothing truncated.
    let (status, body) = list(&router, None, None, None).await;
    assert_eq!(
        status, 200,
        "case \"an empty collection\": expected HTTP 200, got {status} with body {body}"
    );
    assert!(
        elements(&body, "ProviderName").is_empty(),
        "case \"an empty collection\": expected no provider reported, got {body}"
    );
    assert_eq!(
        element(&body, "IsTruncated"),
        "false",
        "case \"an empty collection\": expected nothing truncated, got {body}"
    );

    // The rows span what the rule generalises over: both naming schemes, a provider claiming a
    // domain and one claiming none, the punctuation the name pattern admits, and names created
    // out of the order the collection holds them in.
    let created = [
        ("zeta-last", "SPIFFE", Some("zeta.example.com")),
        ("alpha.first_9", "NONE", None),
        ("Middle", "SPIFFE", Some("middle.example.org")),
    ];
    let mut ids = Vec::new();
    for (name, scheme, domain) in created {
        ids.push((
            name,
            create_provider(&router, "the collection", name, scheme, domain, None).await,
        ));
    }

    let (status, body) = list(&router, None, None, None).await;
    assert_eq!(
        status, 200,
        "case \"the whole collection\": expected HTTP 200, got {status} with body {body}"
    );
    // The collection is held under its providers' ARNs, so its key order is the order of the
    // names inside those ARNs rather than the order the creates arrived in.
    let mut expected: Vec<&str> = created.iter().map(|(name, _, _)| *name).collect();
    expected.sort_by_key(|name| provider_arn(account_id(), name));
    assert_eq!(
        elements(&body, "ProviderName"),
        expected,
        "case \"the whole collection\": expected the collection's key order, got {body}"
    );
    assert_eq!(
        element(&body, "IsTruncated"),
        "false",
        "case \"the whole collection\": expected nothing truncated, got {body}"
    );
    // Every entry reports the provider that was persisted: the ARN it is held under, the id it
    // was minted, and the scope it was created at.
    let reported_arns = elements(&body, "Arn");
    for (name, id) in &ids {
        assert!(
            reported_arns.contains(&provider_arn(account_id(), name)),
            "case {name:?}: expected the listing to carry the provider's ARN, got {body}"
        );
        assert!(
            elements(&body, "ProviderId").contains(id),
            "case {name:?}: expected the listing to carry the minted id {id:?}, got {body}"
        );
    }
    assert_eq!(
        elements(&body, "ResourceScope"),
        vec!["ACCOUNT"; created.len()],
        "case \"the whole collection\": expected every entry to report its scope, got {body}"
    );
    // The optional members keep the record's absence: only the providers that claim a domain
    // report one.
    let claimed: Vec<String> = created
        .iter()
        .filter_map(|(_, _, domain)| *domain)
        .map(str::to_string)
        .collect();
    let mut reported_domains = elements(&body, "WorkloadIdentityDomain");
    reported_domains.sort();
    let mut expected_domains = claimed;
    expected_domains.sort();
    assert_eq!(
        reported_domains, expected_domains,
        "case \"the whole collection\": expected only the claimed domains, got {body}"
    );
}

/// RULE: a page carries at most `MaxItems` entries and hands back a `Marker` only when an entry
/// is left over; the next page resumes strictly after the position that marker names, so paging
/// the collection reports every provider exactly once.
#[tokio::test]
async fn a_page_carries_max_items_and_resumes_after_its_marker() {
    let (router, _engine) = router_with_engine();
    // Five providers, so the page sizes below divide the collection evenly, unevenly, and
    // exactly once.
    let names = ["P1", "P2", "P3", "P4", "P5"];
    for name in names {
        create_provider(
            &router,
            "the paged collection",
            name,
            "SPIFFE",
            Some(&format!("{}.example.com", name.to_lowercase())),
            None,
        )
        .await;
    }

    // `MaxItems` targets `maxItemsType` (@range 1..1000): the rows span the smallest page the
    // member admits, a page that divides the collection unevenly, a page the collection fits
    // in exactly, and a page larger than the collection.
    for page_size in [1_u32, 2, 5, 1000] {
        let case = format!("MaxItems={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let (status, body) = list(&router, None, Some(page_size), marker.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            let page = elements(&body, "ProviderName");
            assert!(
                page.len() <= page_size as usize,
                "case {case:?}: expected at most {page_size} entries, got {page:?} in {body}"
            );
            seen.extend(page);
            if element(&body, "IsTruncated") == "true" {
                marker = Some(element(&body, "Marker"));
                continue;
            }
            assert!(
                !body.contains("<Marker>"),
                "case {case:?}: an untruncated page must hand back no marker, got {body}"
            );
            break;
        }
        let mut expected: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        expected.sort_by_key(|name| provider_arn(account_id(), name));
        assert_eq!(
            seen, expected,
            "case {case:?}: expected every provider exactly once in key order, got {seen:?}"
        );
    }
}

/// RULE: a `Marker` this service did not issue names no page of this collection, so it is
/// refused rather than read as "start from the beginning".
#[tokio::test]
async fn a_marker_this_service_did_not_issue_is_refused() {
    let (router, _engine) = router_with_engine();
    for name in ["A", "B"] {
        create_provider(&router, "the paged collection", name, "NONE", None, None).await;
    }

    // The page the service DID issue a marker for resumes, so the rows below are refused for
    // naming no page rather than because nothing is pageable.
    let (status, body) = list(&router, None, Some(1), None).await;
    assert_eq!(status, 200, "expected the first page to be served: {body}");
    let issued = element(&body, "Marker");
    let (status, body) = list(&router, None, Some(1), Some(&issued)).await;
    assert_eq!(
        status, 200,
        "expected the issued marker to resume the listing, got {status}: {body}"
    );

    // The rows span what the rule generalises over: a token of another encoding, a token this
    // service's encoding produced for another collection's pagination, the issued token with a
    // character appended, and plain text.
    let (_, first) = list(&router, None, Some(1), None).await;
    let held = element(&first, "Marker");
    let rows = [
        ("a token of another encoding", "bm90LWEtbWFya2Vy".to_string()),
        (
            "a token issued for another listing",
            state::encode_marker(state::MARKER_SCOPE_USERS, "someone"),
        ),
        ("the issued token with a tail", format!("{held}0")),
        ("plain text", "next-page-please".to_string()),
    ];
    for (case, token) in &rows {
        let (status, body) = list(&router, None, Some(1), Some(token)).await;
        assert_eq!(
            status, INVALID_INPUT_STATUS,
            "case {case:?}: expected HTTP {INVALID_INPUT_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_INPUT_CODE,
            "case {case:?}: expected the code {INVALID_INPUT_CODE:?}, got {body}"
        );
    }
}

/// RULE: `ResourceScope` selects the COLLECTION, so an account-scoped listing reports no
/// organization-scoped provider and the organization's listing reports no account-scoped one —
/// and an account whose organization does not own IAM resources has no such collection to list.
#[tokio::test]
async fn the_scope_selects_the_collection_the_listing_reports() {
    let organization_id = "o-a1b2c3d4e5";

    // Row 1: an account in no organization at all has no organization collection, so that
    // scope names one it has none of.
    let (router, _engine) = router_with_engine();
    create_provider(&router, "no organization", "Account1", "NONE", None, None).await;
    let (status, body) = list(&router, Some("ORGANIZATION"), None, None).await;
    assert_eq!(
        status, INVALID_INPUT_STATUS,
        "case \"no organization\": expected HTTP {INVALID_INPUT_STATUS}, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_INPUT_CODE,
        "case \"no organization\": expected the code {INVALID_INPUT_CODE:?}, got {body}"
    );

    // Row 2: an organization that has not opted in to owning IAM resources is the same
    // absence, and the account's own collection is still listed.
    let (router, engine) = router_with_engine();
    record_organization(&engine, organization_id, account_id());
    let (status, body) = list(&router, Some("ORGANIZATION"), None, None).await;
    assert_eq!(
        status, INVALID_INPUT_STATUS,
        "case \"capability off\": expected HTTP {INVALID_INPUT_STATUS}, got {status}: {body}"
    );

    // Row 3: the capability enabled, so the organization is a collection of its own. A
    // provider is created in each, and each listing reports only its own.
    let (router, engine) = router_with_engine();
    record_organization(&engine, organization_id, account_id());
    enable_organization_resources(&engine);
    create_provider(&router, "both collections", "AccountScoped", "NONE", None, None).await;
    create_provider(
        &router,
        "both collections",
        "OrgScoped",
        "SPIFFE",
        Some("org.example.com"),
        Some("ORGANIZATION"),
    )
    .await;

    // The rows: each scope, stated and (for the account) left to its default.
    let rows = [
        ("the default scope", None, "AccountScoped", "ACCOUNT"),
        ("ACCOUNT stated", Some("ACCOUNT"), "AccountScoped", "ACCOUNT"),
        (
            "ORGANIZATION stated",
            Some("ORGANIZATION"),
            "OrgScoped",
            "ORGANIZATION",
        ),
    ];
    for (case, scope, expected_name, expected_scope) in rows {
        let (status, body) = list(&router, scope, None, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        assert_eq!(
            elements(&body, "ProviderName"),
            vec![expected_name],
            "case {case:?}: expected only {expected_name:?}, got {body}"
        );
        assert_eq!(
            element(&body, "ResourceScope"),
            expected_scope,
            "case {case:?}: expected the scope {expected_scope:?}, got {body}"
        );
        let collection = if expected_scope == "ORGANIZATION" {
            organization_id
        } else {
            account_id()
        };
        assert_eq!(
            element(&body, "Arn"),
            provider_arn(collection, expected_name),
            "case {case:?}: expected the ARN of the collection listed, got {body}"
        );
    }
}

/// RULE: the listing reports what a read reports — a provider deleted is reported by neither,
/// and a provider created under a freed name is reported by both with its own id.
#[tokio::test]
async fn the_listing_and_the_read_report_the_same_providers() {
    let (router, _engine) = router_with_engine();
    let names = ["Kept", "Dropped"];
    for name in names {
        create_provider(
            &router,
            "the collection",
            name,
            "SPIFFE",
            Some(&format!("{}.example.com", name.to_lowercase())),
            None,
        )
        .await;
    }

    let dropped_arn = provider_arn(account_id(), "Dropped");
    let params = vec![param("WorkloadIdentityProviderArn", &dropped_arn)];
    let (status, body) = call(
        &router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture provider must be deleted, got {status} with body {body}"
    );

    let (status, body) = list(&router, None, None, None).await;
    assert_eq!(status, 200, "expected the listing to be served: {body}");
    assert_eq!(
        elements(&body, "ProviderName"),
        vec!["Kept"],
        "expected the deleted provider to be gone from the listing, got {body}"
    );

    // The name is free again, and the provider created under it is a NEW provider: the listing
    // reports the id that provider was minted, which is the id the read reports.
    let fresh_id = create_provider(
        &router,
        "the freed name",
        "Dropped",
        "NONE",
        None,
        None,
    )
    .await;
    let (status, body) = list(&router, None, None, None).await;
    assert_eq!(status, 200, "expected the listing to be served: {body}");
    assert!(
        elements(&body, "ProviderId").contains(&fresh_id),
        "expected the listing to report the new provider's own id {fresh_id:?}, got {body}"
    );
    let read_params = vec![param("WorkloadIdentityProviderArn", &dropped_arn)];
    let (status, read) = call(
        &router,
        "GetWorkloadIdentityProvider",
        &borrowed(&read_params),
    )
    .await;
    assert_eq!(status, 200, "expected the new provider to read back: {read}");
    assert_eq!(
        element(&read, "ProviderId"),
        fresh_id,
        "expected the read and the listing to report the same provider, got {read}"
    );
}

/// Opt the recorded organization in to owning IAM resources, the capability an
/// `ORGANIZATION`-scoped collection exists under.
fn enable_organization_resources(engine: &Arc<engine::InMemoryEngine>) {
    let store = state::service_state(&**engine).expect("the IAM store");
    let mut held = store.lock();
    held.organization
        .as_mut()
        .expect("the organization just recorded")
        .enabled_root_access_features
        .insert(state::FEATURE_ORGANIZATION_IAM_RESOURCES.to_string());
}
