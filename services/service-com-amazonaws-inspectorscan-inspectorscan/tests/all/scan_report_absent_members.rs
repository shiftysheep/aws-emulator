// SPDX-License-Identifier: CC0-1.0

//! How a `ScanSbom` report says "the scan holds no such value", end-to-end over
//! the same router the emulator serves with.
//!
//! RULE: a report object carries a member only where the scan has a value to put
//! there — a member whose value the matched advisory (or the submitted
//! component) does not hold is ABSENT from the object, never present carrying
//! the JSON literal `null`, and an object that exists only to carry such a value
//! is absent with it. Every report form projects the same records, so all of
//! them express it that way: the CycloneDX node carries no rating and no
//! fixed-version property for a value the advisory does not hold, and the two
//! Inspector-native forms carry no member for it either.
//!
//! The rows differ along what the rule generalises over: WHICH value the record
//! holds nothing for (the exploit estimate, the Inspector CVSS vector, the
//! shipped fix, the submitted coordinate), HOW MANY of them are unheld at once
//! (none, one, all), the ecosystem the coordinate names (npm, PyPI, Maven, and a
//! component naming no ecosystem at all), and the `outputFormat` the report is
//! asked in (both Inspector-native forms, cross-checked against the CycloneDX
//! one).
//!
//! The report members read here are the ones the handler writes from a value
//! that may not be held: `src/ops/scan_sbom.rs::inspector_finding` and
//! `inspector_vulnerable_package`.

use super::scan_inspector_alt_form::node_for;
use super::scan_sbom::{bom, component, emulator, post_scan};
use serde_json::{json, Value};
use service_com_amazonaws_inspectorscan_inspectorscan::state::{
    build_index, ComAmazonawsInspectorscanInspectorscanState, ReleaseVersion, VersionRange,
    VulnRecord,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The two Inspector-native report forms. Both render a node from the same
/// projection, so the rule holds in both.
const INSPECTOR_FORMS: &[&str] = &["INSPECTOR", "INSPECTOR_ALT"];

/// The vulnerability-node members the handler writes from a value the matched
/// advisory may not hold: the exploit estimate, the object carrying the
/// Inspector-adjusted score, and the object carrying the remediation text.
const OPTIONAL_NODE_MEMBERS: &[&str] = &["epss", "inspectorScoreDetails", "remediation"];

/// The `vulnerablePackages[]` members written from a value the advisory or the
/// submitted component may not hold.
const OPTIONAL_PACKAGE_MEMBERS: &[&str] = &["fixedInVersion", "purl"];

/// The CVSS vector every fixture records as the advisory's own (NVD) one, so
/// the members under test are the only ones a row varies.
const NVD_VECTOR: &str = "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:L/I:N/A:N";

/// One row: an advisory pushed into the store, and the component submitted
/// against it. What the row expects is DERIVED from these, so a row states the
/// data and not the answer.
struct Row {
    case: &'static str,
    /// The injected advisory's id.
    cve: &'static str,
    /// The purl ecosystem the advisory is recorded for, empty for an advisory
    /// recorded without one — which is what a component naming no coordinate is
    /// matched against.
    package_type: &'static str,
    /// The ecosystem-canonical package name the advisory is recorded for.
    package_name: &'static str,
    /// The component's submitted `name` and `version`.
    name: &'static str,
    version: &'static str,
    /// The component's submitted `purl`, `None` for a component the document
    /// gives no coordinate for.
    purl: Option<&'static str>,
    /// The first release carrying the fix, `None` for an advisory whose fix has
    /// not shipped.
    fixed_in_version: Option<&'static str>,
    /// The exploit probability, `None` for an advisory the scoring system has
    /// published no estimate for.
    epss_score: Option<f64>,
    /// Amazon Inspector's own CVSS vector, empty for an advisory carrying none.
    inspector_cvss_vector: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an advisory holding every value, for a component naming its coordinate",
        cve: "CVE-2024-10000",
        package_type: "npm",
        package_name: "left-pad",
        name: "left-pad",
        version: "1.0.0",
        purl: Some("pkg:npm/left-pad@1.0.0"),
        fixed_in_version: Some("9.0.0"),
        epss_score: Some(0.421_5),
        inspector_cvss_vector: NVD_VECTOR,
    },
    Row {
        case: "an advisory the scoring system has published no estimate for",
        cve: "CVE-2024-10001",
        package_type: "npm",
        package_name: "left-pad",
        name: "left-pad",
        version: "1.0.0",
        purl: Some("pkg:npm/left-pad@1.0.0"),
        fixed_in_version: Some("9.0.0"),
        epss_score: None,
        inspector_cvss_vector: NVD_VECTOR,
    },
    Row {
        case: "an advisory carrying no Inspector CVSS vector",
        cve: "CVE-2024-10002",
        package_type: "pypi",
        package_name: "requests",
        name: "requests",
        version: "1.0.0",
        purl: Some("pkg:pypi/requests@1.0.0"),
        fixed_in_version: Some("9.0.0"),
        epss_score: Some(0.000_7),
        inspector_cvss_vector: "",
    },
    Row {
        case: "an advisory whose fix has not shipped",
        cve: "CVE-2024-10003",
        package_type: "maven",
        package_name: "org.example:widget",
        name: "widget",
        version: "1.0.0",
        purl: Some("pkg:maven/org.example/widget@1.0.0"),
        fixed_in_version: None,
        epss_score: Some(0.975),
        inspector_cvss_vector: NVD_VECTOR,
    },
    Row {
        case: "a component the submitted document gives no coordinate for",
        cve: "CVE-2024-10004",
        package_type: "",
        package_name: "unlocated",
        name: "unlocated",
        version: "1.0.0",
        purl: None,
        fixed_in_version: Some("9.0.0"),
        epss_score: Some(0.5),
        inspector_cvss_vector: NVD_VECTOR,
    },
    Row {
        case: "an advisory holding none of them, for a component naming no coordinate",
        cve: "CVE-2024-10005",
        package_type: "",
        package_name: "unlocated",
        name: "unlocated",
        version: "1.0.0",
        purl: None,
        fixed_in_version: None,
        epss_score: None,
        inspector_cvss_vector: "",
    },
];

impl Row {
    /// The component this row submits.
    fn submitted_component(&self) -> Value {
        match self.purl {
            Some(purl) => component("ref-1", self.name, self.version, purl),
            None => json!({
                "type": "library",
                "bom-ref": "ref-1",
                "name": self.name,
                "version": self.version,
            }),
        }
    }

    /// Whether the report must carry `member`, read off the data this row holds:
    /// each of these members is written from one value, so the member is there
    /// exactly when that value is.
    fn holds(&self, member: &str) -> bool {
        match member {
            "epss" => self.epss_score.is_some(),
            "inspectorScoreDetails" => !self.inspector_cvss_vector.is_empty(),
            "remediation" | "fixedInVersion" => self.fixed_in_version.is_some(),
            "purl" => self.purl.is_some(),
            other => panic!("case {:?}: no rule states when {other} is held", self.case),
        }
    }

    /// Push this row's advisory into the SAME store the handler reads, so a scan
    /// matches it like any other.
    fn inject(&self, engine: &Arc<engine::InMemoryEngine>) {
        let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
        let mut state = state.lock();
        state.vulnerability_db.push(VulnRecord {
            cve_id: self.cve.to_string(),
            source: "NVD".to_string(),
            source_url: None,
            package_name: self.package_name.to_string(),
            package_type: self.package_type.to_string(),
            distribution: None,
            affected: VersionRange::before(ReleaseVersion::new(9, 0, 0)),
            fixed_in_version: self.fixed_in_version.map(str::to_string),
            cvss_v3_score: 5.0,
            cvss_v3_vector: NVD_VECTOR.to_string(),
            nvd_severity: "MEDIUM".to_string(),
            inspector_score: 5.0,
            inspector_cvss_vector: self.inspector_cvss_vector.to_string(),
            inspector_severity: "MEDIUM".to_string(),
            epss_score: self.epss_score,
            cwes: vec![20],
            description: format!("{} applies to {}.", self.cve, self.package_name),
            published: "2024-01-01T00:00:00Z".to_string(),
            modified: "2024-01-02T00:00:00Z".to_string(),
            // The fixture's vendor publishes no advisory of its own for it.
            vendor_advisory: None,
        });
        let index = build_index(&state.vulnerability_db);
        state.index = index;
    }
}

/// The report a scan of `row`'s component answers in `output_format`.
async fn report(router: &MultiServiceRouter, row: &Row, output_format: &str) -> Value {
    let request = json!({
        "sbom": bom(vec![row.submitted_component()]),
        "outputFormat": output_format,
    });
    let (status, response) = post_scan(router, &request).await;
    assert_eq!(
        status, 200,
        "case {:?} in {output_format}: expected HTTP 200, got {status}: {response}",
        row.case
    );
    response["sbom"].clone()
}

/// Is `member` written on `object` at all? A member carrying `null` IS written:
/// that is the difference this suite is about, and `Value::is_null()` cannot
/// tell the two apart.
fn written(object: &Value, member: &str) -> bool {
    object
        .as_object()
        .is_some_and(|members| members.contains_key(member))
}

/// Every path in `value` that carries the JSON literal `null`.
fn null_paths(value: &Value, path: &str, out: &mut Vec<String>) {
    match value {
        Value::Null => out.push(path.to_string()),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                null_paths(item, &format!("{path}[{index}]"), out);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                null_paths(member, &format!("{path}.{name}"), out);
            }
        }
        _ => {}
    }
}

/// A member the scan holds no value for is not written at all; one it does hold
/// is written with that value.
#[tokio::test]
async fn an_inspector_node_writes_only_the_members_the_scan_holds() {
    for row in ROWS {
        for output_format in INSPECTOR_FORMS {
            let (engine, router) = emulator();
            row.inject(&engine);
            let report = report(&router, row, output_format).await;
            let node = node_for(&report, row.cve).unwrap_or_else(|| {
                panic!(
                    "case {:?} in {output_format}: expected a node for {}, got {}",
                    row.case, row.cve, report["vulnerabilities"]
                )
            });

            for member in OPTIONAL_NODE_MEMBERS {
                assert_eq!(
                    written(node, member),
                    row.holds(member),
                    "case {:?} in {output_format}: {member} is written exactly when the scan \
                     holds a value for it, got {node}",
                    row.case
                );
            }
            let package = &node["vulnerablePackages"][0];
            for member in OPTIONAL_PACKAGE_MEMBERS {
                assert_eq!(
                    written(package, member),
                    row.holds(member),
                    "case {:?} in {output_format}: {member} is written exactly when the scan \
                     holds a value for it, got {package}",
                    row.case
                );
            }

            // A member that IS written carries the record's own value, so the
            // rule leaves nothing out that the scan does hold.
            if let Some(probability) = row.epss_score {
                assert_eq!(
                    node["epss"]["score"].as_f64(),
                    Some(probability),
                    "case {:?} in {output_format}: expected the recorded estimate, got {node}",
                    row.case
                );
            }
            if let Some(fixed) = row.fixed_in_version {
                assert_eq!(
                    package["fixedInVersion"].as_str(),
                    Some(fixed),
                    "case {:?} in {output_format}: expected the recorded fix, got {package}",
                    row.case
                );
                let text = node["remediation"]["recommendation"]["text"]
                    .as_str()
                    .unwrap_or_default();
                assert!(
                    text.contains(fixed),
                    "case {:?} in {output_format}: the remediation names the shipped fix, got \
                     {text:?}",
                    row.case
                );
            }
            if !row.inspector_cvss_vector.is_empty() {
                assert_eq!(
                    node["inspectorScoreDetails"]["adjustedCvss"]["scoringVector"].as_str(),
                    Some(row.inspector_cvss_vector),
                    "case {:?} in {output_format}: expected the recorded vector, got {node}",
                    row.case
                );
            }
            if let Some(purl) = row.purl {
                assert_eq!(
                    package["purl"].as_str(),
                    Some(purl),
                    "case {:?} in {output_format}: expected the submitted coordinate, got \
                     {package}",
                    row.case
                );
            }
        }
    }
}

/// No member of an Inspector-native report is the JSON literal `null`: the whole
/// report is computed from the scan, so every member of it is a value the scan
/// holds.
#[tokio::test]
async fn an_inspector_report_writes_no_null_literal() {
    for row in ROWS {
        for output_format in INSPECTOR_FORMS {
            let (engine, router) = emulator();
            row.inject(&engine);
            let report = report(&router, row, output_format).await;
            let mut nulls = Vec::new();
            null_paths(&report, "sbom", &mut nulls);
            assert!(
                nulls.is_empty(),
                "case {:?} in {output_format}: a report states no member it holds no value \
                 for, got null at {nulls:?} in {report}",
                row.case
            );
        }
    }
}

/// The CycloneDX form expresses the same absence the same way, because both
/// forms project one record: no EPSS rating for an advisory with no estimate, no
/// Inspector rating for one with no vector, and no fixed-version property for
/// one whose fix has not shipped.
#[tokio::test]
async fn the_cyclonedx_form_omits_the_same_unheld_values() {
    for row in ROWS {
        let (engine, router) = emulator();
        row.inject(&engine);
        let request = json!({
            "sbom": bom(vec![row.submitted_component()]),
            "outputFormat": "CYCLONE_DX_1_5",
        });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status}: {response}",
            row.case
        );
        let node = response["sbom"]["vulnerabilities"]
            .as_array()
            .and_then(|nodes| nodes.iter().find(|node| node["id"].as_str() == Some(row.cve)))
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a CycloneDX node for {}, got {}",
                    row.case, row.cve, response["sbom"]["vulnerabilities"]
                )
            });

        let vendors: Vec<&str> = node["ratings"]
            .as_array()
            .map(|ratings| {
                ratings
                    .iter()
                    .map(|rating| rating["source"]["name"].as_str().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            vendors.contains(&"EPSS"),
            row.holds("epss"),
            "case {:?}: an exploit rating is reported exactly when the advisory holds an \
             estimate, got {}",
            row.case,
            node["ratings"]
        );
        assert_eq!(
            vendors.contains(&"Amazon Inspector"),
            row.holds("inspectorScoreDetails"),
            "case {:?}: an Inspector rating is reported exactly when the advisory holds its \
             vector, got {}",
            row.case,
            node["ratings"]
        );

        let names: Vec<&str> = node["properties"]
            .as_array()
            .map(|properties| {
                properties
                    .iter()
                    .map(|property| property["name"].as_str().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            names.contains(&"amazon:inspector:sbom_scanner:fixed_in_version"),
            row.holds("fixedInVersion"),
            "case {:?}: the fixed-version property is reported exactly when the fix has \
             shipped, got {}",
            row.case,
            node["properties"]
        );
    }
}
