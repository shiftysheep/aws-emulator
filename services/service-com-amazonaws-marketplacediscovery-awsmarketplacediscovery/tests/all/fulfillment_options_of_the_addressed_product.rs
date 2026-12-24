// SPDX-License-Identifier: CC0-1.0

//! WHICH record `ListFulfillmentOptions` answers from, and whose facts the option it serves
//! carries.
//!
//! The rules under test:
//!
//! * The page restates the fulfillment options the catalog holds FOR THE PRODUCT the
//!   requested `productId` names. `ListFulfillmentOptions` takes `productId` ("The unique
//!   identifier of the product for which to list fulfillment options") and returns
//!   `fulfillmentOptions` ("The fulfillment options available for the product",
//!   `smithy_query(query="operation",operation="ListFulfillmentOptions")`), so no option of
//!   another catalog record may appear in that page: an identifier the service issued
//!   (`fulfillmentOptionId`, "The unique identifier of the fulfillment option") names one
//!   option of one record, and the availability instant an option reports
//!   (`SaasFulfillmentOption$availableFromTime`, "The date and time when the SaaS product
//!   became available for fulfillment",
//!   `smithy_query(query="shape",shape="SaasFulfillmentOption")`) is a fact of the record the
//!   read was addressed to and of no other.
//! * Those two facts belong to the record rather than to the call, so neither the page size
//!   the client asks for nor the locale it prefers changes them: paging one option at a time
//!   restates exactly the options one whole page carries, in the same order, and a read in
//!   each supported locale reports the same identifiers and the same availability instants.
//! * The routes the page serves are the routes the product's own record states, so the
//!   distinct `fulfillmentOptionType`s of the page are exactly the ones `GetProduct` reports
//!   for that same id in `fulfillmentOptionSummaries`.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table
//! and the handlers are all exercised end to end.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::state::SUPPORTED_LOCALES;

use crate::catalog_drilldown::{array, ok, router, text, whole_catalog};

/// The page size a read that is not testing pagination asks for: `maxResults` is bounded at
/// 50 (`smithy_query(query="operation",operation="ListFulfillmentOptions")`), which is more
/// options than any product of this catalog offers, so one page holds all of them.
const WHOLE_PAGE: i64 = 50;

/// How many of the catalog's listings the per-call rows below are run over: the catalog's
/// hand-written records come first in listing-id order and its derived tiers after, so
/// stepping through the page spans every tier while keeping the call count bounded.
const SAMPLED_LISTINGS: usize = 12;

/// One fulfillment option as a client reads it: the union member it arrived in, the
/// identifier the service issued for it, the route it delivers and the availability instant
/// its record states — for the arms of the union that state one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ServedOption {
    member: String,
    option_id: String,
    option_type: String,
    available_from: Option<String>,
}

/// Read one element of `fulfillmentOptions`: a `FulfillmentOption` union, documented "Each
/// element contains exactly one fulfillment option type".
fn served(option: &Value) -> ServedOption {
    let object = option
        .as_object()
        .expect("every element of fulfillmentOptions is a union object");
    let (member, body) = object
        .iter()
        .next()
        .expect("a union element carries exactly one member");
    ServedOption {
        member: member.clone(),
        option_id: text(body, "fulfillmentOptionId"),
        option_type: text(body, "fulfillmentOptionType"),
        // Rendered as the wire carries it, so two reads of one instant compare equal without
        // this suite deciding how a timestamp is spelled.
        available_from: body.get("availableFromTime").map(ToString::to_string),
    }
}

/// Every fulfillment option served for `product_id`, paging with `page_size` until the
/// service reports no more.
async fn options_of(
    router: &MultiServiceRouter,
    product_id: &str,
    page_size: i64,
    locale: Option<&str>,
) -> Vec<ServedOption> {
    let mut options: Vec<ServedOption> = Vec::new();
    let mut token = String::new();
    loop {
        let mut input = json!({ "productId": product_id, "maxResults": page_size });
        if let Some(locale) = locale {
            input["locale"] = Value::String(locale.to_string());
        }
        if !token.is_empty() {
            input["nextToken"] = Value::String(token.clone());
        }
        let page = ok(router, "listFulfillmentOptions", &input).await;
        options.extend(array(&page, "fulfillmentOptions").iter().map(served));
        token = text(&page, "nextToken");
        if token.is_empty() {
            break;
        }
        assert!(
            options.len() <= usize::try_from(WHOLE_PAGE).unwrap_or(50),
            "case {product_id}: paging over one product's options must terminate, got {} \
             options",
            options.len()
        );
    }
    assert!(
        !options.is_empty(),
        "case {product_id}: a catalog product reports how it is fulfilled"
    );
    options
}

/// The product ids one listing associates.
async fn products_of_listing(router: &MultiServiceRouter, listing_id: &str) -> Vec<String> {
    let listing = ok(router, "getListing", &json!({ "listingId": listing_id })).await;
    array(&listing, "associatedEntities")
        .iter()
        .filter_map(|entity| entity.get("product").map(|product| text(product, "productId")))
        .collect()
}

/// RULE: the options served for a `productId` are the options the catalog holds for THAT
/// product, so the identifier and the availability instant each one carries are facts of that
/// record alone — no identifier and no availability instant the catalog holds is reported for
/// two different products.
///
/// Rows: every product of every listing the catalog holds, across all three of its seeding
/// tiers; they differ along what the rule generalises over — the route each record is
/// delivered through, how many routes one record offers, whether its options state an
/// availability instant at all, and which tier wrote the record.
#[tokio::test]
async fn an_option_page_carries_no_other_records_option() {
    let router = router();

    // Which product each issued identifier, and each availability instant, was served for.
    let mut issued_for: BTreeMap<String, String> = BTreeMap::new();
    let mut stated_by: BTreeMap<String, String> = BTreeMap::new();
    let mut products = 0_usize;
    let mut with_instant = 0_usize;
    for summary in whole_catalog(&router).await {
        for product_id in products_of_listing(&router, &text(&summary, "listingId")).await {
            products += 1;
            for option in options_of(&router, &product_id, WHOLE_PAGE, None).await {
                let case = format!("{product_id} {}", option.member);
                assert!(
                    !option.option_id.is_empty(),
                    "case {case}: an option reports the identifier the service issued it"
                );
                if let Some(held) = issued_for.insert(option.option_id.clone(), product_id.clone())
                {
                    panic!(
                        "case {case}: the identifier {} is served for {held} as well, so one \
                         product's page carries another record's option",
                        option.option_id
                    );
                }
                let Some(instant) = option.available_from.clone() else {
                    continue;
                };
                with_instant += 1;
                if let Some(held) = stated_by.insert(instant.clone(), product_id.clone()) {
                    assert_eq!(
                        held, product_id,
                        "case {case}: the availability instant {instant} is a fact of the \
                         record the read names, but it is also reported for {held}"
                    );
                }
            }
        }
    }

    assert!(
        products > 25,
        "case setup: every product of the catalog must be read, got {products}"
    );
    assert!(
        with_instant > 10,
        "case setup: the rows must cover the options that state an availability instant, got \
         {with_instant}"
    );
}

/// RULE: an option's identity and its availability instant are held by the record, not
/// composed for the call, so they are the same however the page is asked for — one option per
/// page or all of them at once, in any supported locale — and the routes the page serves are
/// the ones the same product's `GetProduct` record states.
///
/// Rows: a sample of listings spanning the catalog's seeding tiers, each product of them read
/// at both page sizes and in every locale this service supports; they differ along what the
/// rule generalises over — the page size, the requested locale, the number of routes a record
/// offers and which tier wrote it.
#[tokio::test]
async fn a_records_options_do_not_depend_on_how_the_page_is_asked_for() {
    let router = router();

    let summaries = whole_catalog(&router).await;
    assert!(
        summaries.len() > SAMPLED_LISTINGS,
        "case setup: the catalog must hold more listings than the sample, got {}",
        summaries.len()
    );
    let mut multi_route = 0_usize;
    let mut single_route = 0_usize;
    for summary in summaries
        .iter()
        .step_by((summaries.len() / SAMPLED_LISTINGS).max(1))
    {
        for product_id in products_of_listing(&router, &text(summary, "listingId")).await {
            let whole_page = options_of(&router, &product_id, WHOLE_PAGE, None).await;

            // One option per page: the pages are cut from the record's own option set, so
            // paging restates exactly those options, in the same order.
            let one_at_a_time = options_of(&router, &product_id, 1, None).await;
            assert_eq!(
                one_at_a_time, whole_page,
                "case {product_id} maxResults=1: paging must restate the record's own options"
            );

            // The identity the record holds, which no requested locale changes.
            let identity: Vec<(String, Option<String>)> = whole_page
                .iter()
                .map(|option| (option.option_id.clone(), option.available_from.clone()))
                .collect();
            for locale in SUPPORTED_LOCALES {
                let localized: Vec<(String, Option<String>)> =
                    options_of(&router, &product_id, WHOLE_PAGE, Some(locale))
                        .await
                        .iter()
                        .map(|option| (option.option_id.clone(), option.available_from.clone()))
                        .collect();
                assert_eq!(
                    localized, identity,
                    "case {product_id} locale={locale}: an option's identifier and its \
                     availability instant are the record's, so the requested locale does not \
                     change them"
                );
            }

            // The routes the record states, as the product's own detail view reports them.
            let product = ok(&router, "getProduct", &json!({ "productId": &product_id })).await;
            let stated: BTreeSet<String> = array(&product, "fulfillmentOptionSummaries")
                .iter()
                .map(|option| text(option, "fulfillmentOptionType"))
                .collect();
            let served_routes: BTreeSet<String> = whole_page
                .iter()
                .map(|option| option.option_type.clone())
                .collect();
            assert_eq!(
                served_routes, stated,
                "case {product_id}: the page serves the routes the product's own record \
                 states"
            );

            match whole_page.len() > 1 {
                true => multi_route += 1,
                false => single_route += 1,
            }
        }
    }

    assert!(
        multi_route > 0 && single_route > 0,
        "case setup: the rows must cover products fulfilled through one route and through \
         several, got {multi_route} and {single_route}"
    );
}
