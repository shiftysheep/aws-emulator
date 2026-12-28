// SPDX-License-Identifier: CC0-1.0

//! What the request's `truncated` and `scanDuplicates` members do to a
//! `ScanSbom` report, end-to-end over HTTP.
//!
//! The rules under test:
//!
//! * `truncated` — a truncated report says only the ID and the affected
//!   components of each vulnerability: every vulnerability node of every
//!   `outputFormat` carries the advisory id and the components it affects and
//!   nothing else, while the matches themselves are the ones the untruncated
//!   report lists. The member defaults to false, so a request that states
//!   nothing is answered exactly what one stating false is.
//! * `scanDuplicates` — a component the submitted document identifies as a
//!   duplicate of an earlier one, by resolving to the package coordinate that
//!   earlier entry already resolved to, is scanned only when the request asks
//!   for duplicates; the member defaults to false, so a document carrying one
//!   package twice is ruled on once.
//! * Both are part of the identity a repeat of this `@idempotent` scan resolves
//!   against: two requests for ONE document that differ in either are answered
//!   different reports, so neither is a repeat of the other and the store holds
//!   a record for each.
//!
//! The advisory catalog these rows are written against is
//! `src/state.rs::seed_vulnerability_db`.

use super::scan_sbom::{
    affected_by_id, bom, component, emulator, message_count, name_set, post_scan, ruled_on_refs,
    unpurled,
};
use serde_json::{json, Value};
use service_com_amazonaws_inspectorscan_inspectorscan::state::ComAmazonawsInspectorscanInspectorscanState;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The modeled `outputFormat` values — `src/ops/types`' `OUTPUT_FORMAT_VALUES`,
/// generated from the model's `OutputFormat` enum.
const FORMATS: &[&str] = &["INSPECTOR", "INSPECTOR_ALT", "CYCLONE_DX_1_5"];

/// The members a TRUNCATED vulnerability node carries in the Inspector-native
/// forms: the advisory's id and the components it affects.
const TRUNCATED_INSPECTOR_MEMBERS: &[&str] = &["id", "vulnerablePackages"];

/// The members a TRUNCATED vulnerability node carries in the CycloneDX form: the
/// vulnerability's id, the components it affects, and the `bom-ref` that names
/// the node itself inside the answered document.
const TRUNCATED_CYCLONEDX_MEMBERS: &[&str] = &["bom-ref", "id", "affects"];

/// Members an UNTRUNCATED Inspector-native node always states about the
/// vulnerability, none of which a truncated one may carry.
const FULL_INSPECTOR_MEMBERS: &[&str] = &[
    "title",
    "severity",
    "description",
    "source",
    "cwes",
    "vendorCreatedAt",
    "vendorUpdatedAt",
    "inspectorScore",
    "cvss",
];

/// Members an untruncated Inspector-native node states only where the matched
/// advisory record holds the value (the handler reports an absent value by
/// leaving the member out), so a truncated node may not carry them either but an
/// untruncated one need not.
const CONDITIONAL_INSPECTOR_MEMBERS: &[&str] =
    &["epss", "inspectorScoreDetails", "remediation"];

/// The same for the CycloneDX form.
const FULL_CYCLONEDX_MEMBERS: &[&str] = &[
    "source",
    "ratings",
    "cwes",
    "description",
    "published",
    "updated",
    "properties",
];

/// A CycloneDX assembly: a component carrying its own `components[]`.
fn assembly(bom_ref: &str, name: &str, children: Vec<Value>) -> Value {
    json!({
        "type": "application",
        "bom-ref": bom_ref,
        "name": name,
        "version": "1.0.0",
        "components": children,
    })
}

/// The vulnerability nodes a report lists.
fn nodes(report: &Value) -> Vec<Value> {
    report["vulnerabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The member names one node carries.
fn member_names(node: &Value) -> BTreeSet<String> {
    node.as_object()
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// How many scans the store holds.
fn recorded_scans(engine: &Arc<engine::InMemoryEngine>) -> usize {
    let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
    let state = state.lock();
    state.scan_count()
}

/// Documents spanning what truncation generalises over: how many advisories a
/// document matches, whether one advisory covers several components (the node
/// the per-advisory form collapses them into), several ecosystems at once, and a
/// document nothing matched.
fn truncation_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one component matching one advisory",
            bom(vec![component(
                "ref-lodash",
                "lodash",
                "4.17.20",
                "pkg:npm/lodash@4.17.20",
            )]),
        ),
        (
            "two releases of one package, both inside one advisory's range",
            bom(vec![
                component(
                    "ref-log4j-a",
                    "log4j-core",
                    "2.12.1",
                    "pkg:maven/org.apache.logging.log4j/log4j-core@2.12.1",
                ),
                component(
                    "ref-log4j-b",
                    "log4j-core",
                    "2.14.1",
                    "pkg:maven/org.apache.logging.log4j/log4j-core@2.14.1",
                ),
            ]),
        ),
        (
            "three advisories across three ecosystems, beside a clean component",
            bom(vec![
                component("ref-urllib3", "urllib3", "1.26.4", "pkg:pypi/urllib3@1.26.4"),
                component(
                    "ref-gin",
                    "gin",
                    "v1.7.0",
                    "pkg:golang/github.com/gin-gonic/gin@v1.7.0",
                ),
                component("ref-lodash", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-clean", "is-odd", "3.0.1", "pkg:npm/is-odd@3.0.1"),
            ]),
        ),
        (
            "a component no advisory applies to",
            bom(vec![component(
                "ref-clean",
                "lodash",
                "4.17.21",
                "pkg:npm/lodash@4.17.21",
            )]),
        ),
    ]
}

#[tokio::test]
async fn a_truncated_report_carries_only_each_vulnerability_s_id_and_affected_components() {
    for (what, sbom) in truncation_cases() {
        for format in FORMATS {
            let (_engine, router) = emulator();
            let (status, full) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": format, "truncated": false }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {what:?} in {format}: expected HTTP 200, got {status}: {full}"
            );
            let (status, truncated) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": format, "truncated": true }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {what:?} in {format}: expected HTTP 200, got {status}: {truncated}"
            );
            let full = &full["sbom"];
            let truncated = &truncated["sbom"];

            let expected_members = if *format == "CYCLONE_DX_1_5" {
                name_set(TRUNCATED_CYCLONEDX_MEMBERS)
            } else {
                name_set(TRUNCATED_INSPECTOR_MEMBERS)
            };
            for node in nodes(truncated) {
                assert_eq!(
                    member_names(&node),
                    expected_members,
                    "case {what:?} in {format}: a truncated node carries only \
                     {expected_members:?}, got {node}"
                );
            }

            // The untruncated report is what says more about the same
            // vulnerabilities, so every member truncation leaves out is one it
            // carries, and a truncated node states strictly fewer members than
            // the untruncated node for the same vulnerability.
            let dropped = if *format == "CYCLONE_DX_1_5" {
                FULL_CYCLONEDX_MEMBERS
            } else {
                FULL_INSPECTOR_MEMBERS
            };
            for node in nodes(full) {
                let members = member_names(&node);
                for member in dropped {
                    assert!(
                        members.contains(*member),
                        "case {what:?} in {format}: an untruncated node states {member}, got \
                         {node}"
                    );
                }
                assert!(
                    members.is_superset(&expected_members) && members.len() > expected_members.len(),
                    "case {what:?} in {format}: an untruncated node states strictly more than \
                     the truncated {expected_members:?}, got {node}"
                );
            }
            // A member the record may hold no value at is never stated by a
            // truncated node either, whether or not the untruncated one states
            // it.
            if *format != "CYCLONE_DX_1_5" {
                for node in nodes(truncated) {
                    let members = member_names(&node);
                    for member in CONDITIONAL_INSPECTOR_MEMBERS {
                        assert!(
                            !members.contains(*member),
                            "case {what:?} in {format}: a truncated node states no {member}, got \
                             {node}"
                        );
                    }
                }
            }

            // Truncation drops what a node SAYS about a vulnerability, never a
            // match: the same advisories are reported against the same
            // components either way.
            assert_eq!(
                affected_by_id(truncated),
                affected_by_id(full),
                "case {what:?} in {format}: truncation reports the same advisories against the \
                 same components; got {truncated} against {full}"
            );
        }
    }
}

#[tokio::test]
async fn the_alternate_form_carries_vendor_advisories_only_in_an_untruncated_report() {
    for (what, sbom) in truncation_cases() {
        let (_engine, router) = emulator();
        for (truncated, carried) in [(false, true), (true, false)] {
            let (status, response) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": "INSPECTOR_ALT", "truncated": truncated }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {what:?} (truncated={truncated}): expected HTTP 200, got {status}: \
                 {response}"
            );
            for node in nodes(&response["sbom"]) {
                assert_eq!(
                    node.get("vendorAdvisories").is_some(),
                    carried,
                    "case {what:?} (truncated={truncated}): vendorAdvisories is carried on an \
                     INSPECTOR_ALT node exactly when the report is untruncated, got {node}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_request_stating_no_truncation_is_answered_what_one_stating_false_is() {
    for (what, sbom) in truncation_cases() {
        for format in FORMATS {
            let (_engine, router) = emulator();
            let (status, stated) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": format, "truncated": false }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {what:?} in {format}: expected HTTP 200, got {status}: {stated}"
            );
            let (status, unstated) =
                post_scan(&router, &json!({ "sbom": sbom, "outputFormat": format })).await;
            assert_eq!(
                status, 200,
                "case {what:?} in {format}: expected HTTP 200, got {status}: {unstated}"
            );
            assert_eq!(
                stated, unstated,
                "case {what:?} in {format}: the documented default is false, so a request \
                 stating nothing is answered the identical report; got {stated} then {unstated}"
            );
        }
    }
}

/// One row of the duplicate table: a document, the components a scan that was
/// NOT asked for duplicates rules a vulnerability on, the ones a scan that WAS
/// rules on, and how many components each of the two draws no conclusion about.
#[derive(Debug)]
struct DuplicateCase {
    what: &'static str,
    sbom: Value,
    /// Refs the scan assigns (`comp-1`, `comp-2`, …, in document order, parents
    /// before children) that carry a finding when duplicates are skipped.
    ruled_on_without_duplicates: &'static [&'static str],
    /// The same when duplicates are scanned.
    ruled_on_with_duplicates: &'static [&'static str],
    /// `messages[]` entries in each case, i.e. the components the scan looked at
    /// and drew no conclusion about.
    messages_without_duplicates: usize,
    messages_with_duplicates: usize,
}

/// Rows differing along what makes two entries the same package or not: the
/// identical coordinate, the same coordinate spelled differently, the same
/// coordinate under another component name, two releases of one package, two
/// different packages, more than two copies, a repeat of a package nothing can
/// be concluded about, a repeat of a component naming no ecosystem at all, and a
/// repeat below the first level of the component tree.
fn duplicate_cases() -> Vec<DuplicateCase> {
    vec![
        DuplicateCase {
            what: "one package stated twice with the identical coordinate",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-b", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        DuplicateCase {
            // purl writes a distribution namespace in lowercase, so the second
            // entry names the very package the first does.
            what: "one package whose second entry spells its distribution in another case",
            sbom: bom(vec![
                component("ref-a", "openssl", "3.0.6", "pkg:deb/debian/openssl@3.0.6"),
                component("ref-b", "openssl", "3.0.6", "pkg:deb/DEBIAN/openssl@3.0.6"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        DuplicateCase {
            // The coordinate is what names the package; the component's own
            // `name` member does not.
            what: "one coordinate carried under two different component names",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-b", "vendored-lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        DuplicateCase {
            what: "two releases of one package, which are two packages",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-b", "lodash", "4.17.19", "pkg:npm/lodash@4.17.19"),
            ]),
            ruled_on_without_duplicates: &["comp-1", "comp-2"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        DuplicateCase {
            what: "two different packages",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-b", "urllib3", "1.26.4", "pkg:pypi/urllib3@1.26.4"),
            ]),
            ruled_on_without_duplicates: &["comp-1", "comp-2"],
            ruled_on_with_duplicates: &["comp-1", "comp-2"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        DuplicateCase {
            what: "one package stated three times",
            sbom: bom(vec![
                component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-b", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                component("ref-c", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
            ]),
            ruled_on_without_duplicates: &["comp-1"],
            ruled_on_with_duplicates: &["comp-1", "comp-2", "comp-3"],
            messages_without_duplicates: 0,
            messages_with_duplicates: 0,
        },
        DuplicateCase {
            // Nothing is concluded about this package either way, so the
            // difference the flag makes is how many times the scan says so.
            what: "a package the advisory data holds no rule for, stated twice",
            sbom: bom(vec![
                component("ref-a", "is-odd", "3.0.1", "pkg:npm/is-odd@3.0.1"),
                component("ref-b", "is-odd", "3.0.1", "pkg:npm/is-odd@3.0.1"),
            ]),
            ruled_on_without_duplicates: &[],
            ruled_on_with_duplicates: &[],
            messages_without_duplicates: 1,
            messages_with_duplicates: 2,
        },
        DuplicateCase {
            what: "a component naming no ecosystem at all, stated twice",
            sbom: bom(vec![
                unpurled("ref-a", "in-house-widget", "1.0.0"),
                unpurled("ref-b", "in-house-widget", "1.0.0"),
            ]),
            ruled_on_without_duplicates: &[],
            ruled_on_with_duplicates: &[],
            messages_without_duplicates: 1,
            messages_with_duplicates: 2,
        },
        DuplicateCase {
            // The whole component tree is scanned, so the duplicate decision is
            // taken over the whole tree too: the assembly itself is comp-1 and
            // its children follow it.
            what: "one package stated twice inside an assembly",
            sbom: bom(vec![assembly(
                "ref-app",
                "test-assembly",
                vec![
                    component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                    component("ref-b", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
                ],
            )]),
            ruled_on_without_duplicates: &["comp-2"],
            ruled_on_with_duplicates: &["comp-2", "comp-3"],
            // The assembly itself names no package the advisory data rules on.
            messages_without_duplicates: 1,
            messages_with_duplicates: 1,
        },
    ]
}

#[tokio::test]
async fn a_scan_skips_duplicate_components_unless_the_request_asks_for_them() {
    for case in duplicate_cases() {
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
async fn two_requests_for_one_document_that_differ_in_an_option_are_not_repeats() {
    // One document, scanned under every combination of the two flags in one
    // format: each combination is answered its own report, so each mints its own
    // scan identity and leaves its own record — while a repeat of a combination
    // resolves to the identity the first one minted.
    let sbom = bom(vec![
        component("ref-a", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
        component("ref-b", "lodash", "4.17.20", "pkg:npm/lodash@4.17.20"),
    ]);
    let (engine, router) = emulator();
    let mut identities: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for truncated in [false, true] {
        for scan_duplicates in [false, true] {
            let request = json!({
                "sbom": sbom,
                "outputFormat": "INSPECTOR",
                "truncated": truncated,
                "scanDuplicates": scan_duplicates,
            });
            let (status, first) = post_scan(&router, &request).await;
            assert_eq!(
                status, 200,
                "truncated={truncated}, scanDuplicates={scan_duplicates}: expected HTTP 200, \
                 got {status}: {first}"
            );
            let (status, repeat) = post_scan(&router, &request).await;
            assert_eq!(
                status, 200,
                "truncated={truncated}, scanDuplicates={scan_duplicates}: expected HTTP 200, \
                 got {status}: {repeat}"
            );
            assert_eq!(
                first, repeat,
                "truncated={truncated}, scanDuplicates={scan_duplicates}: an @idempotent repeat \
                 of one request answers the identical report; got {first} then {repeat}"
            );
            let scan_id = first["sbom"]["scanId"]
                .as_str()
                .unwrap_or_else(|| panic!("the report names the scan, got {first}"))
                .to_string();
            if let Some(previous) = identities.insert(scan_id.clone(), (truncated, scan_duplicates))
            {
                panic!(
                    "truncated={truncated}, scanDuplicates={scan_duplicates}: expected a scan \
                     identity of its own, got {scan_id} which already answered {previous:?}"
                );
            }
        }
    }
    assert_eq!(
        identities.len(),
        4,
        "each combination of the two flags is answered its own report, so each mints its own \
         identity; got {identities:?}"
    );
    assert_eq!(
        recorded_scans(&engine),
        4,
        "each combination leaves its own record for this document, got {} record(s)",
        recorded_scans(&engine)
    );
}
