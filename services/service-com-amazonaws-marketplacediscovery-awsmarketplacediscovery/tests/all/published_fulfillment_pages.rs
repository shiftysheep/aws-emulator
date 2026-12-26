// SPDX-License-Identifier: CC0-1.0

//! The buyer-facing page a fulfillment option publishes, and the record a fetch of it is
//! answered from.
//!
//! A fulfillment option carries, in two arms of the `FulfillmentOption` union, an address a
//! BUYER follows rather than calls: `SaasFulfillmentOption$fulfillmentUrl` ("The URL of the
//! seller's software registration landing page") and `$launchUrl` ("The URL that a buyer uses
//! to launch the seller's SaaS product"), and
//! `ApiRegistrationWithSellerConfiguration$fulfillmentUrl` ("The URL of the seller's software
//! registration landing page") inside an API option's `accessModels`
//! (`smithy_query(query="shape",shape="SaasFulfillmentOption,ApiFulfillmentOption,ApiRegistrationWithSellerConfiguration")`).
//!
//! The rule under test, which holds for every arm that carries such an address and for every
//! page:
//!
//! 1. the address a fulfillment option publishes is the one its own stored record names, so a
//!    fetch of it is answered HERE from that same stored option — the page restates that
//!    option's own identifier, the product it fulfils and the route it is fulfilled through,
//!    and the address is the same on every read; and
//! 2. an address of the same shape naming a page the record does NOT name is served nothing,
//!    and the answer restates no record — so the presence of a page is a fact of the record
//!    rather than of the path's shape.
//!
//! The rows are every fulfillment option the catalog holds, across the arms that publish an
//! address and the pages they publish. Every request goes through the `MultiServiceRouter`, so
//! the routing table, the modelled read and the served plane are all exercised end to end.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_drilldown::{array, ok, router, text, whole_catalog};
use crate::listing_media_addresses::fetch;

/// The page size the reads below ask for: `maxResults` is bounded at 50
/// (`smithy_query(query="operation",operation="ListFulfillmentOptions")`), which is more
/// options than any product of this catalog offers.
const WHOLE_PAGE: i64 = 50;

/// One address a fulfillment option publishes for a buyer to follow.
#[derive(Debug, Clone)]
struct Published {
    /// The product the read was addressed to.
    product_id: String,
    /// The identifier the service issued for the option that published the address.
    option_id: String,
    /// The route the option is fulfilled through.
    option_type: String,
    /// The human-readable name of that route, which the option reports in
    /// `fulfillmentOptionDisplayName`.
    display_name: String,
    /// The member the address arrived in, named for the assertion messages.
    member: String,
    /// The address itself.
    address: String,
}

/// The union member one element of `fulfillmentOptions` arrived in: "Each element contains
/// exactly one fulfillment option type".
fn union_member(option: &Value) -> (String, Value) {
    let object = option
        .as_object()
        .expect("every element of fulfillmentOptions is a union object");
    let (member, body) = object
        .iter()
        .next()
        .expect("a union element carries exactly one member");
    (member.clone(), body.clone())
}

/// Every buyer-facing address one served fulfillment option publishes.
fn published_pages(product_id: &str, option: &Value) -> Vec<Published> {
    let (arm, body) = union_member(option);
    let option_id = text(&body, "fulfillmentOptionId");
    let option_type = text(&body, "fulfillmentOptionType");
    let display_name = text(&body, "fulfillmentOptionDisplayName");
    let mut addresses: Vec<(String, String)> = Vec::new();
    match arm.as_str() {
        "saasFulfillmentOption" => {
            for member in ["fulfillmentUrl", "launchUrl"] {
                if let Some(address) = body.get(member).and_then(Value::as_str) {
                    addresses.push((member.to_string(), address.to_string()));
                }
            }
        }
        "apiFulfillmentOption" => {
            for model in array(&body, "accessModels") {
                let Some(registration) = model.get("registrationWithSeller") else {
                    continue;
                };
                if let Some(address) = registration.get("fulfillmentUrl").and_then(Value::as_str) {
                    addresses.push((
                        "registrationWithSeller.fulfillmentUrl".to_string(),
                        address.to_string(),
                    ));
                }
            }
        }
        // No other arm of the union declares an address a buyer follows.
        _ => {}
    }
    addresses
        .into_iter()
        .map(|(member, address)| Published {
            product_id: product_id.to_string(),
            option_id: option_id.clone(),
            option_type: option_type.clone(),
            display_name: display_name.clone(),
            member,
            address,
        })
        .collect()
}

/// Every fulfillment option the catalog serves, as `(productId, option)`.
async fn catalog_options(router: &MultiServiceRouter) -> Vec<(String, Value)> {
    let mut options: Vec<(String, Value)> = Vec::new();
    for summary in whole_catalog(router).await {
        for entity in array(&summary, "associatedEntities") {
            let Some(product) = entity.get("product") else {
                continue;
            };
            let product_id = text(product, "productId");
            let page = ok(
                router,
                "listFulfillmentOptions",
                &json!({ "productId": product_id.clone(), "maxResults": WHOLE_PAGE }),
            )
            .await;
            for option in array(&page, "fulfillmentOptions") {
                options.push((product_id.clone(), option));
            }
        }
    }
    assert!(
        !options.is_empty(),
        "case setup: the catalog must hold fulfillment options"
    );
    options
}

/// Every address the catalog's fulfillment options publish.
async fn catalog_published_pages(router: &MultiServiceRouter) -> Vec<Published> {
    let mut published: Vec<Published> = Vec::new();
    for (product_id, option) in catalog_options(router).await {
        published.extend(published_pages(&product_id, &option));
    }
    published
}

/// RULE: every address a fulfillment option publishes is answered here from that option's own
/// stored record — the page restates the option's identifier, the product it fulfils and the
/// route it delivers — and the address does not change between reads.
///
/// Rows: every published address of every fulfillment option in the catalog, spanning the arms
/// that publish one (a SaaS option's registration and launch pages, an API option's
/// registration page under its `registrationWithSeller` access model) and the products of every
/// seeding tier.
#[tokio::test]
async fn every_published_fulfillment_page_is_answered_from_its_own_stored_option() {
    let router = router();
    let published = catalog_published_pages(&router).await;
    assert!(
        !published.is_empty(),
        "case setup: the catalog's fulfillment options must publish an address"
    );

    let mut arms: BTreeSet<String> = BTreeSet::new();
    let mut members: BTreeSet<String> = BTreeSet::new();
    for page in &published {
        let case = format!("{} {} {}", page.product_id, page.option_id, page.member);
        let fetched = fetch(&router, "GET", &page.address).await;
        assert_eq!(
            fetched.status, 200,
            "case {case}: the address {:?} this option published must be served here, got {} \
             ({:?})",
            page.address,
            fetched.status,
            fetched.as_text()
        );
        assert!(
            fetched.content_type.starts_with("text/html"),
            "case {case}: a buyer-facing page is served as a web page, got content type {:?}",
            fetched.content_type
        );
        let document = fetched.as_text();
        for stated in [
            page.option_id.as_str(),
            page.product_id.as_str(),
            page.display_name.as_str(),
        ] {
            assert!(
                document.contains(stated),
                "case {case}: the page must restate {stated:?} off the stored record, got {:?}",
                document
            );
        }

        // What a client asks when it only wants to know the page is there.
        let head = fetch(&router, "HEAD", &page.address).await;
        assert_eq!(
            (head.status, head.body.is_empty()),
            (200, true),
            "case {case}: a HEAD of {:?} answers 200 with no body, got {} ({:?})",
            page.address,
            head.status,
            head.as_text()
        );

        arms.insert(page.option_type.clone());
        members.insert(page.member.clone());
    }

    // A second read of the same catalog: the address is the record's, so it is the same.
    let again = catalog_published_pages(&router).await;
    let addresses: Vec<&str> = published.iter().map(|page| page.address.as_str()).collect();
    let addresses_again: Vec<&str> = again.iter().map(|page| page.address.as_str()).collect();
    assert_eq!(
        addresses_again, addresses,
        "case the whole catalog read twice: a published address is the record's, so a second \
         read publishes the same addresses"
    );

    assert!(
        arms.contains("SAAS") && arms.contains("API"),
        "case setup: the rows must span the arms that publish an address, got {arms:?}"
    );
    assert_eq!(
        members,
        BTreeSet::from([
            "fulfillmentUrl".to_string(),
            "launchUrl".to_string(),
            "registrationWithSeller.fulfillmentUrl".to_string(),
        ]),
        "case setup: the rows must span every member that publishes an address, got {members:?}"
    );
}

/// RULE: an address of the same shape naming a page the option's record does NOT name is
/// served nothing, and the answer restates no record — so a client cannot read a page out of
/// the path's shape.
///
/// The rows are taken from the addresses the catalog actually published: each one with the
/// segment naming the page replaced by the other page of the same plane, which is the address
/// the option would publish for a page its record does not name.
#[tokio::test]
async fn an_address_for_a_page_no_record_names_is_served_nothing() {
    let router = router();
    let published = catalog_published_pages(&router).await;
    let names: BTreeSet<&str> = published.iter().map(|page| page.address.as_str()).collect();

    let mut rows = 0_usize;
    for page in &published {
        let (prefix, served_page) = page
            .address
            .rsplit_once('/')
            .expect("a published address names the page it leads to");
        for other in ["register", "launch", "manage"] {
            if other == served_page {
                continue;
            }
            let assembled = format!("{prefix}/{other}");
            if names.contains(assembled.as_str()) {
                // The record names that page as well, and its own row asserts it is served.
                continue;
            }
            let case = format!("{} {} -> {other}", page.option_id, page.member);
            let fetched = fetch(&router, "GET", &assembled).await;
            assert_ne!(
                fetched.status, 200,
                "case {case}: {assembled:?} names a page no record names, so nothing may be \
                 served for it"
            );
            assert!(
                !fetched.as_text().contains(&page.option_id),
                "case {case}: the answer for a page nothing stands behind must restate no \
                 record, got {:?}",
                fetched.as_text()
            );
            rows += 1;
        }
    }

    assert!(
        rows > 0,
        "case setup: the catalog must hold a record that names one page of the plane and not \
         another, or this suite asserts nothing"
    );
}
