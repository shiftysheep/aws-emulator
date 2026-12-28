// SPDX-License-Identifier: CC0-1.0

//! WHERE the availability instant a fulfillment option reports comes from.
//!
//! The rule under test: `availableFromTime` is "[t]he date and time when the SaaS product
//! became available for fulfillment"
//! (`smithy_query(query="shape",shape="SaasFulfillmentOption")`), so the instant an option
//! reports is a fact about the PRODUCT whose record holds that option — the date that record
//! states it became fulfillable — and not a value read off the record's place in the catalog
//! or off the clock. Three consequences a client can observe, and this suite asserts:
//!
//! * every instant served falls on midnight UTC of a stated date, rather than on the moment
//!   some catalog was built;
//! * every option of one record reports the one date that record states, so the instant
//!   belongs to the product rather than to the route it is delivered through;
//! * the instants do not follow the catalog's own layout: reading the catalog in the order its
//!   records are held does not read their availability dates in order — which an instant
//!   derived from a record's position could never do, and which is what makes a record keep
//!   the date it states when the catalog gains, loses or reorders records around it.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table
//! and the handlers are all exercised end to end.

use std::collections::BTreeMap;

use serde_json::json;

use crate::catalog_drilldown::{array, ok, router, text, whole_catalog};

/// Seconds in a day: the span a stated civil date is stored as midnight UTC of.
const DAY: i64 = 24 * 60 * 60;

/// The page size these reads ask for: `maxResults` is bounded at 50
/// (`smithy_query(query="operation",operation="ListFulfillmentOptions")`), more options than
/// any product of this catalog offers, so one page carries all of them.
const WHOLE_PAGE: i64 = 50;

/// The catalog block a record id names: the numeric field of `p-0122-<slug>`, which says where
/// the record sits among the catalog's records.
fn catalog_block(record_id: &str) -> u32 {
    record_id
        .split('-')
        .nth(1)
        .and_then(|block| block.parse().ok())
        .unwrap_or_else(|| panic!("case {record_id}: a catalog id carries its record block"))
}

/// The availability instant an option reports, whether the wire spelled it as an integer or as
/// a fractional number of seconds.
fn availability_instant(body: &serde_json::Value) -> Option<i64> {
    let value = body.get("availableFromTime")?;
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|seconds| seconds.trunc() as i64))
}

/// RULE: the availability instant an option reports is the date the addressed product's own
/// record states it became available for fulfillment — a whole day in UTC, the same one for
/// every option of that record — and not a value derived from where that record sits in the
/// catalog, so the catalog's order is not an order of availability dates.
///
/// Rows: every product of every listing the catalog holds, across all three of its seeding
/// tiers; they differ along what the rule generalises over — the routes a record is delivered
/// through (and so whether its options report an availability instant at all), how many options
/// one record offers, which tier wrote the record, and where in the catalog's order the record
/// sits.
#[tokio::test]
async fn an_availability_instant_is_the_date_its_record_states() {
    let router = router();

    // One product's instant, by the catalog block the product sits in.
    let mut by_block: BTreeMap<u32, (String, i64)> = BTreeMap::new();
    // Every instant each product reported, so a record delivered through two routes is held to
    // the one date it states for the product rather than one date per route.
    let mut by_product: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    let mut options_with_instant = 0_usize;

    for summary in whole_catalog(&router).await {
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": text(&summary, "listingId") }),
        )
        .await;
        for entity in array(&listing, "associatedEntities") {
            let Some(product) = entity.get("product") else {
                continue;
            };
            let product_id = text(product, "productId");
            let page = ok(
                &router,
                "listFulfillmentOptions",
                &json!({ "productId": product_id.clone(), "maxResults": WHOLE_PAGE }),
            )
            .await;
            for option in array(&page, "fulfillmentOptions") {
                let object = option
                    .as_object()
                    .expect("every element of fulfillmentOptions is a union object");
                for (member, body) in object {
                    // Only some arms of the union model an availability instant; an arm that
                    // models none reports none.
                    let Some(instant) = availability_instant(body) else {
                        continue;
                    };
                    let case = format!("{product_id} {member}");
                    options_with_instant += 1;
                    assert_eq!(
                        instant % DAY,
                        0,
                        "case {case}: availableFromTime must be midnight UTC of the date the \
                         record states, got {instant}"
                    );
                    by_product
                        .entry(product_id.clone())
                        .or_default()
                        .push((member.clone(), instant));
                    by_block.insert(catalog_block(&product_id), (product_id.clone(), instant));
                }
            }
        }
    }

    assert!(
        options_with_instant > 10,
        "case setup: the rows must cover the options that report an availability instant, got \
         {options_with_instant}"
    );

    // One record, one availability date: when a product became fulfillable is a fact about the
    // product, so two options of one record do not report two instants.
    let mut multi_option = 0_usize;
    for (product_id, reported) in &by_product {
        let (first_member, first) = &reported[0];
        for (member, instant) in reported.iter().skip(1) {
            assert_eq!(
                instant, first,
                "case {product_id} {member}: every option of one record reports the date that \
                 record states, which {first_member} reports as {first}"
            );
        }
        if reported.len() > 1 {
            multi_option += 1;
        }
    }
    assert!(
        multi_option > 0,
        "case setup: the rows must cover records offering several options that report an \
         instant, got {multi_option}"
    );

    // The catalog's own order is not an order of availability dates: somewhere a record held
    // after another states an EARLIER date, which an instant derived from a record's position
    // in the catalog could not report.
    let ordered: Vec<(u32, i64)> = by_block
        .iter()
        .map(|(block, (_, instant))| (*block, *instant))
        .collect();
    assert!(
        ordered.len() > 10,
        "case setup: the rows must span the catalog's blocks, got {}",
        ordered.len()
    );
    assert!(
        ordered.windows(2).any(|pair| pair[0].1 > pair[1].1),
        "case the whole catalog: availableFromTime must be the date each record states, but \
         reading the {} blocks in catalog order reads their instants in order too: {ordered:?}",
        ordered.len()
    );
}
