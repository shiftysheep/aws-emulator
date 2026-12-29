// SPDX-License-Identifier: CC0-1.0

//! Cover for WHICH release of its own version line a service-owned catalogue entry is
//! published at, driven over HTTP through the same router the production emulator serves
//! with.
//!
//! RULE: a catalogue entry is published at the NEWEST release of its own version line —
//! every deployment-pattern row of that entry carries that one release on both of its
//! version members, the entry's version listing leads with it, no older release of the
//! line stands in for it, and the release a client reads out of the listing resolves in
//! the reads keyed by a version while a release past it resolves nowhere. The releases
//! BEHIND it stay published and keep resolving, so moving an entry's published release
//! forward adds a release to the head of its line rather than stranding the one a client
//! already holds. A listing that
//! publishes a release behind the newest one answers 200 and still hands every follow-up
//! call (the pattern read, the version read, a deployment) a version the catalogue does
//! not publish.
//!
//! The rows are read off the listing itself, so every entry the catalogue publishes is a
//! row and one added to it is covered here without this suite being edited: the
//! applications Launch Wizard deploys itself and the AWS Solutions Library solutions it
//! deploys for their owners, which publish one, two, three, six and eight patterns and
//! version independently of each other, on lines of different shapes (a `1.0.x`
//! application line, an `8.x.y` and a `4.x.y` solution line). The release ordering is
//! asserted over the whole line of every one of those patterns rather than the head of
//! one, and the refusal row is the release one past the published one, which the
//! catalogue carries nothing under.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::catalogue_published_metadata::PUBLISHED_CATALOGUE;
use crate::harness::{catalogue, walk_page_list, Harness};

/// The routes the model binds the catalogue reads to.
const PATTERNS_PATH: &str = "/listWorkloadDeploymentPatterns";
/// See [`PATTERNS_PATH`].
const VERSIONS_PATH: &str = "/listDeploymentPatternVersions";
/// See [`PATTERNS_PATH`].
const VERSION_PATH: &str = "/getDeploymentPatternVersion";

/// The HTTP status and wire error code a version the catalogue publishes nothing under is
/// refused with (`ResourceNotFoundException`, `errorKind: client`, `httpError: 404`).
const NOT_FOUND: u16 = 404;
/// See [`NOT_FOUND`].
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// `DeploymentPatternVersionName`'s modelled length bounds, which every published release
/// name sits inside (`smithy_query(query="shape",
/// shape="DeploymentPatternVersionName,WorkloadVersionName")` — `@length(min: 5, max: 30)`
/// with `@pattern` admitting either an alphanumeric-leading name or a dotted triple of
/// numbers).
const MIN_VERSION_LEN: usize = 5;
/// See [`MIN_VERSION_LEN`].
const MAX_VERSION_LEN: usize = 30;

/// The page size the version line is walked at, so a line longer than one page is still
/// read whole: a size below the shortest line this catalogue publishes. The walk reads
/// every page rather than asserting the token contract — this listing answers a page per
/// examined pass, so a page of its own may be short and still carry a continuation
/// (`tests/all/list_deployment_pattern_version_examined_pass.rs` is the suite that
/// asserts that contract).
const VERSION_PAGE_SIZE: usize = 2;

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

/// `name` as the three numbers a dotted release orders by, or `None` for a release name
/// that is not a dotted triple — the modelled pattern admits an alphanumeric-leading name
/// as well, and such a name states no release order to compare.
fn release(name: &str) -> Option<(u64, u64, u64)> {
    let mut parts = name.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Whether `name` is a name the model admits as a version (see [`MIN_VERSION_LEN`]):
/// inside the length bounds, and either a dotted triple of numbers or a name that starts
/// alphanumeric and carries only alphanumerics and hyphens after it.
fn admitted(name: &str) -> bool {
    let length = (MIN_VERSION_LEN..=MAX_VERSION_LEN).contains(&name.len());
    let dotted = release(name).is_some()
        && name
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    let named = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    length && (dotted || named)
}

/// The release one PAST `name`: the next patch release of a dotted one, which the
/// catalogue publishes nothing under while `name` is its newest release.
fn next_release(name: &str) -> Option<String> {
    let (major, minor, patch) = release(name)?;
    Some(format!("{major}.{minor}.{}", patch + 1))
}

/// The `workloadDeploymentPatterns` the per-workload listing reports for `workload`.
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
        "case {workload:?}: a published entry must offer at least one deployment pattern, \
         got {body}"
    );
    patterns
}

/// The whole version line one pattern publishes, in the order the listing publishes it.
async fn version_line(harness: &Harness, case: &str, workload: &str, pattern: &str) -> Vec<String> {
    let base = json!({"workloadName": workload, "deploymentPatternName": pattern});
    let listed: Vec<Value> = walk_page_list(
        harness,
        case,
        VERSIONS_PATH,
        &base,
        "deploymentPatternVersions",
        &[Some(VERSION_PAGE_SIZE)],
    )
    .await
    .into_iter()
    .flat_map(|page| page.items)
    .collect();
    assert!(
        !listed.is_empty(),
        "case {case:?}: a published pattern must publish at least one version"
    );
    listed
        .iter()
        .map(|summary| text(case, summary, "deploymentPatternVersionName"))
        .collect()
}

#[tokio::test]
async fn every_entry_publishes_the_newest_release_of_its_own_version_line() {
    let harness = Harness::new();
    let entries = catalogue(&harness).await;
    assert!(
        entries.len() >= 3,
        "the catalogue must publish enough entries for these rows to span it, got {entries:?}"
    );

    let mut published_per_entry: Vec<(String, String)> = Vec::new();
    for workload in &entries {
        // Every pattern row of one entry carries ONE release between its two version
        // members, which is the release the entry is published at.
        let mut reported: BTreeSet<String> = BTreeSet::new();
        for summary in patterns_of(&harness, workload).await {
            let pattern = text(workload, &summary, "deploymentPatternName");
            let case = format!("{workload}/{pattern}");
            let workload_version = text(&case, &summary, "workloadVersionName");
            let pattern_version = text(&case, &summary, "deploymentPatternVersionName");
            assert_eq!(
                workload_version, pattern_version,
                "case {case:?}: expected one release between the two version members, got \
                 {workload_version:?} and {pattern_version:?}"
            );
            reported.insert(workload_version.clone());

            // The line this release comes out of: every name in it is a name the model
            // admits, the line is published newest release first, and the release the
            // pattern reports is the GREATEST release the line holds — never one behind
            // it with a newer release still published on the same line.
            let line = version_line(&harness, &case, workload, &pattern).await;
            for name in &line {
                assert!(
                    admitted(name),
                    "case {case:?}: every published version must sit inside \
                     {MIN_VERSION_LEN}..={MAX_VERSION_LEN} characters and the admitted form, \
                     got {name:?} in {line:?}"
                );
            }
            assert!(
                line.contains(&workload_version),
                "case {case:?}: the line must publish the release the pattern reports \
                 ({workload_version:?}), got {line:?}"
            );
            let ranked: Vec<(String, (u64, u64, u64))> = line
                .iter()
                .filter_map(|name| release(name).map(|rank| (name.clone(), rank)))
                .collect();
            let mut descending = ranked.clone();
            descending.sort_by_key(|entry| std::cmp::Reverse(entry.1));
            assert_eq!(
                ranked, descending,
                "case {case:?}: the version line must be published newest release first, got \
                 {line:?}"
            );
            if let Some(reported_rank) = release(&workload_version) {
                for (name, rank) in &ranked {
                    assert!(
                        *rank <= reported_rank,
                        "case {case:?}: expected the newest release of the line to be \
                         published, got {workload_version:?} while the line still publishes \
                         {name:?}"
                    );
                }
                assert_eq!(
                    ranked.first().map(|(name, _)| name.as_str()),
                    Some(workload_version.as_str()),
                    "case {case:?}: expected the published release to lead its line {line:?}, \
                     got {workload_version:?}"
                );
            }
        }

        assert_eq!(
            reported.len(),
            1,
            "case {workload:?}: every pattern of one entry must be published at the entry's \
             own release, got {reported:?}"
        );
        let published = reported
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {workload:?}: no release was reported"));

        // And that release is the one the catalogue publishes THIS entry at, stated per
        // entry in `crate::catalogue_published_metadata::PUBLISHED_CATALOGUE`: the line's
        // own shape says which release is newest, this says which release the catalogue
        // has moved the entry to.
        let stated = PUBLISHED_CATALOGUE
            .iter()
            .find(|entry| entry.workload == workload)
            .map(|entry| entry.version)
            .unwrap_or_else(|| {
                panic!("case {workload:?}: the published catalogue must state this entry")
            });
        assert_eq!(
            published, stated,
            "case {workload:?}: expected the release the catalogue publishes this entry at \
             {stated:?}, got {published:?}"
        );
        published_per_entry.push((workload.clone(), published));
    }

    // Entries version independently of each other: the catalogue publishes a release per
    // entry rather than one release for the whole catalogue, so a client cannot read one
    // entry's release off another's row.
    let distinct: BTreeSet<&String> = published_per_entry
        .iter()
        .map(|(_, published)| published)
        .collect();
    assert!(
        distinct.len() >= 2,
        "the catalogue must publish a release per entry rather than one shared by all of \
         them, got {published_per_entry:?}"
    );
}

#[tokio::test]
async fn the_release_an_entry_publishes_resolves_while_the_one_past_it_resolves_nowhere() {
    let harness = Harness::new();
    for workload in catalogue(&harness).await {
        for summary in patterns_of(&harness, &workload).await {
            let pattern = text(&workload, &summary, "deploymentPatternName");
            let case = format!("{workload}/{pattern}");
            let published = text(&case, &summary, "deploymentPatternVersionName");

            // The release a client took out of the listing is usable in the next call of
            // the discovery flow: the version read resolves it and reports it back.
            let read = harness
                .ok(
                    &case,
                    VERSION_PATH,
                    json!({
                        "workloadName": workload,
                        "deploymentPatternName": pattern,
                        "deploymentPatternVersionName": published,
                    }),
                )
                .await;
            let resolved = read["deploymentPatternVersion"].clone();
            assert_eq!(
                text(&case, &resolved, "deploymentPatternVersionName"),
                published,
                "case {case:?}: the version read must resolve the release the listing \
                 published, got {resolved}"
            );

            // The whole line that release comes out of.
            let line = version_line(&harness, &case, &workload, &pattern).await;

            // Every release BEHIND the published one is still published and still
            // resolves, so moving an entry's published release forward adds a release to
            // the head of the line rather than stranding the one a client already holds.
            assert!(
                line.len() >= 2,
                "case {case:?}: the line must publish a release behind the published one for \
                 this row to assert that it still resolves, got {line:?}"
            );
            for release in &line {
                let read = harness
                    .ok(
                        &format!("{case}@{release}"),
                        VERSION_PATH,
                        json!({
                            "workloadName": workload,
                            "deploymentPatternName": pattern,
                            "deploymentPatternVersionName": release,
                        }),
                    )
                    .await;
                let reported = text(&case, &read["deploymentPatternVersion"], "deploymentPatternVersionName");
                assert_eq!(
                    &reported, release,
                    "case {case:?}: every release the line publishes must resolve and report \
                     itself, got {reported:?} for {release:?}"
                );
            }

            // And the release ONE PAST the published one is a release the catalogue
            // carries nothing under, so it is refused rather than resolving: the entry is
            // published at the newest release the catalogue holds, not at a release the
            // line continues past.
            let Some(past) = next_release(&published) else {
                continue;
            };
            assert!(
                !line.contains(&past),
                "case {case:?}: {past:?} must not be published for the row past the newest \
                 release to assert the refusal, got {line:?}"
            );
            harness
                .refused(
                    &format!("{case}@{past} (one release past the published one)"),
                    VERSION_PATH,
                    json!({
                        "workloadName": workload,
                        "deploymentPatternName": pattern,
                        "deploymentPatternVersionName": past,
                    }),
                    NOT_FOUND,
                    NOT_FOUND_CODE,
                )
                .await;
        }
    }
}
