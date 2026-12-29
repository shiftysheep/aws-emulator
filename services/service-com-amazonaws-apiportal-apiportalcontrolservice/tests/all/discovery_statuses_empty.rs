// SPDX-License-Identifier: CC0-1.0

//! `ListDiscoveryStatuses` over an account that has no discovery status to report.
//!
//! The rule under test: a listing whose input names no resource reports the EMPTY
//! collection — HTTP 200 with its required `items` member present and empty and no
//! `nextToken` — because an empty collection is not a missing resource;
//! `ResourceNotFoundException` is reserved for a resource the request identifies and the
//! service does not hold. `ListDiscoveryStatuses` is `GET /discovery/statuses` with code
//! 200, its only input members are the optional `discoverySource`, `maxResults` and
//! `nextToken` query parameters, and `items` is required
//! (`smithy_query(query="operation", operation="ListDiscoveryStatuses")`).
//!
//! The table spans the class rather than the one request a recording carried: the rows
//! differ in HOW the account came to have no status (nothing ever written, a
//! configuration naming no source, every source removed by a later put, the configuration
//! deleted again, and a filter selecting a source the configuration does not name) and
//! each state is listed under every form of the query parameters — none of them, each
//! `DiscoverySource` the model admits, and `maxResults` at each published bound.

use serde_json::{json, Value};
use service_com_amazonaws_apiportal_apiportalcontrolservice::ops::types::DISCOVERY_SOURCE_VALUES;

use crate::product_harness::{
    list_statuses, put_sources, Answer, Emulator, MAX_RESULTS_MAX, MAX_RESULTS_MIN,
};

/// Assert this listing is the empty collection: 200, `items` present as an empty list,
/// `nextToken` absent so a paginator stops after this one page.
fn assert_empty_listing(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let items = answer.body.get("items").unwrap_or_else(|| {
        panic!(
            "case {case:?}: items is required, so it must be present even when empty, got {:?}",
            answer.body
        )
    });
    assert_eq!(
        items,
        &json!([]),
        "case {case:?}: expected items [], got {items:?}"
    );
    assert!(
        answer.body["nextToken"].is_null(),
        "case {case:?}: an empty listing carries no nextToken, got {:?}",
        answer.body["nextToken"]
    );
}

/// Every form of the operation's query parameters, as `(label, query string)`.
fn query_forms() -> Vec<(String, String)> {
    let mut forms = vec![("no query parameters".to_string(), String::new())];
    for source in DISCOVERY_SOURCE_VALUES {
        forms.push((
            format!("filtered to {source}"),
            format!("discoverySource={source}"),
        ));
    }
    for page_size in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        forms.push((
            format!("at maxResults={page_size}"),
            format!("maxResults={page_size}"),
        ));
    }
    forms.push((
        format!(
            "filtered to {} at maxResults={MAX_RESULTS_MIN}",
            DISCOVERY_SOURCE_VALUES[0]
        ),
        format!(
            "discoverySource={}&maxResults={MAX_RESULTS_MIN}",
            DISCOVERY_SOURCE_VALUES[0]
        ),
    ));
    forms
}

/// An account with no discovery status reports the empty collection, however it came to
/// have none and whatever the listing's query parameters ask for.
#[tokio::test]
async fn the_statuses_listing_reports_the_empty_collection_when_nothing_has_a_status() {
    // How an account comes to have no status: each row seeds one such state.
    let rows: Vec<(&str, Vec<Vec<&str>>, bool)> = vec![
        ("nothing was ever written", Vec::new(), false),
        (
            "a configuration naming no source",
            vec![Vec::new()],
            false,
        ),
        (
            "a put that removed every source",
            vec![DISCOVERY_SOURCE_VALUES.to_vec(), Vec::new()],
            false,
        ),
        (
            "the configuration deleted again",
            vec![vec![DISCOVERY_SOURCE_VALUES[0]]],
            true,
        ),
    ];

    for (case, puts, delete) in rows {
        // One emulator per row: the row's subject is the state THIS row seeded.
        let emulator = Emulator::new();
        for sources in &puts {
            let written = put_sources(&emulator, sources).await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: PutDiscoveryConfiguration({sources:?}) expected 200, got {} \
                 with {:?}",
                written.status, written.body
            );
        }
        if delete {
            let removed = emulator
                .call("DELETE", "/discovery-configuration", &Value::Null)
                .await;
            assert_eq!(
                removed.status, 200,
                "case {case:?}: DeleteDiscoveryConfiguration expected 200, got {} with {:?}",
                removed.status, removed.body
            );
        }

        for (label, query) in query_forms() {
            let answer = list_statuses(&emulator, &query).await;
            assert_empty_listing(&format!("{case}, listed with {label}"), &answer);
        }
    }
}

/// A filter selecting a source the configuration does not name reports the empty
/// collection too, while the sources it does name keep reporting theirs: the empty answer
/// is computed from the store rather than canned.
#[tokio::test]
async fn a_filter_that_selects_no_configured_source_reports_the_empty_collection() {
    let emulator = Emulator::new();
    let configured = DISCOVERY_SOURCE_VALUES[0];
    let written = put_sources(&emulator, &[configured]).await;
    assert_eq!(
        written.status, 200,
        "case \"the put naming one source\": expected 200, got {} with {:?}",
        written.status, written.body
    );

    for source in DISCOVERY_SOURCE_VALUES.iter().skip(1) {
        let answer = list_statuses(&emulator, &format!("discoverySource={source}")).await;
        assert_empty_listing(&format!("filtered to the unconfigured {source}"), &answer);
    }

    let answer = list_statuses(&emulator, &format!("discoverySource={configured}")).await;
    assert_eq!(
        answer.status, 200,
        "case \"filtered to the configured source\": expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.item_strings("discoverySource"),
        vec![configured.to_string()],
        "case \"filtered to the configured source\": expected only {configured}'s status, got \
         {:?}",
        answer.body["items"]
    );
}
