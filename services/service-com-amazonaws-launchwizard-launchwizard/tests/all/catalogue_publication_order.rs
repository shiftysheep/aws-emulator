// SPDX-License-Identifier: CC0-1.0

//! Cover for the ORDER the catalogue listing publishes its entries in, driven over HTTP
//! through the same router the production emulator serves with.
//!
//! RULE: the order the listing reports is the order the CATALOGUE publishes its entries in
//! — an order no sort of a member the rows carry reproduces (the entry's name, its display
//! name, the release it is published at, the document published with it, in either
//! direction), and one that does not change between reads. A listing ordered by a reported
//! member answers 200 with a different entry at every position than the service's, so a
//! client that reads the leading entry, or drives a picker from the published order,
//! selects a different workload than it would against AWS.
//!
//! WHICH entry each position carries is `tests/all/
//! catalogue_published_position_and_release.rs` (and the paged comparison in
//! `tests/all/catalogue_published_metadata.rs`); this suite asserts only that the order
//! served is none of the orders a reader might take it to follow, over every such ordering
//! rather than the one an entry moved under.

use serde_json::json;

use crate::catalogue_published_metadata::{PublishedEntry, PUBLISHED_CATALOGUE};
use crate::harness::{catalogue, Harness};

/// The route the model binds the catalogue listing to.
const WORKLOADS_PATH: &str = "/listWorkloads";

/// One ordering a reader might take the catalogue listing to follow: the member of a
/// published row it would sort the entries by.
type SortKey = fn(&PublishedEntry) -> String;

#[tokio::test]
async fn the_served_order_is_none_of_the_orders_derived_from_the_rows() {
    let harness = Harness::new();
    let served = catalogue(&harness).await;
    assert_eq!(
        served.len(),
        PUBLISHED_CATALOGUE.len(),
        "the listing must report one entry per published entry for these rows to span the \
         catalogue, got {served:?}"
    );

    // Rows: one per ordering a client might believe the listing follows, ascending and
    // descending. For each, the order the service SERVES is a different order — so a
    // position cannot be computed from a member a row reports, and only the catalogue's own
    // order states it.
    let derivations: [(&str, SortKey); 4] = [
        ("workloadName", |entry| entry.workload.to_string()),
        ("displayName", |entry| entry.display_name.to_string()),
        ("version", |entry| entry.version.to_string()),
        ("documentationUrl", |entry| {
            entry.documentation_url.unwrap_or_default().to_string()
        }),
    ];
    for (member, key) in derivations {
        let mut sorted: Vec<&PublishedEntry> = PUBLISHED_CATALOGUE.iter().collect();
        sorted.sort_by_key(|entry| key(entry));
        let ascending: Vec<String> = sorted
            .iter()
            .map(|entry| entry.workload.to_string())
            .collect();
        let descending: Vec<String> = ascending.iter().rev().cloned().collect();
        assert_ne!(
            ascending, served,
            "case {member:?} (ascending): the published order must be the catalogue's own \
             rather than the entries sorted by {member}, got {served:?}"
        );
        assert_ne!(
            descending, served,
            "case {member:?} (descending): the published order must be the catalogue's own \
             rather than the entries sorted by {member}, got {served:?}"
        );
    }

    // And the order does not change between reads: a position is a property of the
    // catalogue, not of one call.
    let again = harness.ok("listWorkloads", WORKLOADS_PATH, json!({})).await;
    let repeated: Vec<String> = again["workloads"]
        .as_array()
        .unwrap_or_else(|| panic!("ListWorkloads must report a workloads list, got {again}"))
        .iter()
        .map(|summary| {
            summary["workloadName"]
                .as_str()
                .unwrap_or_else(|| panic!("a catalogue entry must carry workloadName: {summary}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        repeated, served,
        "two reads of the catalogue must report one published order, got {repeated:?} after \
         {served:?}"
    );
}
