// SPDX-License-Identifier: CC0-1.0

//! `ScanProvisionedProducts` over the wire, driven as awsJson1_1 requests through a
//! `MultiServiceRouter` carrying Service Catalog.
//!
//! The rules under test:
//!
//! * the scan "lists the provisioned products that are available (not terminated)": every
//!   provisioned product this account holds is reported, each exactly once, and one whose
//!   termination the clock has settled is reported no longer;
//! * `PageSize` bounds ONE page and `NextPageToken` resumes the walk where the previous page
//!   stopped — so walking the pages at any page size reports every entry exactly once, and a
//!   token comes back only while entries remain;
//! * a `PageToken` this service never issued names no position in any result and is refused
//!   with the sentence every paginated read of this service refuses one with, and an
//!   `AccessLevelFilter$Value` the model does not support is refused as a bad parameter;
//! * every reported `ProvisionedProductDetail` is the stored provisioned product, so the scan
//!   and the search of the same set cannot disagree.
//!
//! The rows differ along what the rules generalise over: the page size the walk is made at,
//! how many provisioned products the account holds, and how a page token fails to be one of
//! this service's.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product, emulator, error_code,
    first_provisioning_artifact_id, is_catalog_id, message, seed_launch_path,
};

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives up.
/// Far longer than any span this emulator settles on, so a loaded or slow host cannot fail a
/// case a fast one passes: the loop waits for the CONDITION, never for a fixed time.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(90);

/// How long such a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// The provisioned products a suite seeds, by the name each was provisioned under.
const SEEDED: &[&str] = &[
    "alpha-stack",
    "beta-stack",
    "gamma-stack",
    "delta-stack",
    "epsilon-stack",
];

/// Provision one product under each name in `SEEDED` and answer the id minted for each, keyed
/// by that name.
async fn seed_provisioned_products(
    router: &MultiServiceRouter,
) -> std::collections::BTreeMap<String, String> {
    let portfolio_id = create_portfolio(router, "scan-portfolio", "acme", &[], "scan-portfolio")
        .await;
    let product_id = create_product(router, "scan-product", "scan-product-token").await;
    let artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    seed_launch_path(router, &product_id, &portfolio_id).await;

    let mut provisioned = std::collections::BTreeMap::new();
    for name in SEEDED {
        let (status, answered) = call(
            router,
            "ProvisionProduct",
            &json!({
                "ProductId": product_id,
                "ProvisioningArtifactId": artifact_id,
                "ProvisionedProductName": name,
                "ProvisionToken": format!("scan-provision-{name}"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "seeding {name}: expected the product to be provisioned, got {status} with {answered}"
        );
        let id = answered["RecordDetail"]["ProvisionedProductId"]
            .as_str()
            .unwrap_or_else(|| panic!("seeding {name}: no ProvisionedProductId in {answered}"))
            .to_string();
        provisioned.insert((*name).to_string(), id);
    }
    provisioned
}

/// One page of the scan: the ids it reported, and the token it handed back.
struct Page {
    ids: Vec<String>,
    next: Option<String>,
}

/// Read one page of the scan, asserting the request was served, and answer what it reported.
async fn scan(
    router: &MultiServiceRouter,
    case: &str,
    page_size: Option<usize>,
    page_token: Option<&str>,
) -> Page {
    let mut request = json!({});
    if let Some(page_size) = page_size {
        request["PageSize"] = json!(page_size);
    }
    if let Some(page_token) = page_token {
        request["PageToken"] = json!(page_token);
    }
    let (status, body) = call(router, "ScanProvisionedProducts", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the scan to be served, got {status} with {body}"
    );
    let ids: Vec<String> = body["ProvisionedProducts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisionedProducts in {body}"))
        .iter()
        .map(|detail| {
            let id = detail["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a reported product has no Id: {detail}"));
            assert!(
                is_catalog_id("pp", id),
                "case {case:?}: expected a minted provisioned-product id, got {id:?}"
            );
            // Every member comes from the stored provisioned product, so a reported entry
            // names the product it was provisioned from and the status it is in.
            assert!(
                detail["Name"].as_str().is_some()
                    && detail["Status"].as_str().is_some()
                    && detail["CreatedTime"].as_f64().is_some(),
                "case {case:?}: expected the stored provisioned product, got {detail}"
            );
            id.to_string()
        })
        .collect();
    Page {
        ids,
        next: body["NextPageToken"].as_str().map(str::to_string),
    }
}

/// Walk the scan at `page_size`, following `NextPageToken` to the end, and answer every id it
/// reported in the order the pages reported them.
async fn walk(router: &MultiServiceRouter, case: &str, page_size: usize) -> Vec<String> {
    let mut reported: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // One look per page, bounded by the account's own set: a walk that asks for more pages
    // than there are entries is a walk that is not advancing.
    for _ in 0..=SEEDED.len() {
        let page = scan(router, case, Some(page_size), token.as_deref()).await;
        assert!(
            page.ids.len() <= page_size,
            "case {case:?}: expected at most {page_size} entries in a page, got {:?}",
            page.ids
        );
        reported.extend(page.ids);
        match page.next {
            Some(next) => token = Some(next),
            None => return reported,
        }
    }
    panic!("case {case:?}: the walk never reached a page without a NextPageToken");
}

/// The scan reports every provisioned product the account holds, and `PageSize`/`NextPageToken`
/// cut that result into pages that carry each entry exactly once.
///
/// The rows differ along the page size the walk is made at: one entry per page, a size that
/// does not divide the set, a size equal to it, and one past it.
#[tokio::test]
async fn a_paged_walk_reports_every_provisioned_product_exactly_once() {
    let router = emulator();
    let provisioned = seed_provisioned_products(&router).await;
    let held: BTreeSet<String> = provisioned.values().cloned().collect();

    // With no caller-imposed bound the whole set comes back in one page, and no token with it.
    let whole = scan(&router, "no page size at all", None, None).await;
    assert_eq!(
        whole.ids.iter().cloned().collect::<BTreeSet<String>>(),
        held,
        "expected every provisioned product the account holds, got {:?}",
        whole.ids
    );
    assert!(
        whole.next.is_none(),
        "nothing remains after the only page, so no token comes back, got {:?}",
        whole.next
    );

    for page_size in [1, 2, SEEDED.len(), SEEDED.len() + 1] {
        let case = format!("{page_size} per page");
        let reported = walk(&router, &case, page_size).await;
        assert_eq!(
            reported.len(),
            held.len(),
            "case {case:?}: expected each entry exactly once, got {reported:?}"
        );
        assert_eq!(
            reported.iter().cloned().collect::<BTreeSet<String>>(),
            held,
            "case {case:?}: expected the whole set across the pages, got {reported:?}"
        );
    }
}

/// A provisioned product whose termination has settled is listed no longer: the scan reports
/// what the account HOLDS, which is what every other read of the set reports.
#[tokio::test]
async fn a_terminated_provisioned_product_drops_out_of_the_scan() {
    let router = emulator();
    let provisioned = seed_provisioned_products(&router).await;
    let terminated_name = SEEDED[0];
    let terminated_id = provisioned[terminated_name].clone();

    let listed = scan(&router, "before the termination", None, None).await;
    assert!(
        listed.ids.contains(&terminated_id),
        "expected the scan to list {terminated_id} before it is terminated, got {:?}",
        listed.ids
    );

    let (status, answered) = call(
        &router,
        "TerminateProvisionedProduct",
        &json!({
            "ProvisionedProductId": terminated_id,
            "TerminateToken": "scan-terminate",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the termination to be served, got {status} with {answered}"
    );

    // A termination is not instantaneous: the entry stops existing when the clock owes that
    // termination's completion, so the loop looks again until the scan no longer reports it.
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let listed = scan(&router, "after the termination", None, None).await;
        if !listed.ids.contains(&terminated_id) {
            // ...and every other provisioned product is still there.
            let remaining: BTreeSet<String> = provisioned
                .iter()
                .filter(|(name, _)| *name != terminated_name)
                .map(|(_, id)| id.clone())
                .collect();
            assert_eq!(
                listed.ids.iter().cloned().collect::<BTreeSet<String>>(),
                remaining,
                "expected the untouched provisioned products to stay listed, got {:?}",
                listed.ids
            );
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "expected {terminated_id} to drop out of the scan once its termination settled, \
             still listed in {:?}",
            listed.ids
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A `PageToken` this service never issued names no position in any result, and an
/// `AccessLevelFilter$Value` the model does not support names no access level: each is refused
/// in its own words, and nothing is listed for either.
///
/// The rows differ along HOW the token fails to be one of this service's: not hex at all,
/// odd-length hex, hex of bytes that are no cursor, and hex of a value that is no position.
#[tokio::test]
async fn a_token_this_service_did_not_issue_and_an_unsupported_access_level_are_refused() {
    let router = emulator();
    seed_provisioned_products(&router).await;

    for (case, token) in [
        ("not a token at all", "bogus"),
        ("odd-length hex", "abc"),
        ("hex of invalid utf-8", "ff"),
        ("hex of a value that is no position", "7a7a"),
    ] {
        let (status, refused) = call(
            &router,
            "ScanProvisionedProducts",
            &json!({"PageToken": token}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the token's own validation refusal, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("{token} is not a valid NextToken."),
            "case {case:?}: expected the sentence every paged read of this service refuses an \
             unissued token with, got {refused}"
        );
    }

    // The EMPTY token is not a token: it asks for the first page.
    let first = scan(&router, "the empty token", None, Some("")).await;
    assert_eq!(
        first.ids.len(),
        SEEDED.len(),
        "an empty PageToken asks for the first page, got {:?}",
        first.ids
    );

    // "The only supported value is `self`": any other value names no access level.
    let (status, refused) = call(
        &router,
        "ScanProvisionedProducts",
        &json!({"AccessLevelFilter": {"Key": "Account", "Value": "everyone"}}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidParametersException"),
        "expected the modelled parameter error for an unsupported access level, got {status} \
         with {refused}"
    );
    assert_eq!(
        message(&refused),
        "Invalid AccessLevelFilter value everyone: the only supported value is self.",
        "expected the sentence every read taking that filter refuses an unsupported value \
         with, got {refused}"
    );

    // ...and the supported value is served, so the refusal above is the value and not the
    // filter.
    let (status, answered) = call(
        &router,
        "ScanProvisionedProducts",
        &json!({"AccessLevelFilter": {"Key": "Account", "Value": "self"}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the supported access level to be served, got {status} with {answered}"
    );
    let reported: Vec<&Value> = answered["ProvisionedProducts"]
        .as_array()
        .unwrap_or_else(|| panic!("no ProvisionedProducts in {answered}"))
        .iter()
        .collect();
    assert_eq!(
        reported.len(),
        SEEDED.len(),
        "expected the account's whole set at access level Account, got {answered}"
    );
}
