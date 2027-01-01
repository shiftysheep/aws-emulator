// SPDX-License-Identifier: CC0-1.0

//! Whether a `Resource`'s CLASSIFICATION can be told apart, on the wire, from its FORMAT.
//!
//! The rule under test: `Resource$resourceType` and `Resource$contentType` are two independent
//! `@required` members of one stored resource — `MANUFACTURER_SUPPORT` is "Support information
//! from the seller" and `MANUFACTURER_INSTRUCTIONS` "Usage instructions from the seller", while
//! `EMAIL`, `PHONE_NUMBER`, `LINK` and `OTHER` are the formats "the resource content" is written
//! in (`smithy_query(query="shape",shape="Resource,ResourceType,ResourceContentType")`) — and
//! neither domain pairs a classification with a format. A record therefore reports the
//! classification and the format the resource it STORES holds, every pairing of the two domains
//! is one some record may hold, and a client that renders the seller's support section by
//! filtering on `resourceType` cannot be served a classification read off the format instead.
//!
//! What this pins that the neighbouring suites do not: [`crate::record_carried_content`] and
//! [`crate::catalog_record_breadth`] check each enum's domain on its own, and
//! [`crate::published_support_resources`] the optional label and the composition of the support
//! entries — so a projection that assigned `resourceType` by looking at `contentType` would
//! satisfy all three as long as the catalog never held a contact-format resource that is usage
//! instructions, or a page-or-text one that is support information. This suite is the one that
//! makes the two members independently observable: it holds the catalog to reporting BOTH
//! classifications in EVERY format, and holds the two detail views of one record to reporting
//! the same resource list element for element.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are exercised end to end over `SearchListings` -> `GetListing` -> `GetProduct`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::ops::types::{
    RESOURCE_CONTENT_TYPE_VALUES, RESOURCE_TYPE_VALUES,
};

use crate::catalog_drilldown::{array, ok, products_of, router, text, whole_catalog};

/// One resource as a record reports it: its classification, the format its value is in, and the
/// label the record carries for it — `None` where the record reports no `displayName` member at
/// all.
type Reported = (String, String, Option<String>);

/// The resources `record` reports, in the order it reports them.
fn reported(record: &Value) -> Vec<Reported> {
    array(record, "resources")
        .iter()
        .map(|resource| {
            (
                text(resource, "resourceType"),
                text(resource, "contentType"),
                resource
                    .get("displayName")
                    .map(|label| label.as_str().unwrap_or_default().to_string()),
            )
        })
        .collect()
}

/// RULE: a record reports the classification and the format of each resource it STORES, the two
/// being independent members — so every pairing of `ResourceType` with `ResourceContentType` is
/// reachable from some record of the catalog, each format carries both classifications somewhere
/// in it, and the two detail views of one record report one list element for element.
///
/// Rows: every listing of the catalog and every product it associates, which span what the rule
/// generalises over — the seller that published the resource (sellers that answer support on a
/// contact, through a page and in text, beside one whose instruction channels are the contacts
/// and whose support is text), all four formats, both classifications, the position of each
/// resource in its record's list, and the two operations a record is read through.
#[tokio::test]
async fn every_pairing_of_classification_and_format_is_reported_by_some_record() {
    let router = router();

    // Which `(resourceType, contentType)` pairings the catalog reports, and which record
    // reported each one first, so a failure names a record to look at.
    let mut pairings: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut records = 0_usize;
    for summary in whole_catalog(&router).await {
        let listing_id = text(&summary, "listingId");
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        let mut rows: Vec<(String, Value)> =
            vec![(format!("getListing {listing_id}"), listing.clone())];
        for product in products_of(&router, &listing).await {
            rows.push((
                format!("getProduct {}", text(&product, "productId")),
                product,
            ));
        }
        for (case, record) in &rows {
            for (index, (resource_type, content_type, _label)) in
                reported(record).iter().enumerate()
            {
                assert!(
                    RESOURCE_TYPE_VALUES.contains(&resource_type.as_str())
                        && RESOURCE_CONTENT_TYPE_VALUES.contains(&content_type.as_str()),
                    "case {case} / resources[{index}]: both members must be modelled values, \
                     got ({resource_type:?}, {content_type:?})"
                );
                pairings
                    .entry((resource_type.clone(), content_type.clone()))
                    .or_insert_with(|| format!("{case} / resources[{index}]"));
            }
            records += 1;
        }
    }
    assert!(
        records > 25,
        "case setup: the whole catalog must be read, got {records} records"
    );

    // The cross product of the two domains, which is what the model permits: a pairing no
    // record reports is a classification a client can only ever meet in one format, and makes
    // a `resourceType` derived from `contentType` indistinguishable from the stored one.
    //
    // Source: the `ResourceType` and `ResourceContentType` enums, generated as
    // `RESOURCE_TYPE_VALUES` and `RESOURCE_CONTENT_TYPE_VALUES`.
    for resource_type in RESOURCE_TYPE_VALUES {
        for content_type in RESOURCE_CONTENT_TYPE_VALUES {
            let pairing = ((*resource_type).to_string(), (*content_type).to_string());
            assert!(
                pairings.contains_key(&pairing),
                "case ({resource_type}, {content_type}): the two members are independent, so \
                 some record of the catalog must report that classification in that format, \
                 got {:?}",
                pairings.keys().collect::<Vec<_>>()
            );
        }
    }

    // Stated the other way round, which is the assertion a format-derived classification fails:
    // every format carries both classifications somewhere in the catalog.
    for content_type in RESOURCE_CONTENT_TYPE_VALUES {
        let classifications: BTreeSet<&str> = pairings
            .keys()
            .filter(|(_, format)| format == content_type)
            .map(|(resource_type, _)| resource_type.as_str())
            .collect();
        assert_eq!(
            classifications.len(),
            RESOURCE_TYPE_VALUES.len(),
            "case contentType={content_type}: the classification is not implied by the format, \
             so records reporting that format must report both classifications, got \
             {classifications:?}"
        );
    }
}

/// RULE: the resource list is a property of the stored record and not of the view it is read
/// through, so the listing and the product of a single-record listing report one list — the same
/// elements, in the same order, with the same classification, format and label on each — and a
/// second read of either restates it.
///
/// Rows: every single-product listing of the catalog with its product, spanning every seller
/// that publishes records, both classifications and all four formats; plus a re-read of a
/// sample of them.
#[tokio::test]
async fn one_record_read_two_ways_reports_one_resource_list() {
    let router = router();

    let mut compared = 0_usize;
    let mut formats: BTreeSet<String> = BTreeSet::new();
    let mut re_read = 0_usize;
    for (position, summary) in whole_catalog(&router).await.iter().enumerate() {
        let listing_id = text(summary, "listingId");
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        let products = products_of(&router, &listing).await;
        // A listing of ONE product is one record seen two ways; a listing of several is not, so
        // only the single-product rows are held to one list.
        let [product] = products.as_slice() else {
            continue;
        };
        let product_id = text(product, "productId");
        assert_eq!(
            reported(product),
            reported(&listing),
            "case {listing_id} / {product_id}: one record read as a listing and as a product \
             must report one resource list"
        );
        formats.extend(
            reported(&listing)
                .into_iter()
                .map(|(_, content_type, _)| content_type),
        );
        compared += 1;

        // Held rather than composed per call: a second read restates it, absent labels
        // included. Taken on every fifth row, which keeps the call count bounded.
        if position % 5 == 0 {
            let again = ok(&router, "getProduct", &json!({ "productId": product_id.clone() })).await;
            assert_eq!(
                reported(&again),
                reported(product),
                "case {product_id}: a second read must restate the resources the record holds"
            );
            re_read += 1;
        }
    }

    assert!(
        compared > 10 && re_read > 1,
        "case setup: many single-product records must be compared and some re-read, got \
         {compared} compared and {re_read} re-read"
    );
    assert_eq!(
        formats,
        RESOURCE_CONTENT_TYPE_VALUES
            .iter()
            .map(|value| (*value).to_string())
            .collect::<BTreeSet<String>>(),
        "case the whole catalog: the rows compared must span every modelled content format, got \
         {formats:?}"
    );
}
