// SPDX-License-Identifier: CC0-1.0

//! What the request's `useVendorAdvisories` member does to a `ScanSbom` report,
//! end-to-end over HTTP.
//!
//! The rules under test:
//!
//! * a vulnerability in a package built by a distribution that maintains its own
//!   security stream is published twice — by the vulnerability database that
//!   assigned it an id and by that distribution's vendor, under the vendor's own
//!   advisory id — and `useVendorAdvisories` says which of the two publications
//!   the report NAMES the vulnerability by: the vendor's where the matched
//!   advisory holds one, and the database's otherwise;
//! * the member defaults to false, so a request that states nothing is answered
//!   exactly what one stating false is, and a package whose vendor published no
//!   advisory is named by the database id whatever the request asked (the member
//!   applies "when available");
//! * whichever publication names a vulnerability, the report names it
//!   CONSISTENTLY: the node's own `source`, the vendor-advisory entry the
//!   `INSPECTOR_ALT` form carries and the ids the audit record says the scan
//!   reported all state that one publication;
//! * the member is part of the identity a repeat of this `@idempotent` scan
//!   resolves against, because a request that would be answered a differently
//!   named report is not a repeat of this one.
//!
//! The advisory catalog these rows are written against is
//! `src/state.rs::seed_vulnerability_db`, read out of the SAME store the handler
//! answers from, so every expectation is the record's own publication rather
//! than a second copy of it.

use super::scan_inspector_alt_form::node_for;
use super::scan_sbom::{bom, component, emulator, post_scan};
use serde_json::{json, Value};
use service_com_amazonaws_inspectorscan_inspectorscan::state::{
    ComAmazonawsInspectorscanInspectorscanState, VulnRecord,
};
use std::sync::Arc;

/// The modeled `outputFormat` values — `src/ops/types`' `OUTPUT_FORMAT_VALUES`,
/// generated from the model's `OutputFormat` enum.
const FORMATS: &[&str] = &["INSPECTOR", "INSPECTOR_ALT", "CYCLONE_DX_1_5"];

/// The format that answers the submitted CycloneDX document augmented with the
/// scan — the one whose node names its publisher as an object.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// The format whose node carries the vendor-advisory entry.
const PER_ADVISORY_FORMAT: &str = "INSPECTOR_ALT";

/// The form the distribution whose packages this catalog covers publishes its
/// advisory ids under, and the page it publishes them at: Amazon Linux 2023
/// announces each fix as `ALAS2023-<year>-<serial>` at
/// `https://alas.aws.amazon.com/AL2023/…`. Written out here, independently of
/// what the store holds, so a catalog that stopped using the vendor's own
/// published form is caught rather than mirrored.
const VENDOR_ADVISORY_ID_PREFIX: &str = "ALAS2023-";
const VENDOR_ADVISORY_PAGE_PREFIX: &str = "https://alas.aws.amazon.com/AL2023/";

/// One row: a component that matches exactly one advisory of the catalog, and
/// the coordinate that advisory is recorded under.
#[derive(Debug)]
struct Case {
    what: &'static str,
    /// The component the document carries.
    bom_ref: &'static str,
    name: &'static str,
    version: &'static str,
    purl: &'static str,
    /// The record the component matches, by the coordinate it is keyed under
    /// plus its vulnerability-database id.
    cve: &'static str,
    package_type: &'static str,
    distribution: Option<&'static str>,
    package_name: &'static str,
    /// Whether the catalog holds a vendor publication for that record — asserted
    /// against the store, so a row can never silently stop covering what it is
    /// here for.
    has_vendor_advisory: bool,
}

/// Rows differing along what the rule generalises over: a package whose vendor
/// publishes its own advisories, a second such package in the same distribution,
/// the SAME vulnerability in another distribution's build (which publishes none
/// of its own), a distribution-scoped package whose vendor publishes none, and a
/// package of an ecosystem that has no distribution at all.
fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "a package of a distribution that publishes its own advisories",
            bom_ref: "ref-curl",
            name: "curl",
            version: "8.1.2",
            purl: "pkg:rpm/amzn/curl@8.1.2",
            cve: "CVE-2023-38545",
            package_type: "rpm",
            distribution: Some("amzn"),
            package_name: "curl",
            has_vendor_advisory: true,
        },
        Case {
            what: "a second package of that distribution",
            bom_ref: "ref-glibc-amzn",
            name: "glibc",
            version: "2.36",
            purl: "pkg:rpm/amzn/glibc@2.36",
            cve: "CVE-2023-4911",
            package_type: "rpm",
            distribution: Some("amzn"),
            package_name: "glibc",
            has_vendor_advisory: true,
        },
        Case {
            what: "the same vulnerability in another distribution's build of the package",
            bom_ref: "ref-glibc-redhat",
            name: "glibc",
            version: "2.36",
            purl: "pkg:rpm/redhat/glibc@2.36",
            cve: "CVE-2023-4911",
            package_type: "rpm",
            distribution: Some("redhat"),
            package_name: "glibc",
            has_vendor_advisory: false,
        },
        Case {
            what: "a distribution-scoped package whose vendor published no advisory",
            bom_ref: "ref-openssl",
            name: "openssl",
            version: "3.0.6",
            purl: "pkg:deb/debian/openssl@3.0.6",
            cve: "CVE-2022-3602",
            package_type: "deb",
            distribution: Some("debian"),
            package_name: "openssl",
            has_vendor_advisory: false,
        },
        Case {
            what: "a package of an ecosystem no distribution scopes",
            bom_ref: "ref-lodash",
            name: "lodash",
            version: "4.17.20",
            purl: "pkg:npm/lodash@4.17.20",
            cve: "CVE-2021-23337",
            package_type: "npm",
            distribution: None,
            package_name: "lodash",
            has_vendor_advisory: false,
        },
    ]
}

impl Case {
    /// The one-component document this row scans.
    fn sbom(&self) -> Value {
        bom(vec![component(
            self.bom_ref,
            self.name,
            self.version,
            self.purl,
        )])
    }

    /// The record the store holds for this row's coordinate and advisory id.
    fn record(&self, engine: &Arc<engine::InMemoryEngine>) -> VulnRecord {
        let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
        let state = state.lock();
        let record = state
            .vulnerability_db
            .iter()
            .find(|record| {
                record.cve_id == self.cve
                    && record.package_type == self.package_type
                    && record.distribution.as_deref() == self.distribution
                    && record.package_name == self.package_name
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the store holds an advisory for {} at {:?}",
                    self.what, self.cve, self.purl
                )
            })
            .clone();
        assert_eq!(
            record.vendor_advisory.is_some(),
            self.has_vendor_advisory,
            "case {:?}: expected the catalog to hold a vendor publication = {}, got {:?}",
            self.what,
            self.has_vendor_advisory,
            record.vendor_advisory
        );
        record
    }
}

/// The publication a report must name a match of `record` by when the request
/// asked `use_vendor_advisories`: the id, the publisher, and the page that
/// publisher published it at.
fn expected_publication(
    record: &VulnRecord,
    use_vendor_advisories: bool,
) -> (String, String, Option<String>) {
    match (&record.vendor_advisory, use_vendor_advisories) {
        (Some(vendor), true) => (vendor.id.clone(), vendor.source.clone(), vendor.url.clone()),
        _ => (
            record.cve_id.clone(),
            record.source.clone(),
            record.source_url.clone(),
        ),
    }
}

/// The other publication of the same record — the one the report must NOT name
/// the vulnerability by. `None` when the record holds only one.
fn other_id(record: &VulnRecord, use_vendor_advisories: bool) -> Option<String> {
    let vendor = record.vendor_advisory.as_ref()?;
    Some(if use_vendor_advisories {
        record.cve_id.clone()
    } else {
        vendor.id.clone()
    })
}

/// The publisher a node names, read where the form states it: an object with a
/// `name` in the CycloneDX document, a bare string in the Inspector-native forms.
fn node_publisher<'n>(node: &'n Value, format: &str) -> Option<&'n str> {
    if format == CYCLONEDX_FORMAT {
        node["source"]["name"].as_str()
    } else {
        node["source"].as_str()
    }
}

/// The vulnerability nodes a report lists.
fn nodes(report: &Value) -> Vec<Value> {
    report["vulnerabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The ids a report lists its vulnerability nodes under, in report order.
fn reported_ids(report: &Value) -> Vec<String> {
    nodes(report)
        .iter()
        .map(|node| node["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The ids the single recorded scan says it reported, in its order.
fn recorded_ids(engine: &Arc<engine::InMemoryEngine>) -> Vec<Vec<String>> {
    let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
    let state = state.lock();
    state
        .scans()
        .iter()
        .map(|record| record.finding_ids.clone())
        .collect()
}

/// A `ScanSbom` request for `sbom` in `format`, stating `useVendorAdvisories`
/// only where `asked` is `Some` — an unstated member is how the documented
/// default is exercised.
fn request(sbom: &Value, format: &str, asked: Option<bool>) -> Value {
    let mut request = json!({ "sbom": sbom, "outputFormat": format });
    if let Some(asked) = asked {
        request["useVendorAdvisories"] = json!(asked);
    }
    request
}

#[tokio::test]
async fn a_report_names_a_vulnerability_by_the_publication_the_request_asked_for() {
    for case in cases() {
        for format in FORMATS {
            let (engine, router) = emulator();
            let record = case.record(&engine);
            let sbom = case.sbom();
            for asked in [None, Some(false), Some(true)] {
                let use_vendor_advisories = asked.unwrap_or(false);
                let (expected_id, expected_source, expected_page) =
                    expected_publication(&record, use_vendor_advisories);
                let label = format!(
                    "{:?} in {format} (useVendorAdvisories={asked:?})",
                    case.what
                );
                let (status, response) =
                    post_scan(&router, &request(&sbom, format, asked)).await;
                assert_eq!(
                    status, 200,
                    "case {label}: expected HTTP 200, got {status}: {response}"
                );
                let report = &response["sbom"];
                assert_eq!(
                    reported_ids(report),
                    vec![expected_id.clone()],
                    "case {label}: expected the report to name the vulnerability \
                     {expected_id:?}, got {report}"
                );
                let node = node_for(report, &expected_id).unwrap_or_else(|| {
                    panic!("case {label}: expected a node for {expected_id:?}, got {report}")
                });
                assert_eq!(
                    node_publisher(node, format),
                    Some(expected_source.as_str()),
                    "case {label}: expected the node to name the publisher \
                     {expected_source:?}, got {node}"
                );
                if *format == CYCLONEDX_FORMAT {
                    assert_eq!(
                        node["source"]["url"].as_str(),
                        expected_page.as_deref(),
                        "case {label}: expected the node to name the page \
                         {expected_page:?} that publisher published it at, got {node}"
                    );
                }
                if *format == PER_ADVISORY_FORMAT {
                    let entries = node["vendorAdvisories"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    assert_eq!(
                        entries.len(),
                        1,
                        "case {label}: expected one vendor-advisory entry, got {node}"
                    );
                    assert_eq!(
                        entries[0]["id"].as_str(),
                        Some(expected_id.as_str()),
                        "case {label}: expected the vendor-advisory entry to state \
                         {expected_id:?}, got {}",
                        entries[0]
                    );
                    assert_eq!(
                        entries[0]["source"].as_str(),
                        Some(expected_source.as_str()),
                        "case {label}: expected the vendor-advisory entry to name \
                         {expected_source:?}, got {}",
                        entries[0]
                    );
                }
                // The publication that was NOT asked for names nothing in the
                // report: one vulnerability is reported once, under one id.
                if let Some(other) = other_id(&record, use_vendor_advisories) {
                    assert!(
                        node_for(report, &other).is_none(),
                        "case {label}: expected no node named {other:?}, got {report}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_truncated_report_names_the_vulnerability_by_the_same_publication() {
    for case in cases() {
        for format in FORMATS {
            let (engine, router) = emulator();
            let record = case.record(&engine);
            let sbom = case.sbom();
            for use_vendor_advisories in [false, true] {
                let (expected_id, _, _) = expected_publication(&record, use_vendor_advisories);
                let label = format!(
                    "{:?} in {format} (truncated, useVendorAdvisories={use_vendor_advisories})",
                    case.what
                );
                let (status, response) = post_scan(
                    &router,
                    &json!({
                        "sbom": sbom,
                        "outputFormat": format,
                        "truncated": true,
                        "useVendorAdvisories": use_vendor_advisories,
                    }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {label}: expected HTTP 200, got {status}: {response}"
                );
                assert_eq!(
                    reported_ids(&response["sbom"]),
                    vec![expected_id.clone()],
                    "case {label}: expected the truncated report to name the vulnerability \
                     {expected_id:?}, got {}",
                    response["sbom"]
                );
            }
        }
    }
}

#[tokio::test]
async fn a_request_stating_no_vendor_advisories_is_answered_what_one_stating_false_is() {
    for case in cases() {
        for format in FORMATS {
            let (_engine, router) = emulator();
            let sbom = case.sbom();
            let (status, stated) =
                post_scan(&router, &request(&sbom, format, Some(false))).await;
            assert_eq!(
                status, 200,
                "case {:?} in {format}: expected HTTP 200, got {status}: {stated}",
                case.what
            );
            let (status, unstated) = post_scan(&router, &request(&sbom, format, None)).await;
            assert_eq!(
                status, 200,
                "case {:?} in {format}: expected HTTP 200, got {status}: {unstated}",
                case.what
            );
            assert_eq!(
                stated, unstated,
                "case {:?} in {format}: the documented default is false, so a request stating \
                 nothing is answered the identical report; got {stated} then {unstated}",
                case.what
            );
        }
    }
}

#[tokio::test]
async fn a_package_with_no_vendor_publication_is_reported_the_same_either_way() {
    for case in cases().into_iter().filter(|case| !case.has_vendor_advisory) {
        for format in FORMATS {
            let (engine, router) = emulator();
            // The row is covering a record the catalog holds no vendor
            // publication for, which is what makes the member a no-op here.
            case.record(&engine);
            let sbom = case.sbom();
            let (status, without) =
                post_scan(&router, &request(&sbom, format, Some(false))).await;
            assert_eq!(
                status, 200,
                "case {:?} in {format}: expected HTTP 200, got {status}: {without}",
                case.what
            );
            let (status, with) = post_scan(&router, &request(&sbom, format, Some(true))).await;
            assert_eq!(
                status, 200,
                "case {:?} in {format}: expected HTTP 200, got {status}: {with}",
                case.what
            );
            assert_eq!(
                nodes(&without["sbom"]),
                nodes(&with["sbom"]),
                "case {:?} in {format}: a vulnerability no vendor published an advisory for is \
                 reported identically whether or not vendor advisory ids were asked for; got \
                 {} then {}",
                case.what,
                without["sbom"]["vulnerabilities"],
                with["sbom"]["vulnerabilities"]
            );
        }
    }
}

#[tokio::test]
async fn the_record_says_the_scan_reported_the_ids_the_report_named() {
    for case in cases() {
        for format in FORMATS {
            for use_vendor_advisories in [false, true] {
                let (engine, router) = emulator();
                case.record(&engine);
                let label = format!(
                    "{:?} in {format} (useVendorAdvisories={use_vendor_advisories})",
                    case.what
                );
                let (status, response) = post_scan(
                    &router,
                    &request(&case.sbom(), format, Some(use_vendor_advisories)),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {label}: expected HTTP 200, got {status}: {response}"
                );
                assert_eq!(
                    recorded_ids(&engine),
                    vec![reported_ids(&response["sbom"])],
                    "case {label}: the record lists the ids the response named, got {}",
                    response["sbom"]["vulnerabilities"]
                );
            }
        }
    }
}

#[tokio::test]
async fn two_requests_for_one_document_that_differ_in_the_member_are_not_repeats() {
    let case = &cases()[0];
    let (engine, router) = emulator();
    let record = case.record(&engine);
    let sbom = case.sbom();
    let mut answers: Vec<(bool, String, Vec<String>)> = Vec::new();
    for use_vendor_advisories in [false, true] {
        let asked = Some(use_vendor_advisories);
        let (status, first) = post_scan(&router, &request(&sbom, "INSPECTOR", asked)).await;
        assert_eq!(
            status, 200,
            "useVendorAdvisories={use_vendor_advisories}: expected HTTP 200, got {status}: \
             {first}"
        );
        let (status, repeat) = post_scan(&router, &request(&sbom, "INSPECTOR", asked)).await;
        assert_eq!(
            status, 200,
            "useVendorAdvisories={use_vendor_advisories}: expected HTTP 200, got {status}: \
             {repeat}"
        );
        assert_eq!(
            first, repeat,
            "useVendorAdvisories={use_vendor_advisories}: an @idempotent repeat of one request \
             answers the identical report; got {first} then {repeat}"
        );
        let scan_id = first["sbom"]["scanId"]
            .as_str()
            .unwrap_or_else(|| panic!("the report names the scan, got {first}"))
            .to_string();
        answers.push((
            use_vendor_advisories,
            scan_id,
            reported_ids(&first["sbom"]),
        ));
    }
    let (_, without_id, without_ids) = &answers[0];
    let (_, with_id, with_ids) = &answers[1];
    assert_ne!(
        without_id, with_id,
        "the two states are answered different reports, so each mints its own scan identity; \
         got {without_id} twice"
    );
    assert_ne!(
        without_ids, with_ids,
        "case {:?}: the two states name the vulnerability differently, got {without_ids:?} \
         both times",
        case.what
    );
    let vendor = record
        .vendor_advisory
        .as_ref()
        .unwrap_or_else(|| panic!("case {:?}: the catalog holds a vendor publication", case.what));
    assert_eq!(
        with_ids,
        &vec![vendor.id.clone()],
        "case {:?}: expected the vendor-named report to state {:?}, got {with_ids:?}",
        case.what,
        vendor.id
    );
    assert_eq!(
        recorded_ids(&engine).len(),
        2,
        "each state leaves its own record for this document, got {:?}",
        recorded_ids(&engine)
    );
}

#[tokio::test]
async fn a_vendor_publication_is_held_in_the_form_the_vendor_publishes_it_under() {
    let (engine, _router) = emulator();
    let mut covered = 0_usize;
    for case in cases().into_iter().filter(|case| case.has_vendor_advisory) {
        let record = case.record(&engine);
        let vendor = record
            .vendor_advisory
            .as_ref()
            .unwrap_or_else(|| panic!("case {:?}: the catalog holds a vendor publication", case.what));
        assert!(
            vendor.id.starts_with(VENDOR_ADVISORY_ID_PREFIX),
            "case {:?}: expected an advisory id the vendor publishes under \
             {VENDOR_ADVISORY_ID_PREFIX}…, got {:?}",
            case.what,
            vendor.id
        );
        assert!(
            vendor
                .url
                .as_deref()
                .is_some_and(|page| page.starts_with(VENDOR_ADVISORY_PAGE_PREFIX)),
            "case {:?}: expected the vendor's own page under \
             {VENDOR_ADVISORY_PAGE_PREFIX}…, got {:?}",
            case.what,
            vendor.url
        );
        assert_ne!(
            vendor.id, record.cve_id,
            "case {:?}: the vendor publication is a SECOND identity for the vulnerability, got \
             {:?} for both",
            case.what, vendor.id
        );
        covered += 1;
    }
    assert!(
        covered > 0,
        "case \"the seeded catalog\": expected at least one record with a vendor publication, \
         got {covered}"
    );
}
