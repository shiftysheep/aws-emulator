// SPDX-License-Identifier: CC0-1.0

//! Cover for the ONE release a service-owned catalogue entry pins its deployment patterns
//! at, driven over HTTP through the same router the production emulator serves with.
//!
//! RULE: a catalogue entry pins exactly one release of its own version line, and every
//! read that reports a deployment pattern of that entry projects that same pinned release
//! on BOTH of its version members — the per-workload pattern listing and the per-pattern
//! read report one record, so a release a client takes out of the listing is the release
//! the pattern read describes and the one a version-pinned deployment can name. A listing
//! and a read that disagree both answer 200 while handing automation a version the rest of
//! the catalogue does not describe.
//!
//! WHICH release each entry is pinned at is the table in
//! `tests/all/catalogue_published_metadata.rs`, and that the pinned release is the newest
//! of the entry's own line is `tests/all/catalogue_published_release_line.rs`; this suite
//! is about the two reads projecting ONE release, asserted over every entry the catalogue
//! publishes and every pattern each of them publishes — entries offering one, two, three,
//! six and eight patterns, pinned on lines of different shapes — rather than the single
//! pattern a report cites.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{catalogue, Harness};

/// The routes the model binds the two deployment-pattern views to.
const PATTERNS_PATH: &str = "/listWorkloadDeploymentPatterns";
/// See [`PATTERNS_PATH`].
const PATTERN_PATH: &str = "/getWorkloadDeploymentPattern";

/// The two members of `WorkloadDeploymentPatternDataSummary` and
/// `WorkloadDeploymentPatternData` that carry a release
/// (`smithy_query(query="shape", shape="WorkloadDeploymentPatternDataSummary,
/// WorkloadDeploymentPatternData")` — both are `@length(min: 5, max: 30)` version names).
const VERSION_MEMBERS: [&str; 2] = ["workloadVersionName", "deploymentPatternVersionName"];

/// A string member of a reported record, required to be present and non-empty.
fn text(case: &str, record: &Value, member: &str) -> String {
    let value = record[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {member} must be reported as text, got {record}"));
    assert!(
        !value.is_empty(),
        "case {case:?}: {member} must not be empty, got {record}"
    );
    value.to_string()
}

/// The deployment-pattern summaries the per-workload listing reports for `workload`.
async fn patterns_of(harness: &Harness, workload: &str) -> Vec<Value> {
    let body = harness
        .ok(workload, PATTERNS_PATH, json!({"workloadName": workload}))
        .await;
    let patterns = body["workloadDeploymentPatterns"]
        .as_array()
        .unwrap_or_else(|| panic!("case {workload:?}: no workloadDeploymentPatterns: {body}"))
        .clone();
    assert!(
        !patterns.is_empty(),
        "case {workload:?}: a published entry must offer at least one deployment pattern, got \
         {body}"
    );
    patterns
}

#[tokio::test]
async fn the_pattern_listing_and_the_pattern_read_project_one_pinned_release_per_entry() {
    let harness = Harness::new();
    let entries = catalogue(&harness).await;
    assert!(
        entries.len() >= 3,
        "the catalogue must publish enough entries for these rows to span it, got {entries:?}"
    );

    let mut pinned_per_entry: Vec<(String, String)> = Vec::new();
    let mut patterns_covered = 0usize;
    for workload in &entries {
        let mut reported: BTreeSet<String> = BTreeSet::new();
        for summary in patterns_of(&harness, workload).await {
            let pattern = text(workload, &summary, "deploymentPatternName");
            let case = format!("{workload}/{pattern}");
            patterns_covered += 1;

            // The summary carries ONE release across its two version members.
            let listed: BTreeSet<String> = VERSION_MEMBERS
                .iter()
                .map(|member| text(&case, &summary, member))
                .collect();
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: expected the listing to report one pinned release on both \
                 version members, got {listed:?}"
            );

            // And so does the per-pattern read, which reports the same record: the release
            // a client took out of the listing is the one the read describes.
            let body = harness
                .ok(
                    &case,
                    PATTERN_PATH,
                    json!({"workloadName": workload, "deploymentPatternName": pattern}),
                )
                .await;
            let read = body["workloadDeploymentPattern"].clone();
            for member in VERSION_MEMBERS {
                let listed_version = text(&case, &summary, member);
                let read_version = text(&case, &read, member);
                assert_eq!(
                    read_version, listed_version,
                    "case {case:?}: expected the pattern read's {member} to be the release the \
                     listing published ({listed_version:?}), got {read_version:?}"
                );
            }
            reported.extend(listed);
        }

        // Every pattern of one entry is pinned at that entry's own release, so a client
        // reading one pattern of an entry reads the release the entry publishes.
        assert_eq!(
            reported.len(),
            1,
            "case {workload:?}: expected one pinned release across the entry's patterns, got \
             {reported:?}"
        );
        let pinned = reported
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {workload:?}: no release was reported"));
        pinned_per_entry.push((workload.clone(), pinned));
    }

    assert!(
        patterns_covered >= entries.len(),
        "every published entry must contribute at least one pattern row, got \
         {patterns_covered} rows over {} entries",
        entries.len()
    );

    // Entries pin independently of each other, so the rows differ in the release they
    // assert rather than all reading one release off a value the catalogue shares.
    let distinct: BTreeSet<&String> = pinned_per_entry
        .iter()
        .map(|(_, pinned)| pinned)
        .collect();
    assert!(
        distinct.len() >= 2,
        "the catalogue must pin a release per entry rather than one shared by all of them, got \
         {pinned_per_entry:?}"
    );
}

#[tokio::test]
async fn reading_a_pattern_leaves_the_release_the_listing_publishes_unchanged() {
    let harness = Harness::new();

    // The catalogue is read-only: a pattern read reports the pinned release without moving
    // it, so a later caller enumerating the catalogue is handed the same release.
    for workload in catalogue(&harness).await {
        let before = patterns_of(&harness, &workload).await;
        for summary in &before {
            let pattern = text(&workload, summary, "deploymentPatternName");
            let case = format!("{workload}/{pattern}");
            harness
                .ok(
                    &case,
                    PATTERN_PATH,
                    json!({"workloadName": workload, "deploymentPatternName": pattern}),
                )
                .await;
        }
        let after = patterns_of(&harness, &workload).await;
        assert_eq!(
            after, before,
            "case {workload:?}: reading the entry's patterns must not change what the listing \
             reports"
        );
    }
}
