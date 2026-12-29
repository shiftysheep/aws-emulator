// SPDX-License-Identifier: CC0-1.0

//! WHICH ENTITY each of a record's three seller roles names, and what follows the one that
//! sells it.
//!
//! The rule under test: this service models three separate `SellerInformation` members for
//! three different roles — a listing's `publisher` is "[t]he entity who created and published
//! the listing", a product's `manufacturer` "[t]he entity who manufactured the product", and an
//! offer's `sellerOfRecord` "[t]he entity responsible for selling the product under this offer"
//! (`smithy_query(query="shape",shape="ListingSummary,ProductInformation,OfferInformation")`).
//! Who SELLS a product is therefore a property of the offer, not of the record it covers: a
//! manufacturer that reaches buyers through a distributor has records whose offers name that
//! distributor, so the catalog answers offers whose seller of record is the record's own
//! publisher and offers whose seller of record is another entity, and everything an offer's
//! seller decides — the documents that seller filed
//! (`sellerComplianceDocuments`, "[c]ompliance documents provided by the seller") and the
//! `SELLER_OF_RECORD_PROFILE_ID` purchase-option filter ("[o]ne or more seller of record
//! profile identifiers") — follows the offer's own seller rather than the publisher of the
//! record.
//!
//! [`crate::associated_entity_records`] pins that the offer a listing associates is the record
//! its own id resolves to, and
//! [`crate::offer_amendments_and_compliance_documents`] that two offers of one seller report one
//! document set. What neither covers is the role: that the seller an offer names is read off the
//! OFFER, so a record made by one entity and sold by another reports both — which is what a
//! projection answering every role from the record's publisher collapses.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are exercised end to end, and each published document address is fetched the way
//! a client holding one does.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_breadth_and_hierarchy::purchase_options_where;
use crate::catalog_drilldown::{array, ok, router, text};
use crate::listing_media_addresses::fetch;
// The two readers of an offer's seller and of the documents it reports, shared with the suite
// whose subject those documents are.
use crate::offer_amendments_and_compliance_documents::{compliance_documents, seller_profile};

/// How many of the resold offers the document rows below are read over: the whole set is read
/// for the role assertions, and the pages of a sample of it are fetched, which keeps the fetch
/// count bounded while still covering several sellers and several document types.
const SAMPLED_RESOLD: usize = 4;

/// One offer as the catalog answers it: the id, the seller it is sold by, and the sellers that
/// published and made the records it covers.
struct Sold {
    /// The `purchaseOptionId` of the row, which for an `OFFER` row is the offer id.
    offer_id: String,
    /// The `sellerProfileId` the offer reports as its seller of record.
    seller_of_record: String,
    /// The `sellerProfileId` each product the offer covers reports as its manufacturer, and the
    /// publisher of the listing that product belongs to, as `(productId, manufacturer,
    /// publisher)`.
    records: Vec<(String, String, String)>,
}

/// Every `OFFER` purchase option of the catalog with the sellers of the records it covers,
/// asserting on the way that the purchase-option row and the offer's own detail read report ONE
/// seller of record.
async fn sold_records(router: &MultiServiceRouter) -> Vec<Sold> {
    let rows = purchase_options_where(
        router,
        json!([{ "filterType": "PURCHASE_OPTION_TYPE", "filterValues": ["OFFER"] }]),
    )
    .await;
    assert!(
        rows.len() > 2,
        "case setup: the catalog must hold several offers, got {}",
        rows.len()
    );

    let mut sold: Vec<Sold> = Vec::new();
    for row in &rows {
        let offer_id = text(row, "purchaseOptionId");
        let listed = seller_profile(row, "sellerOfRecord");
        assert!(
            !listed.is_empty(),
            "case {offer_id}: an offer names the seller responsible for selling it, got {row}"
        );

        // The same offer read on its own: one record, two views, so the seller cannot differ.
        let detail = ok(router, "getOffer", &json!({ "offerId": offer_id.clone() })).await;
        let stated = seller_profile(&detail, "sellerOfRecord");
        assert_eq!(
            stated, listed,
            "case {offer_id}: the detail read and the purchase-option row must report one \
             seller of record, expected {listed:?}, got {stated:?}"
        );

        let mut records: Vec<(String, String, String)> = Vec::new();
        for entity in array(row, "associatedEntities") {
            let Some(product) = entity.get("product") else {
                continue;
            };
            let product_id = text(product, "productId");
            let product_detail = ok(
                router,
                "getProduct",
                &json!({ "productId": product_id.clone() }),
            )
            .await;
            let manufacturer = seller_profile(&product_detail, "manufacturer");
            assert!(
                !manufacturer.is_empty(),
                "case {product_id}: a product names the entity that made it, got \
                 {product_detail}"
            );
            let listing = ok(
                router,
                "getListing",
                &json!({ "listingId": text(&product_detail, "listingId") }),
            )
            .await;
            records.push((product_id, manufacturer, seller_profile(&listing, "publisher")));
        }
        assert!(
            !records.is_empty(),
            "case {offer_id}: an OFFER purchase option covers at least one product, got {row}"
        );
        sold.push(Sold {
            offer_id,
            seller_of_record: listed,
            records,
        });
    }
    sold
}

/// RULE: the entity an offer names as its seller of record is read off the OFFER, so the catalog
/// answers offers sold by the publisher of the record they cover AND offers sold by another
/// entity on that publisher's behalf — while the record itself keeps naming the entity that
/// published and made it.
///
/// Rows: every `OFFER` purchase option the catalog holds, read as a purchase-option row, as
/// `GetOffer` and through the product and listing it covers; they differ along what the rule
/// generalises over — the seller that published the record, whether that seller sells its own
/// products or sells through a distributor, and the pricing model and visibility of the offer.
#[tokio::test]
async fn an_offer_names_the_entity_responsible_for_selling_it() {
    let router = router();
    let sold = sold_records(&router).await;

    let mut resold = 0_usize;
    let mut sold_by_its_maker = 0_usize;
    for entry in &sold {
        for (product_id, manufacturer, publisher) in &entry.records {
            // The record names the entity that published and made it, whoever sells it.
            assert_eq!(
                publisher, manufacturer,
                "case {}/{product_id}: this catalog's single-product records are published by \
                 the seller that made them, got publisher {publisher:?} and manufacturer \
                 {manufacturer:?}",
                entry.offer_id
            );
            if &entry.seller_of_record == manufacturer {
                sold_by_its_maker += 1;
            } else {
                resold += 1;
            }
        }
    }

    assert!(
        sold_by_its_maker > 0 && resold > 0,
        "case the whole catalog: `sellerOfRecord` names the entity selling the product under \
         the offer and `manufacturer` the entity that made it, so the catalog must answer \
         offers of both kinds, got {sold_by_its_maker} sold by their maker and {resold} sold \
         by another entity, over {} offers",
        sold.len()
    );
}

/// RULE: `SELLER_OF_RECORD_PROFILE_ID` selects purchase options by the seller the OFFER names —
/// so filtering on a distributor's profile answers the options it sells, products it did not
/// make included, and filtering on the maker of those products answers none of them.
///
/// Rows: the seller of record and the manufacturer of every resold offer the catalog holds, each
/// used as a filter value; they differ along what the rule generalises over — which entity the
/// value names and which role it holds for the rows it is held against.
#[tokio::test]
async fn the_seller_of_record_filter_selects_by_the_seller_the_offer_names() {
    let router = router();
    let sold = sold_records(&router).await;

    // The resold offers, as `(offerId, seller of record, the makers of the products it covers)`.
    let resold: Vec<(String, String, BTreeSet<String>)> = sold
        .iter()
        .filter_map(|entry| {
            let makers: BTreeSet<String> = entry
                .records
                .iter()
                .map(|(_, manufacturer, _)| manufacturer.clone())
                .filter(|manufacturer| manufacturer != &entry.seller_of_record)
                .collect();
            (!makers.is_empty()).then(|| {
                (
                    entry.offer_id.clone(),
                    entry.seller_of_record.clone(),
                    makers,
                )
            })
        })
        .collect();
    assert!(
        !resold.is_empty(),
        "case setup: the catalog must answer an offer sold by an entity other than the maker of \
         its product, got none of {} offers",
        sold.len()
    );

    for (offer_id, seller, makers) in &resold {
        let by_seller = purchase_options_where(
            &router,
            json!([{ "filterType": "SELLER_OF_RECORD_PROFILE_ID", "filterValues": [seller] }]),
        )
        .await;
        let selected: Vec<String> = by_seller
            .iter()
            .map(|row| text(row, "purchaseOptionId"))
            .collect();
        assert!(
            selected.contains(offer_id),
            "case SELLER_OF_RECORD_PROFILE_ID={seller}: the offer {offer_id} that seller sells \
             must be selected, got {selected:?}"
        );
        for row in &by_seller {
            let found = text(row, "purchaseOptionId");
            let names = seller_profile(row, "sellerOfRecord");
            assert_eq!(
                &names, seller,
                "case SELLER_OF_RECORD_PROFILE_ID={seller}: row {found} must be sold by the \
                 filtered seller, got {names:?}"
            );
        }

        // The filter is not keyed on the entity that MADE the product: filtering on that entity
        // answers none of the options the distributor sells.
        for maker in makers {
            let by_maker = purchase_options_where(
                &router,
                json!([{ "filterType": "SELLER_OF_RECORD_PROFILE_ID", "filterValues": [maker] }]),
            )
            .await;
            let selected: Vec<String> = by_maker
                .iter()
                .map(|row| text(row, "purchaseOptionId"))
                .collect();
            assert!(
                !selected.contains(offer_id),
                "case SELLER_OF_RECORD_PROFILE_ID={maker}: {maker} made the product the offer \
                 {offer_id} covers but does not sell it, so the offer must not be selected, got \
                 {selected:?}"
            );
            for row in &by_maker {
                let found = text(row, "purchaseOptionId");
                let names = seller_profile(row, "sellerOfRecord");
                assert_eq!(
                    &names, maker,
                    "case SELLER_OF_RECORD_PROFILE_ID={maker}: row {found} must be sold by the \
                     filtered seller, got {names:?}"
                );
            }
        }
    }
}

/// The documents one offer reports: each as `(countryCode, documentType, value)`, and the empty
/// list for an offer carrying no map at all.
type Documents = Vec<(String, String, String)>;

/// One resold offer: its id, the seller that sells it, the makers of the products it covers and
/// the documents it reports.
struct Resold {
    offer_id: String,
    seller_of_record: String,
    makers: BTreeSet<String>,
    documents: Documents,
}

/// The documents an offer reports, projected onto the triples this suite orders and compares,
/// and the empty list for an offer carrying no map at all.
///
/// The map itself is read by the shared [`compliance_documents`]; this is the comparable form of
/// it, which a `serde_json::Value` is not.
fn document_rows(offer: &Value) -> Documents {
    compliance_documents(offer)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(country_code, documents)| {
            documents
                .into_iter()
                .map(|document| {
                    (
                        country_code.clone(),
                        text(&document, "documentType"),
                        text(&document, "value"),
                    )
                })
                .collect::<Documents>()
        })
        .collect()
}

/// RULE: the compliance documents an offer reports are the ones ITS SELLER OF RECORD filed — so
/// an offer a distributor sells reports the distributor's filings rather than those of the
/// entity that made the product (which for this catalog's distributors filed none), two offers
/// of one seller report one set, and each document's page names the seller that filed it.
///
/// Rows: every `OFFER` purchase option of the catalog, grouped by the seller each names, with
/// the pages of a sample of the resold ones fetched; they differ along what the rule generalises
/// over — the seller of record, whether that seller is the maker of the product, and how many
/// documents it filed.
#[tokio::test]
async fn an_offers_documents_are_filed_by_the_seller_that_sells_it() {
    let router = router();
    let sold = sold_records(&router).await;

    // What each seller of record's offers report, and which offers are resold.
    let mut filed: BTreeMap<String, (String, Documents)> = BTreeMap::new();
    let mut resold: Vec<Resold> = Vec::new();
    for entry in &sold {
        let offer = ok(
            &router,
            "getOffer",
            &json!({ "offerId": entry.offer_id.clone() }),
        )
        .await;
        let documents = document_rows(&offer);
        match filed.get(&entry.seller_of_record) {
            Some((held, expected)) => assert_eq!(
                &documents, expected,
                "case {}: the documents an offer reports are its seller {}'s, which {held} \
                 reports as {expected:?}, got {documents:?}",
                entry.offer_id, entry.seller_of_record
            ),
            None => {
                filed.insert(
                    entry.seller_of_record.clone(),
                    (entry.offer_id.clone(), documents.clone()),
                );
            }
        }
        let makers: BTreeSet<String> = entry
            .records
            .iter()
            .map(|(_, manufacturer, _)| manufacturer.clone())
            .filter(|manufacturer| manufacturer != &entry.seller_of_record)
            .collect();
        if !makers.is_empty() {
            resold.push(Resold {
                offer_id: entry.offer_id.clone(),
                seller_of_record: entry.seller_of_record.clone(),
                makers,
                documents,
            });
        }
    }

    assert!(
        filed.len() > 2,
        "case setup: the catalog's offers must be sold by several sellers, got {:?}",
        filed.keys().collect::<Vec<&String>>()
    );
    assert!(
        !resold.is_empty(),
        "case setup: the catalog must answer an offer sold by an entity other than the maker of \
         its product, got none of {} offers",
        sold.len()
    );
    // The member is not one set every offer repeats: the catalog's sellers filed differing sets,
    // the empty one among them.
    let sets: BTreeSet<&Documents> = filed.values().map(|(_, documents)| documents).collect();
    assert!(
        sets.len() > 1,
        "case the whole catalog: the documents an offer reports follow the seller that filed \
         them, so its sellers must report differing sets, got {sets:?}"
    );

    // Every entity that published or made a record of this catalog: a seller of record that is
    // none of them cannot have had its documents read off a record.
    let record_sellers: BTreeSet<&String> = sold
        .iter()
        .flat_map(|entry| entry.records.iter())
        .flat_map(|(_, manufacturer, publisher)| [manufacturer, publisher])
        .collect();

    for Resold {
        offer_id,
        seller_of_record: seller,
        makers,
        documents,
    } in resold.iter().step_by((resold.len() / SAMPLED_RESOLD).max(1))
    {
        // The seller that SELLS the offer filed documents, and the makers of its products filed
        // none: an offer whose documents were read off the record it covers rather than off its
        // own seller would report no map at all.
        assert!(
            !documents.is_empty(),
            "case {offer_id}: its seller of record {seller} filed compliance documents while the \
             makers {makers:?} of its products filed none, so the offer must report the seller's, \
             got none"
        );
        assert!(
            !record_sellers.contains(seller),
            "case {offer_id}: {seller} publishes no record of this catalog, so the documents it \
             filed cannot be read off one, got it among {record_sellers:?}"
        );
        for (country_code, document_type, value) in documents {
            let fetched = fetch(&router, "GET", value).await;
            assert_eq!(
                fetched.status, 200,
                "case {offer_id} {country_code}/{document_type}: the address {value:?} the \
                 offer published must be served here, got {}",
                fetched.status
            );
            let served = fetched.as_text();
            assert!(
                served.contains(seller),
                "case {offer_id} {country_code}/{document_type}: the page must name the seller \
                 {seller} that filed the document, got {served:?}"
            );
            for maker in makers {
                assert!(
                    !served.contains(maker),
                    "case {offer_id} {country_code}/{document_type}: {maker} made the product \
                     but filed nothing here, so its profile may not appear on the page, got \
                     {served:?}"
                );
            }
        }
    }
}
