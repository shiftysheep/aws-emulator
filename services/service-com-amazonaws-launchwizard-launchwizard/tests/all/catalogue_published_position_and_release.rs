// SPDX-License-Identifier: CC0-1.0

//! Cover for WHICH entry the catalogue publishes at each position of its listing, with the
//! document published with that entry and the release its deployment patterns are published
//! at, driven over HTTP through the same router the production emulator serves with.
//!
//! RULE: a catalogue read reports the catalogue as the service publishes it — each entry at
//! the POSITION the catalogue publishes it at, carrying the document address published with
//! that entry (its documentation set and its page both), and with every one of its
//! deployment patterns published at the release the catalogue publishes that entry at, on
//! both version members. All three are data of the entry's own row: a position is not an
//! order computed from a member the row carries, a document is not an address built from
//! the entry's name or a sibling's page, and a release is not one value the catalogue
//! shares. A catalogue that answers 200 with the rows in another order, with another
//! publisher's page for an entry, or at a release the entry is not published at sends a
//! discovery client to a different workload, to a page its publisher does not serve, and
//! into `GetWorkloadDeploymentPattern`/`CreateDeployment` with a version the catalogue does
//! not publish — all of it invisible to a status- or type-level check.
//!
//! The rows are the WHOLE published catalogue rather than the one entry a report cites
//! (`crate::catalogue_published_metadata::PUBLISHED_CATALOGUE`, the one table this crate
//! states it in): the applications Launch Wizard deploys itself and the solutions it
//! deploys for their owners, at every position of the listing, documented in guides of
//! three documentation sets (one of them addressed at the guide's root) and published on
//! version lines of several shapes.
//!
//! That the order is not one DERIVED from those rows is `tests/all/
//! catalogue_publication_order.rs`; that each entry's whole version LINE is published
//! newest-first and stays resolvable is `tests/all/catalogue_published_release_line.rs`.

use serde_json::{json, Value};

use crate::catalogue_published_metadata::PUBLISHED_CATALOGUE;
use crate::harness::Harness;

/// The routes the model binds the catalogue reads to.
const WORKLOADS_PATH: &str = "/listWorkloads";
/// See [`WORKLOADS_PATH`].
const PATTERNS_PATH: &str = "/listWorkloadDeploymentPatterns";

/// The host every publisher of this catalogue serves its documentation on.
const DOCUMENTATION_HOST: &str = "https://docs.aws.amazon.com/";

/// A string member of a reported record.
fn text(case: &str, record: &Value, member: &str) -> String {
    record[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {member} must be reported as text, got {record}"))
        .to_string()
}

#[tokio::test]
async fn each_position_carries_the_entry_the_document_and_the_release_the_catalogue_publishes() {
    let harness = Harness::new();
    let body = harness.ok("listWorkloads", WORKLOADS_PATH, json!({})).await;
    let listed = body["workloads"]
        .as_array()
        .unwrap_or_else(|| panic!("ListWorkloads must report a workloads list, got {body}"))
        .clone();
    assert_eq!(
        listed.len(),
        PUBLISHED_CATALOGUE.len(),
        "case \"listWorkloads\": expected one summary per published entry, got {} of {}",
        listed.len(),
        PUBLISHED_CATALOGUE.len()
    );

    // One row per position of the published catalogue, asserted POSITIONALLY: an entry that
    // moves is a divergence at its position rather than a set that still holds the same
    // names.
    for (position, entry) in PUBLISHED_CATALOGUE.iter().enumerate() {
        let case = format!("workloads[{position}]");
        let reported = text(&case, &listed[position], "workloadName");
        assert_eq!(
            reported, entry.workload,
            "case {case:?}: expected the entry published at this position {:?}, got \
             {reported:?}",
            entry.workload
        );

        let document = listed[position]
            .get("documentationUrl")
            .and_then(Value::as_str);
        assert_eq!(
            document, entry.documentation_url,
            "case {case:?}: expected the document published with the entry {:?}, got \
             {document:?}",
            entry.documentation_url
        );
        if let Some(document) = document {
            assert!(
                document.starts_with(DOCUMENTATION_HOST) && !document.contains(char::is_whitespace),
                "case {case:?}: a published document must be absolute on \
                 {DOCUMENTATION_HOST:?}, got {document:?}"
            );
        }

        // Every pattern of the entry at this position is published at that entry's own
        // release, on BOTH version members — the pair a client carries into the pattern
        // read and into a deployment.
        let patterns = harness
            .ok(
                &case,
                PATTERNS_PATH,
                json!({"workloadName": entry.workload}),
            )
            .await;
        let summaries = patterns["workloadDeploymentPatterns"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no workloadDeploymentPatterns: {patterns}"))
            .clone();
        assert_eq!(
            summaries.len(),
            entry.patterns.len(),
            "case {case:?}: expected one summary per published pattern, got {} of {}",
            summaries.len(),
            entry.patterns.len()
        );
        for summary in &summaries {
            let pattern = text(&case, summary, "deploymentPatternName");
            let pattern_case = format!("{}/{pattern}", entry.workload);
            for member in ["workloadVersionName", "deploymentPatternVersionName"] {
                let release = text(&pattern_case, summary, member);
                assert_eq!(
                    release, entry.version,
                    "case {pattern_case:?}: expected {member} to be the release the catalogue \
                     publishes this entry at {:?}, got {release:?}",
                    entry.version
                );
            }
        }
    }
}
