// SPDX-License-Identifier: CC0-1.0

//! Which `components[]` entries a scan reads as ONE package when the two entries
//! spell one release differently, end-to-end over HTTP.
//!
//! The rule under test: the release part of the coordinate two entries are
//! compared by is the release the advisory lookup REDUCES the submitted version
//! to (`src/state.rs::release_key`, i.e. `normalize_version`, the reduction
//! `version_in_range` matches an advisory's bounds against), so two entries that
//! the lookup would rule on identically — one release carried twice under
//! spellings differing only in decorations an advisory's bounds never carry (a
//! `v` prefix, a Debian epoch, a distribution release suffix, an omitted
//! trailing component) — are one package here, while two entries naming
//! different releases stay two packages. `scanDuplicates` therefore defaults to
//! skipping the second spelling, so one package carried twice is ruled on once.
//!
//! The advisory catalog these rows are written against is
//! `src/state.rs::seed_vulnerability_db`.

use super::scan_sbom::{
    bom, component, emulator, message_count, name_set, post_scan, ruled_on_refs, unpurled,
};
use serde_json::{json, Value};
use service_com_amazonaws_inspectorscan_inspectorscan::state::{
    release_key, version_in_range, ComAmazonawsInspectorscanInspectorscanState, ReleaseVersion,
    VersionRange,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The modeled `outputFormat` values — `src/ops/types`' `OUTPUT_FORMAT_VALUES`.
const FORMATS: &[&str] = &["INSPECTOR", "INSPECTOR_ALT", "CYCLONE_DX_1_5"];

/// The finding ids the store recorded for the single scan it holds.
fn recorded_finding_ids(engine: &Arc<engine::InMemoryEngine>) -> Vec<String> {
    let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
    let state = state.lock();
    state
        .scans()
        .into_iter()
        .flat_map(|record| record.finding_ids.clone())
        .collect()
}

/// One row: a document carrying one package twice under two version spellings,
/// and what the two settings of `scanDuplicates` are answered.
#[derive(Debug)]
struct ReleaseSpellingCase {
    what: &'static str,
    sbom: Value,
    /// Refs the scan assigns (`comp-1`, `comp-2`, … in document order) that
    /// carry a finding when duplicates are skipped.
    ruled_on_without_duplicates: &'static [&'static str],
    /// The same when duplicates are scanned.
    ruled_on_with_duplicates: &'static [&'static str],
    /// `messages[]` entries in each case — the components the scan looked at and
    /// drew no conclusion about.
    messages_without_duplicates: usize,
    messages_with_duplicates: usize,
}

/// Rows differing along what the reduction generalises over: a distribution
/// release suffix, a Debian epoch, a `v` prefix, a trailing component the
/// spelling omits, two spellings of two DIFFERENT releases, and versions that
/// reduce to no release at all.
fn release_spelling_cases() -> Vec<ReleaseSpellingCase> {
    vec![
        ReleaseSpellingCase {
            // The distribution release suffix is not part of the upstream
            // release the advisory's bounds name, so both entries are matched
            // against the identical advisory set.
            what: "one release whose second entry carries a distribution release suffix",
            sbom: bom(vec![
                component("ref-a", "openssl", "3.0.6", "pkg:deb/debian/openssl@3.0.6"),
                component(
                    "ref-b",
                    "openssl",
                    "3.0.6-1ubuntu1",
                    "pkg:deb/debian/openssl@3.0.6-1ubuntu1",
                ),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        ReleaseSpellingCase {
            what: "one release whose second entry carries a Debian epoch",
            sbom: bom(vec![
                component("ref-a", "openssl", "3.0.6", "pkg:deb/debian/openssl@3.0.6"),
                component("ref-b", "openssl", "1:3.0.6", "pkg:deb/debian/openssl@1:3.0.6"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        ReleaseSpellingCase {
            what: "one release whose second entry carries a v prefix",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-b", "lodash", "v4.17.20", "pkg:npm/lodash@v4.17.20"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        ReleaseSpellingCase {
            // `4.17` and `4.17.0` are the same release: the reduction pads the
            // omitted component, as the advisory's own bounds are written.
            what: "one release whose second entry omits its trailing component",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.0", "pkg:npm/lodash@4.17.0"),
                component("ref-b", "lodash", "4.17", "pkg:npm/lodash@4.17"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        ReleaseSpellingCase {
            what: "one release carried three times under three spellings",
            sbom: bom(vec![
                component("ref-a", "urllib3", "1.26.4", "pkg:pypi/urllib3@1.26.4"),
                component("ref-b", "urllib3", "v1.26.4", "pkg:pypi/urllib3@v1.26.4"),
                component("ref-c", "urllib3", "1.26.4-1", "pkg:pypi/urllib3@1.26.4-1"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2", "comp-3"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        ReleaseSpellingCase {
            // Decorated spellings of two DIFFERENT releases are two packages:
            // the reduction folds the decorations, never the release.
            what: "two different releases, each carrying a distribution release suffix",
            sbom: bom(vec![
                component(
                    "ref-a",
                    "openssl",
                    "3.0.6-1ubuntu1",
                    "pkg:deb/debian/openssl@3.0.6-1ubuntu1",
                ),
                component(
                    "ref-b",
                    "openssl",
                    "3.0.5-1ubuntu1",
                    "pkg:deb/debian/openssl@3.0.5-1ubuntu1",
                ),
            ]),
            ruled_on_without_duplicates: &["comp-1", "comp-2"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        ReleaseSpellingCase {
            // Neither spelling reduces to a release, so neither names the
            // release the other does: two coordinates, each looked at once.
            what: "two versions naming no release number at all",
            sbom: bom(vec![
                unpurled("ref-a", "in-house-widget", "latest"),
                unpurled("ref-b", "in-house-widget", "main"),
            ]),
            ruled_on_without_duplicates: &[],
            ruled_on_with_duplicates: &[],
            messages_without_duplicates: 2,
            messages_with_duplicates: 2,
        },
        ReleaseSpellingCase {
            // The identical unresolvable spelling is still one coordinate.
            what: "one version naming no release number, stated twice",
            sbom: bom(vec![
                unpurled("ref-a", "in-house-widget", "latest"),
                unpurled("ref-b", "in-house-widget", "latest"),
            ]),
            ruled_on_without_duplicates: &[],
            ruled_on_with_duplicates: &[],
            messages_without_duplicates: 1,
            messages_with_duplicates: 2,
        },
    ]
}

#[tokio::test]
async fn two_spellings_of_one_release_are_one_package_for_the_duplicate_decision() {
    for case in release_spelling_cases() {
        for format in FORMATS {
            let (_engine, router) = emulator();
            for (asked, expected) in [
                (
                    Some(false),
                    (
                        case.ruled_on_without_duplicates,
                        case.messages_without_duplicates,
                    ),
                ),
                // Unset reads as false: the documented default.
                (
                    None,
                    (
                        case.ruled_on_without_duplicates,
                        case.messages_without_duplicates,
                    ),
                ),
                (
                    Some(true),
                    (case.ruled_on_with_duplicates, case.messages_with_duplicates),
                ),
            ] {
                let mut request = json!({ "sbom": case.sbom, "outputFormat": format });
                if let Some(asked) = asked {
                    request["scanDuplicates"] = json!(asked);
                }
                let (status, response) = post_scan(&router, &request).await;
                assert_eq!(
                    status, 200,
                    "case {:?} in {format} (scanDuplicates={asked:?}): expected HTTP 200, got \
                     {status}: {response}",
                    case.what
                );
                let report = &response["sbom"];
                let (refs, messages) = expected;
                assert_eq!(
                    ruled_on_refs(report),
                    name_set(refs),
                    "case {:?} in {format} (scanDuplicates={asked:?}): expected the scan to rule \
                     on {refs:?}, got {report}",
                    case.what
                );
                if *format != "CYCLONE_DX_1_5" {
                    assert_eq!(
                        message_count(report),
                        messages,
                        "case {:?} in {format} (scanDuplicates={asked:?}): expected {messages} \
                         component(s) reported as drawn no conclusion about, got {}",
                        case.what,
                        report["messages"]
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_skipped_duplicate_release_is_counted_and_recorded_once() {
    // The per-advisory totals of a report follow the same decision: an advisory
    // ruled on one package carried twice is counted once, whichever spelling the
    // second entry used.
    let one_release = bom(vec![
        component("ref-a", "openssl", "3.0.6", "pkg:deb/debian/openssl@3.0.6"),
        component(
            "ref-b",
            "openssl",
            "3.0.6-1ubuntu1",
            "pkg:deb/debian/openssl@3.0.6-1ubuntu1",
        ),
    ]);
    let identical = bom(vec![
        component("ref-a", "openssl", "3.0.6", "pkg:deb/debian/openssl@3.0.6"),
        component("ref-b", "openssl", "3.0.6", "pkg:deb/debian/openssl@3.0.6"),
    ]);
    for (what, sbom) in [
        ("two spellings of one release", one_release),
        ("the identical spelling twice", identical),
    ] {
        let (engine, router) = emulator();
        let (status, response) =
            post_scan(&router, &json!({ "sbom": sbom, "outputFormat": "INSPECTOR" })).await;
        assert_eq!(
            status, 200,
            "case {what:?}: expected HTTP 200, got {status}: {response}"
        );
        let report = &response["sbom"];
        assert_eq!(
            report["findingCount"].as_u64(),
            Some(1),
            "case {what:?}: one package carried twice is ruled on once, so the report counts one \
             finding, got {report}"
        );
        assert_eq!(
            report["vulnerability_count"]["high"].as_u64(),
            Some(1),
            "case {what:?}: the per-severity summary counts the advisory once, got {report}"
        );
        assert_eq!(
            report["componentCount"].as_u64(),
            Some(2),
            "case {what:?}: the submitted document still carries two components, got {report}"
        );
        // The stored record describes the report that was answered, so it names
        // the advisory once too.
        assert_eq!(
            recorded_finding_ids(&engine),
            vec!["CVE-2022-3602".to_string()],
            "case {what:?}: the recorded scan names the advisory once, got {:?}",
            recorded_finding_ids(&engine)
        );
    }
}

/// Advisory bounds spanning the shapes the catalog states them in: a fixed
/// release alone, both bounds, and a lower bound with no fix — written around
/// the releases the rows below spell.
const BOUNDS: &[VersionRange] = &[
    VersionRange::before(ReleaseVersion::new(3, 0, 7)),
    VersionRange::between(ReleaseVersion::new(3, 0, 0), ReleaseVersion::new(3, 0, 7)),
    VersionRange::between(ReleaseVersion::new(3, 0, 6), ReleaseVersion::new(3, 0, 7)),
    VersionRange::from(ReleaseVersion::new(3, 0, 6)),
    VersionRange::before(ReleaseVersion::new(4, 17, 21)),
];

#[test]
fn the_release_a_coordinate_is_keyed_by_decides_the_advisory_set_it_matches() {
    // Spellings grouped by the release they name: every spelling of one release
    // must key the same and match the same bounds as its group, and spellings of
    // different releases must key differently.
    let groups: BTreeMap<&str, &[&str]> = BTreeMap::from([
        (
            "3.0.6",
            &["3.0.6", "3.0.6-1ubuntu1", "1:3.0.6", "v3.0.6", "V3.0.6", "3.0.6.el8"][..],
        ),
        ("3.0.5", &["3.0.5", "3.0.5-1ubuntu1", "1:3.0.5"][..]),
        ("4.17.0", &["4.17.0", "4.17", "v4.17.0"][..]),
    ]);
    for (release, spellings) in &groups {
        let expected = release_key(spellings[0]);
        for &spelling in *spellings {
            assert_eq!(
                release_key(spelling),
                expected,
                "case {spelling:?}: every spelling of release {release} keys as that release, got \
                 {:?}",
                release_key(spelling)
            );
            for bounds in BOUNDS {
                assert_eq!(
                    version_in_range(spelling, bounds),
                    version_in_range(spellings[0], bounds),
                    "case {spelling:?} against {bounds:?}: a spelling that keys as release \
                     {release} matches the same advisory bounds as {:?}, got {}",
                    spellings[0],
                    version_in_range(spelling, bounds)
                );
            }
        }
    }
    for (release, spellings) in &groups {
        for (other_release, other_spellings) in &groups {
            if release == other_release {
                continue;
            }
            assert_ne!(
                release_key(spellings[0]),
                release_key(other_spellings[0]),
                "case {release} vs {other_release}: two different releases key as two releases"
            );
        }
    }
    // A version carrying no release number names no release, so two unrelated
    // such versions are not one release while the identical one is.
    assert_ne!(
        release_key("latest"),
        release_key("main"),
        "case \"latest\" vs \"main\": neither names a release, so neither names the release the \
         other does"
    );
    assert_eq!(
        release_key("latest"),
        release_key(" latest "),
        "case \"latest\": the lookup trims the submitted version, so the spellings name one value"
    );
}
