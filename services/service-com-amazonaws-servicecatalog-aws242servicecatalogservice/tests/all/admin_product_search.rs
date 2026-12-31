// SPDX-License-Identifier: CC0-1.0

//! `SearchProductsAsAdmin` — the ADMINISTRATOR's search over a catalog — over the wire as
//! awsJson1_1 requests through the same `MultiServiceRouter` the production emulator
//! mounts.
//!
//! The rule under test: the administrator search reports the stored `ProductViewDetail` of
//! every product the account holds — including a product no portfolio carries and one no
//! principal can launch, which is exactly what the end-user search cannot see — narrowed to
//! one portfolio's products by `PortfolioId` and by the `Filters` map, ordered by
//! `SortBy`/`SortOrder`, and cut into pages by `PageSize`/`PageToken`.
//!
//! Each suite drives a table whose rows differ along what the rule generalises over — the
//! portfolio named, the filter key, the number of values under one key, the number of keys,
//! the sort field and its order, the page size — and every assertion is about STORED state:
//! the products are read back through the administrator read of one product
//! (`DescribeProductAsAdmin`), so the search cannot report a detail that read does not.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_portfolio, emulator, error_code, message};
use crate::product_search::create_searchable_product;

/// The catalog every suite in this file searches: four products, two portfolios, and no
/// principal granted access to either — so nothing here is reachable through a launch path
/// and every product this search reports, it reports as an administrator.
struct AdminCatalog {
    /// The portfolio carrying `alpha-database` and `beta-queue`.
    first_portfolio: String,
    /// The portfolio carrying `gamma-analytics`.
    second_portfolio: String,
    /// `alpha-database`, owner `data-team`, distributor `acme-corp`, a CloudFormation
    /// product in the first portfolio.
    database: String,
    /// `beta-queue`, owner `platform-team`, distributor `acme-corp`, a MARKETPLACE product
    /// in the first portfolio.
    queue: String,
    /// `gamma-analytics`, owner `data-team`, no distributor, a Terraform product in the
    /// second portfolio whose DESCRIPTION carries the word a search for `alpha` finds.
    analytics: String,
    /// `delta-unlisted`, owner `data-team`, distributor `acme-corp`, a CloudFormation
    /// product NO portfolio carries.
    unportfolioed: String,
}

impl AdminCatalog {
    /// Every product the account holds, which is what an unfiltered administrator search
    /// reports.
    fn all(&self) -> BTreeSet<String> {
        BTreeSet::from([
            self.database.clone(),
            self.queue.clone(),
            self.analytics.clone(),
            self.unportfolioed.clone(),
        ])
    }
}

/// Seed the catalog [`AdminCatalog`] describes.
async fn seed_catalog(router: &MultiServiceRouter) -> AdminCatalog {
    let first_portfolio =
        create_portfolio(router, "admin-search-portfolio", "acme", &[], "tok-spa-p1").await;
    let second_portfolio =
        create_portfolio(router, "admin-search-portfolio-two", "acme", &[], "tok-spa-p2").await;
    let database = create_searchable_product(
        router,
        "alpha-database",
        "data-team",
        "a managed relational store",
        Some("acme-corp"),
        "CLOUD_FORMATION_TEMPLATE",
        "tok-spa-db",
    )
    .await;
    let queue = create_searchable_product(
        router,
        "beta-queue",
        "platform-team",
        "a managed queue",
        Some("acme-corp"),
        "MARKETPLACE",
        "tok-spa-queue",
    )
    .await;
    let analytics = create_searchable_product(
        router,
        "gamma-analytics",
        "data-team",
        "charts over the ALPHA metrics",
        None,
        "TERRAFORM_OPEN_SOURCE",
        "tok-spa-analytics",
    )
    .await;
    let unportfolioed = create_searchable_product(
        router,
        "delta-unlisted",
        "data-team",
        "a managed relational store",
        Some("acme-corp"),
        "CLOUD_FORMATION_TEMPLATE",
        "tok-spa-unlisted",
    )
    .await;
    associate(router, &database, &first_portfolio).await;
    associate(router, &queue, &first_portfolio).await;
    associate(router, &analytics, &second_portfolio).await;

    AdminCatalog {
        first_portfolio,
        second_portfolio,
        database,
        queue,
        analytics,
        unportfolioed,
    }
}

/// Put `product_id` in `portfolio_id` WITHOUT granting any principal access to it: the
/// product half of a launch path and not the principal half, so the product is in a
/// portfolio and still outside every end-user view.
async fn associate(router: &MultiServiceRouter, product_id: &str, portfolio_id: &str) {
    let (status, body) = call(
        router,
        "AssociateProductWithPortfolio",
        &json!({"ProductId": product_id, "PortfolioId": portfolio_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "AssociateProductWithPortfolio({product_id}, {portfolio_id}): expected 200, got {status} \
         with {body}"
    );
}

/// Run one administrator search and answer its body, asserting it succeeded.
async fn admin_search(router: &MultiServiceRouter, case: &str, request: &Value) -> Value {
    let (status, found) = call(router, "SearchProductsAsAdmin", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: SearchProductsAsAdmin expected 200, got {status} with {found}"
    );
    found
}

/// The `ProductViewDetails` a search reported, in the order it reported them.
fn reported_details<'a>(case: &str, body: &'a Value) -> &'a Vec<Value> {
    body["ProductViewDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProductViewDetails list in {body}"))
}

/// The product ids a search reported, in the order it reported them.
fn reported_ids(case: &str, body: &Value) -> Vec<String> {
    reported_details(case, body)
        .iter()
        .map(|detail| {
            detail["ProductViewSummary"]["ProductId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a detail with no ProductId: {detail}"))
                .to_string()
        })
        .collect()
}

/// The names a search reported, in the order it reported them.
fn reported_names(case: &str, body: &Value) -> Vec<String> {
    reported_details(case, body)
        .iter()
        .map(|detail| {
            detail["ProductViewSummary"]["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a detail with no Name: {detail}"))
                .to_string()
        })
        .collect()
}

/// RULE: the administrator search reports the stored product-view DETAIL of every product
/// the account holds, whether or not a portfolio carries it and whether or not any
/// principal can launch it — and the detail it reports is the one the administrator read of
/// that one product reports.
#[tokio::test]
async fn the_admin_search_reports_every_stored_product() {
    let router = emulator();
    let catalog = seed_catalog(&router).await;

    let found = admin_search(&router, "an unfiltered admin search", &json!({})).await;
    let reported: BTreeSet<String> = reported_ids("an unfiltered admin search", &found)
        .into_iter()
        .collect();
    assert_eq!(
        reported,
        catalog.all(),
        "case \"an unfiltered admin search\": expected every stored product, got {found}"
    );

    // The search reports the very detail the administrator read of that one product
    // reports: one product, one view, whichever operation reads it.
    for (case, product_id) in [
        ("the database product", &catalog.database),
        ("the queue product", &catalog.queue),
        ("the analytics product", &catalog.analytics),
        ("the product no portfolio carries", &catalog.unportfolioed),
    ] {
        let (status, described) =
            call(&router, "DescribeProductAsAdmin", &json!({"Id": product_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeProductAsAdmin expected 200, got {status} with {described}"
        );
        let searched = reported_details("an unfiltered admin search", &found)
            .iter()
            .find(|detail| {
                detail["ProductViewSummary"]["ProductId"].as_str() == Some(product_id.as_str())
            })
            .unwrap_or_else(|| panic!("case {case:?}: {product_id} is missing from {found}"));
        assert_eq!(
            searched, &described["ProductViewDetail"],
            "case {case:?}: the admin search must report the stored product detail, got {searched}"
        );
    }

    // None of these products is on a launch path — no principal was granted access to
    // either portfolio — so the END-USER search over the same catalog reports none of
    // them. That contrast is the administrator search's reason to exist.
    let (status, end_user) = call(&router, "SearchProducts", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the end-user search\": expected 200, got {status} with {end_user}"
    );
    let end_user_ids: Vec<&str> = end_user["ProductViewSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case \"the end-user search\": no summaries in {end_user}"))
        .iter()
        .filter_map(|summary| summary["ProductId"].as_str())
        .collect();
    assert!(
        end_user_ids.is_empty(),
        "case \"the end-user search\": a product on no launch path is out of the end-user \
         search, got {end_user_ids:?}"
    );
}

/// RULE: `PortfolioId` narrows the result to the products that portfolio carries, which the
/// stored product-portfolio associations decide; a search naming none reports all of them.
#[tokio::test]
async fn portfolio_id_narrows_the_admin_search_to_that_portfolio() {
    let router = emulator();
    let catalog = seed_catalog(&router).await;

    for (case, portfolio_id, expected) in [
        ("no portfolio named", None, catalog.all()),
        (
            "the portfolio carrying two products",
            Some(&catalog.first_portfolio),
            BTreeSet::from([catalog.database.clone(), catalog.queue.clone()]),
        ),
        (
            "the portfolio carrying one product",
            Some(&catalog.second_portfolio),
            BTreeSet::from([catalog.analytics.clone()]),
        ),
    ] {
        let mut request = json!({});
        if let Some(portfolio_id) = portfolio_id {
            request["PortfolioId"] = Value::String(portfolio_id.clone());
        }
        let found = admin_search(&router, case, &request).await;
        let reported: BTreeSet<String> = reported_ids(case, &found).into_iter().collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {found}"
        );
    }

    // The ASSOCIATION is what puts a product in a portfolio's result: with the unlisted
    // product associated, the same search over that portfolio reports it too.
    associate(&router, &catalog.unportfolioed, &catalog.second_portfolio).await;
    let case = "after the association";
    let found = admin_search(
        &router,
        case,
        &json!({"PortfolioId": catalog.second_portfolio}),
    )
    .await;
    let reported: BTreeSet<String> = reported_ids(case, &found).into_iter().collect();
    let expected = BTreeSet::from([catalog.analytics.clone(), catalog.unportfolioed.clone()]);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {expected:?}, got {found}"
    );
}

/// RULE: the `Filters` map narrows the administrator result the same way it narrows an
/// end-user one — values under one key widen, two keys narrow — and `ProductSource`
/// `ACCOUNT` names the products sourced from this account's own catalog, which every
/// stored product is.
#[tokio::test]
async fn filters_narrow_the_admin_search() {
    let router = emulator();
    let catalog = seed_catalog(&router).await;

    for (case, request, expected) in [
        (
            "a full-text term in a name and in a description",
            json!({"Filters": {"FullTextSearch": ["alpha"]}}),
            BTreeSet::from([catalog.database.clone(), catalog.analytics.clone()]),
        ),
        (
            "one value under the owner key",
            json!({"Filters": {"Owner": ["data-team"]}}),
            BTreeSet::from([
                catalog.database.clone(),
                catalog.analytics.clone(),
                catalog.unportfolioed.clone(),
            ]),
        ),
        (
            "two values under the owner key",
            json!({"Filters": {"Owner": ["data-team", "platform-team"]}}),
            catalog.all(),
        ),
        (
            "two keys narrowing one another",
            json!({
                "Filters": {
                    "Owner": ["data-team"],
                    "ProductType": ["CLOUD_FORMATION_TEMPLATE"],
                }
            }),
            BTreeSet::from([catalog.database.clone(), catalog.unportfolioed.clone()]),
        ),
        (
            "a filter narrowed to one portfolio",
            json!({
                "PortfolioId": catalog.first_portfolio,
                "Filters": {"Owner": ["data-team"]},
            }),
            BTreeSet::from([catalog.database.clone()]),
        ),
        (
            "the account's own product source",
            json!({"ProductSource": "ACCOUNT"}),
            catalog.all(),
        ),
    ] {
        let found = admin_search(&router, case, &request).await;
        let reported: BTreeSet<String> = reported_ids(case, &found).into_iter().collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {found}"
        );
    }
}

/// RULE: `SortBy` orders the result by that field of the product view and `SortOrder` picks
/// the direction.
#[tokio::test]
async fn sort_by_orders_the_admin_search() {
    let router = emulator();
    let catalog = seed_catalog(&router).await;

    let ascending_names = vec![
        "alpha-database".to_string(),
        "beta-queue".to_string(),
        "delta-unlisted".to_string(),
        "gamma-analytics".to_string(),
    ];
    let mut descending_names = ascending_names.clone();
    descending_names.reverse();
    for (case, order, expected) in [
        ("Title ascending", "ASCENDING", ascending_names.clone()),
        ("Title descending", "DESCENDING", descending_names.clone()),
    ] {
        let found = admin_search(
            &router,
            case,
            &json!({"SortBy": "Title", "SortOrder": order}),
        )
        .await;
        assert_eq!(
            reported_names(case, &found),
            expected,
            "case {case:?}: expected {expected:?}, got {found}"
        );
    }

    // `CreationDate` orders by when a product was created: the first product seeded comes
    // before the last one ascending, and after it descending.
    for (case, order, database_first) in [
        ("CreationDate ascending", "ASCENDING", true),
        ("CreationDate descending", "DESCENDING", false),
    ] {
        let found = admin_search(
            &router,
            case,
            &json!({"SortBy": "CreationDate", "SortOrder": order}),
        )
        .await;
        let ids = reported_ids(case, &found);
        let database = ids
            .iter()
            .position(|id| *id == catalog.database)
            .unwrap_or_else(|| panic!("case {case:?}: the database product is missing: {ids:?}"));
        let unlisted = ids
            .iter()
            .position(|id| *id == catalog.unportfolioed)
            .unwrap_or_else(|| panic!("case {case:?}: the unlisted product is missing: {ids:?}"));
        assert_eq!(
            database < unlisted,
            database_first,
            "case {case:?}: expected the first-created product at position {} of {ids:?}",
            if database_first { "0" } else { "the end" }
        );
    }
}

/// RULE: `PageSize` bounds one page of the result and `NextPageToken` resumes the next one
/// exactly where the previous page stopped, with no token on the last page.
#[tokio::test]
async fn paging_walks_the_whole_admin_result() {
    let router = emulator();
    let catalog = seed_catalog(&router).await;
    let whole = reported_ids(
        "the whole result",
        &admin_search(&router, "the whole result", &json!({"SortBy": "Title"})).await,
    );
    assert_eq!(
        whole.len(),
        catalog.all().len(),
        "case \"the whole result\": expected every stored product, got {whole:?}"
    );

    for (case, page_size) in [
        ("one product per page", 1),
        ("two products per page", 2),
        ("a page larger than the result", 10),
        // `PageSize` is modelled `0..20` for this operation
        // (`smithy_query query="operation" operation="SearchProductsAsAdmin"`).
        ("the modelled maximum", 20),
    ] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({"SortBy": "Title", "PageSize": page_size});
            if let Some(token) = &token {
                request["PageToken"] = Value::String(token.clone());
            }
            let found = admin_search(&router, case, &request).await;
            let page = reported_ids(case, &found);
            assert!(
                page.len() <= page_size as usize,
                "case {case:?}: PageSize {page_size} is a bound, got {} entries",
                page.len()
            );
            seen.extend(page);
            pages += 1;
            token = found["NextPageToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                pages <= whole.len(),
                "case {case:?}: paging must terminate, got {pages} pages of {seen:?}"
            );
        }
        assert_eq!(
            seen, whole,
            "case {case:?}: paging must walk the whole result in order, got {seen:?}"
        );
    }
}

/// RULE: a portfolio this account does not hold is NOT FOUND rather than an empty page, and
/// a parameter the model does not admit — a filter key, a sort field, a page token that is
/// not one of this service's own — is refused as an invalid parameter.
#[tokio::test]
async fn the_admin_search_refuses_what_it_cannot_serve() {
    let router = emulator();
    let catalog = seed_catalog(&router).await;

    // A portfolio id of the modelled form that nothing stored answers to: the refusal names
    // the id the request carried.
    let unknown_portfolio = "port-doesnotexist2";
    let (status, refused) = call(
        &router,
        "SearchProductsAsAdmin",
        &json!({"PortfolioId": unknown_portfolio}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an unknown portfolio\": expected 400, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case \"an unknown portfolio\": got {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("Portfolio not found: {unknown_portfolio}"),
        "case \"an unknown portfolio\": got {refused}"
    );

    // A parameter the MODEL constrains — the `ProductViewSortBy` and `ProductSource` enums
    // — is refused by the modelled constraint; a `Filters` key the model leaves open is
    // refused by the operation's own `InvalidParametersException`, and a page token, which
    // only this service can mint, as a validation failure of that token.
    for (case, request, expected_code) in [
        (
            "a filter key the model does not admit",
            json!({"Filters": {"NotAFilterKey": ["anything"]}}),
            "InvalidParametersException",
        ),
        (
            "a page token this service did not mint",
            json!({"PageToken": "not-a-token"}),
            "ValidationException",
        ),
        (
            "a filter key the model does not admit, within one portfolio",
            json!({
                "PortfolioId": catalog.first_portfolio,
                "Filters": {"NotAFilterKey": ["anything"]},
            }),
            "InvalidParametersException",
        ),
        (
            "a sort field the model does not admit",
            json!({"SortBy": "NotASortField"}),
            "ValidationException",
        ),
        (
            "a product source the model does not admit",
            json!({"ProductSource": "NOT_AN_ACCESS_LEVEL"}),
            "ValidationException",
        ),
    ] {
        let (status, refused) = call(&router, "SearchProductsAsAdmin", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            expected_code,
            "case {case:?}: got {refused}"
        );
        assert!(
            !message(&refused).is_empty(),
            "case {case:?}: the refusal must say what was wrong, got {refused}"
        );
    }
}
