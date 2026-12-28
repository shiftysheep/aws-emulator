// SPDX-License-Identifier: CC0-1.0

//! ONE Region-scoped resolution serves every Interconnect call that resolves a PARTNER
//! AVAILABILITY SEARCH.
//!
//! The rule under test: **a stored record of this service belongs to the Region whose
//! endpoint allocated it, and every path that resolves one scopes the store by that one
//! predicate — so the identifier-addressed read, the listing and the `clientToken` a
//! repeated start carries all agree about which searches a request signed for a Region
//! can see, and a request signed for any other Region sees none of them.** This
//! service's endpoints are regional (`smithy_query(query="service_info")` gives
//! `endpointResolution.urlTemplates = https://interconnect.{Region}.{dnsSuffix}`), and
//! the start is documented as sharing "the address, Amazon Web Services Region, and
//! bandwidth in your request" with the queried partners, so the Region a search was
//! started in is part of the record and not of the call that reads it.
//!
//! This suite drives that single predicate through one operation per resolution path —
//! `GetPartnerAvailabilitySearch` (the identifier), `ListPartnerAvailabilitySearches`
//! (the sequence) and `StartPartnerAvailabilitySearch` (the `clientToken` a repeat
//! carries) — and asserts the three agree on every row, which is what one shared
//! predicate buys and what three hand-written comparisons cannot be relied on for. The
//! connection half of the same store is pinned by
//! [`crate::region_scoped_connections`], which drives the same predicate through the
//! operations that resolve a connection.
//!
//! The rows differ along what the rule generalises over: the Region a search is started
//! in (three, none of which is the harness default by accident), the Region the call
//! that resolves it is signed for (every other Region under test, plus one whose
//! endpoint starts nothing at all), the country the searched address names, the
//! `bandwidth` the search is narrowed by (including none), and the `clientToken` the
//! start carried.
//!
//! Nothing here is timed: a search resolves or does not resolve the instant it is
//! started, whatever the clock has since owed its results, so no case here can be
//! decided by how fast the host runs.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::partner_availability::search_not_retrievable_message;

use crate::emulator::{code, message, text, Emulator, DEFAULT_SIGNING_REGION};

/// The modelled shape that says a request named a resource this endpoint does not hold.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The status this service answers a fault in the REQUEST with, the absent-resource
/// shape included (`crate::scaffolded::wire_status`).
const CLIENT_FAULT_STATUS: u16 = 400;

/// The Regions the rows start their searches in: a search belongs to the Region it was
/// started in, so each row's record is reachable through exactly one of these.
const START_REGIONS: [&str; 3] = [DEFAULT_SIGNING_REGION, "eu-west-1", "ap-southeast-2"];

/// A Region no row starts a search in, so its endpoint holds none of them however many
/// the others hold.
const EMPTY_REGION: &str = "sa-east-1";

/// One row: a search to start, and the Region whose endpoint starts it.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// The Region the start is signed for, which is the only Region the search it mints
    /// is resolvable in.
    start_region: &'static str,
    /// `Address$street` the search runs on.
    street: &'static str,
    /// `Address$country`, "the ISO 3166 two-letter or three-letter country code" — the
    /// one member of the address a partner's coverage is decided by, so the rows name
    /// three different ones.
    country: &'static str,
    /// `StartPartnerAvailabilitySearch$bandwidth`, absent on the row that narrows the
    /// search by nothing.
    bandwidth: Option<&'static str>,
    /// The `clientToken` the start carries, which is what a repeated start is resolved
    /// by.
    token: &'static str,
}

/// The table: one search per Region under test, each a different request.
const ROWS: [Row; 3] = [
    Row {
        start_region: START_REGIONS[0],
        street: "2121 Cooperative Way",
        country: "US",
        bandwidth: Some("1Gbps"),
        token: "ic-search-scope-us",
    },
    Row {
        start_region: START_REGIONS[1],
        street: "10 Downing St",
        country: "GBR",
        bandwidth: None,
        token: "ic-search-scope-eu",
    },
    Row {
        start_region: START_REGIONS[2],
        street: "1 Martin Place",
        country: "AU",
        bandwidth: Some("10Gbps"),
        token: "ic-search-scope-ap",
    },
];

/// The request `row` starts its search with: the address it searches, the bandwidth it
/// narrows by, and the token a repeat carries.
fn start_request(row: &Row) -> Value {
    let mut request = Map::new();
    request.insert(
        "address".to_string(),
        json!({
            "street": row.street,
            "locality": "Ashburn",
            "region": "VA",
            "postalCode": "20147",
            "country": row.country,
        }),
    );
    if let Some(bandwidth) = row.bandwidth {
        request.insert("bandwidth".to_string(), json!(bandwidth));
    }
    request.insert("clientToken".to_string(), json!(row.token));
    Value::Object(request)
}

/// `StartPartnerAvailabilitySearch` through the endpoint of `region`, as a
/// `(status, body)` pair.
async fn start_in(emulator: &Emulator, region: &str, request: Value) -> (u16, Value) {
    emulator
        .ic_in(region, "StartPartnerAvailabilitySearch", request)
        .await
}

/// `GetPartnerAvailabilitySearch` through the endpoint of `region`, as a
/// `(status, body)` pair so the absent-resource case is readable.
async fn get_in(emulator: &Emulator, region: &str, id: &str) -> (u16, Value) {
    emulator
        .ic_in(
            region,
            "GetPartnerAvailabilitySearch",
            json!({ "searchIdentifier": id }),
        )
        .await
}

/// Every search identifier the endpoint of `region` lists, the pages walked so the
/// answer is the whole sequence however it is windowed.
async fn listed_in(emulator: &Emulator, region: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = Map::new();
        if let Some(cursor) = &token {
            request.insert("nextToken".to_string(), json!(cursor));
        }
        let (status, body) = emulator
            .ic_in(
                region,
                "ListPartnerAvailabilitySearches",
                Value::Object(request),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {region:?}: expected HTTP 200 from the listing, got {status} with {body:?}"
        );
        for item in body["items"].as_array().cloned().unwrap_or_default() {
            ids.insert(text(&item, "id"));
        }
        match body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return ids,
        }
    }
}

/// The identifier-addressed read, the listing and the `clientToken` replay resolve a
/// started search in exactly the Region it was started in, and in no other — the three
/// paths answering alike for every row because one predicate scopes the store for all of
/// them.
#[tokio::test]
async fn every_search_resolution_scopes_the_store_by_one_predicate() {
    let emulator = Emulator::new();

    // One search per row, started through the endpoint of its own Region.
    let mut started: Vec<(Row, String)> = Vec::new();
    for row in ROWS {
        let (status, body) = start_in(&emulator, row.start_region, start_request(&row)).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected HTTP 200 from the start, got {status} with {body:?}"
        );
        started.push((row, text(&body, "id")));
    }

    let calling_regions: Vec<&str> = START_REGIONS
        .iter()
        .copied()
        .chain(std::iter::once(EMPTY_REGION))
        .collect();

    for (row, id) in &started {
        for calling in &calling_regions {
            let case = format!(
                "a search started in {:?}, resolved through {calling:?}",
                row.start_region
            );
            // The one verdict all three paths are asserted against.
            let visible = *calling == row.start_region;

            // The identifier.
            let (status, body) = get_in(&emulator, calling, id).await;
            if visible {
                assert_eq!(
                    status, 200,
                    "case {case}: expected HTTP 200 from the read, got {status} with {body:?}"
                );
                assert_eq!(
                    text(&body["metadata"], "id"),
                    *id,
                    "case {case}: expected the read to report the search it was asked for"
                );
            } else {
                assert_eq!(
                    status, CLIENT_FAULT_STATUS,
                    "case {case}: expected HTTP {CLIENT_FAULT_STATUS}, got {status} with {body:?}"
                );
                assert!(
                    code(&body).contains(NOT_FOUND_CODE),
                    "case {case}: expected {NOT_FOUND_CODE}, got {:?}",
                    code(&body)
                );
                assert_eq!(
                    message(&body),
                    search_not_retrievable_message(id),
                    "case {case}: expected this service's one wording for a read it cannot serve, got {:?}",
                    message(&body)
                );
            }

            // The sequence.
            let listed = listed_in(&emulator, calling).await;
            assert_eq!(
                listed.contains(id),
                visible,
                "case {case}: expected the listing to report the search only where the read does (visible: {visible}), got {listed:?}"
            );

            // The `clientToken` a repeated start carries: it names the search that token
            // started HERE, so it replays that search where the read resolves it and
            // starts a search of this endpoint's own where it does not — never another
            // endpoint's.
            let (status, replayed) = start_in(&emulator, calling, start_request(row)).await;
            assert_eq!(
                status, 200,
                "case {case}: expected HTTP 200 from the repeated start, got {status} with {replayed:?}"
            );
            let replayed_id = text(&replayed, "id");
            assert_eq!(
                replayed_id == *id,
                visible,
                "case {case}: expected the token to replay the search only where the read resolves it (visible: {visible}), got {replayed_id:?} for {id:?}"
            );

            // Whatever the start answered with is a search of the endpoint that answered
            // it, so the token resolution is scoped rather than refused.
            let (status, read) = get_in(&emulator, calling, &replayed_id).await;
            assert_eq!(
                status, 200,
                "case {case}: expected the search the start answered with to resolve through that endpoint, got {status} with {read:?}"
            );
            assert_eq!(
                text(&read["metadata"], "id"),
                replayed_id,
                "case {case}: expected that endpoint's read to report the search the start answered with"
            );
            assert!(
                listed_in(&emulator, calling).await.contains(&replayed_id),
                "case {case}: expected that endpoint's listing to report the search the start answered with"
            );
        }
    }
}
