// SPDX-License-Identifier: CC0-1.0

//! The EMPTY half of `ScanSbom`'s "states no value" rule, at every member the
//! scan reads an identity off.
//!
//! One rule: a member of a submitted document whose value identifies something —
//! the component `name` CycloneDX 1.5 requires, the `bom-ref` it requires to be
//! unique, the `serialNumber` that names the BOM instance, the version a `purl`
//! coordinate pins a release at — identifies nothing when it is present as the
//! empty string, so it states NO VALUE and the call answers exactly as it does
//! for a document that carries no such member at all.
//!
//! Each row below drives one of those members through the operation in both
//! forms — present as the empty string, and absent — and asserts the two answer
//! the same observable consequence, the one the row names. The `stated` test
//! beside it drives the other side of the same rule: a member carrying a
//! NON-empty value states that value, so it decides the call differently.
//!
//! What each member's own suite states beside this one, so an edit here is read
//! together with the per-member coverage rather than silently diverging from it:
//! `scan_sbom_component_required_name.rs` the forms a component states no name
//! in, `scan_sbom_serial_number_readings.rs` the readings of the submitted
//! `serialNumber` (including the empty one the recorded scan keeps verbatim),
//! `scan_sbom_component_requiredness.rs` the members a `components[]` entry must
//! state, and `scan_carried_ref_collisions.rs` the refs a carried-over site
//! holds, which take the submitted reading rather than this one. This suite is
//! the CROSS-member pin: that one reading decides all of them.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` and the refusal wording of
//! `scan_sbom_refusals.rs` through the `super` path the test crate root gives
//! them.

use super::scan_sbom::{bom, component, emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};
use service_com_amazonaws_inspectorscan_inspectorscan::state::{
    ComAmazonawsInspectorscanInspectorscanState, OutputFormat,
};

/// A component the advisory data rules on: `lodash` before 4.17.21 is the
/// `src/state.rs::seed_vulnerability_db` record `CVE-2021-23337` is filed
/// against.
const VULNERABLE_PACKAGE: &str = "lodash";
/// A release inside that record's affected range.
const VULNERABLE_VERSION: &str = "4.17.20";
/// The first release outside it, which the same record names as the fix.
const FIXED_VERSION: &str = "4.17.21";
/// The finding that record is reported as.
const REPORTED_FINDING: &str = "CVE-2021-23337";

/// What a row observes off the answer — the consequence the member's reading
/// decides, projected to a JSON value so two answers can be compared for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Observed {
    /// The refusal sentence the answer carries.
    Message,
    /// The `bom-ref` the report names each of its components by.
    ComponentRefs,
    /// Whether the report stamped a `urn:uuid:` serial of its own.
    StampedSerial,
    /// The vulnerability ids the report lists, in report order.
    FindingIds,
}

impl Observed {
    fn of(self, response: &Value) -> Value {
        match self {
            Observed::Message => response["message"].clone(),
            Observed::ComponentRefs => Value::Array(
                response["sbom"]["components"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|entry| entry["bom-ref"].clone())
                    .collect(),
            ),
            Observed::StampedSerial => json!(response["sbom"]["serialNumber"]
                .as_str()
                .is_some_and(|serial| serial.starts_with("urn:uuid:"))),
            Observed::FindingIds => Value::Array(
                response["sbom"]["vulnerabilities"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|entry| entry["id"].clone())
                    .collect(),
            ),
        }
    }
}

/// One row: the member under test, the two documents that state no value at it,
/// and the consequence both must answer with.
struct EmptyCase {
    what: &'static str,
    /// The document carrying the member as the empty string.
    empty: Value,
    /// The same document with the member absent instead.
    absent: Value,
    status: u16,
    observed: Observed,
    /// The projection both forms must answer.
    expected: Value,
}

/// A `components[]` entry carrying the vulnerable package, with `member`
/// replaced by `value` (or removed when `value` is `None`).
fn entry_with(member: &str, value: Option<Value>) -> Value {
    let mut entry = component(
        "ref-pinned",
        VULNERABLE_PACKAGE,
        VULNERABLE_VERSION,
        &format!("pkg:npm/{VULNERABLE_PACKAGE}@{VULNERABLE_VERSION}"),
    );
    let object = entry.as_object_mut().expect("a JSON object");
    match value {
        Some(value) => {
            object.insert(member.to_string(), value);
        }
        None => {
            object.remove(member);
        }
    }
    entry
}

/// `components` nested one assembly deep, so a member is read at a site no
/// top-level entry put it at.
fn assembly(child: Value) -> Value {
    json!({
        "type": "library",
        "name": "app-bundle",
        "components": [child],
    })
}

/// A document whose `serialNumber` is `value`, or which carries none when
/// `value` is `None`.
fn document_with_serial(value: Option<Value>) -> Value {
    let mut sbom = bom(vec![entry_with("publisher", Some(json!("Acme Corp")))]);
    match value {
        Some(value) => sbom["serialNumber"] = value,
        None => {
            sbom.as_object_mut()
                .expect("a JSON object")
                .remove("serialNumber");
        }
    }
    sbom
}

/// A document whose single component declares `VULNERABLE_VERSION` and states
/// `purl` as `coordinate`.
fn document_with_purl(coordinate: &str) -> Value {
    bom(vec![component(
        "ref-pinned",
        VULNERABLE_PACKAGE,
        VULNERABLE_VERSION,
        coordinate,
    )])
}

fn empty_cases() -> Vec<EmptyCase> {
    vec![
        // The identifier of an element of the report: an empty one names no
        // element, so the scan mints the component's ref exactly as it does for
        // an entry that submitted none.
        EmptyCase {
            what: "a bom-ref present as the empty string on a components[] entry",
            empty: bom(vec![entry_with("bom-ref", Some(json!("")))]),
            absent: bom(vec![entry_with("bom-ref", None)]),
            status: 200,
            observed: Observed::ComponentRefs,
            expected: json!(["comp-1"]),
        },
        // Naming no element, an empty ref claims no spelling either, so two of
        // them are not the repeat CycloneDX's uniqueness rule refuses.
        EmptyCase {
            what: "two components whose bom-ref is the empty string",
            empty: bom(vec![
                entry_with("bom-ref", Some(json!(""))),
                entry_with("bom-ref", Some(json!(""))),
            ]),
            absent: bom(vec![
                entry_with("bom-ref", None),
                entry_with("bom-ref", None),
            ]),
            status: 200,
            observed: Observed::ComponentRefs,
            expected: json!(["comp-1", "comp-2"]),
        },
        // The member CycloneDX 1.5 requires on a component: an empty one names
        // no component, so the document is refused for that member.
        EmptyCase {
            what: "a name present as the empty string on a components[] entry",
            empty: bom(vec![entry_with("name", Some(json!("")))]),
            absent: bom(vec![entry_with("name", None)]),
            status: 400,
            observed: Observed::Message,
            expected: json!(invalid_value("name")),
        },
        // The same member, read at an assembly's child: the rule holds wherever
        // in the tree the object was submitted.
        EmptyCase {
            what: "a name present as the empty string on a nested assembly's child",
            empty: bom(vec![assembly(entry_with("name", Some(json!(""))))]),
            absent: bom(vec![assembly(entry_with("name", None))]),
            status: 400,
            observed: Observed::Message,
            expected: json!(invalid_value("name")),
        },
        // The name of the BOM INSTANCE: an empty one identifies no instance, so
        // the report stamps its own content-derived URN over it.
        EmptyCase {
            what: "a serialNumber present as the empty string",
            empty: document_with_serial(Some(json!(""))),
            absent: document_with_serial(None),
            status: 200,
            observed: Observed::StampedSerial,
            expected: json!(true),
        },
        // The release a coordinate pins: a `purl` ending in `@` pins none, so
        // the component's own `version` is the release the scan resolves it at
        // and the advisory ruling on that release is reported.
        EmptyCase {
            what: "a purl whose version is empty",
            empty: document_with_purl(&format!("pkg:npm/{VULNERABLE_PACKAGE}@")),
            absent: document_with_purl(&format!("pkg:npm/{VULNERABLE_PACKAGE}")),
            status: 200,
            observed: Observed::FindingIds,
            expected: json!([REPORTED_FINDING]),
        },
    ]
}

#[tokio::test]
async fn a_member_present_as_the_empty_string_is_read_exactly_as_an_absent_one() {
    for case in empty_cases() {
        // A fresh emulator per row: the two forms are the same document to the
        // `@idempotent` scan only by accident, and nothing about one row's
        // audit record decides another's answer.
        let (_engine, router) = emulator();
        let (empty_status, empty_response) = post_scan(
            &router,
            &json!({ "sbom": case.empty, "outputFormat": "CYCLONE_DX_1_5" }),
        )
        .await;
        let (absent_status, absent_response) = post_scan(
            &router,
            &json!({ "sbom": case.absent, "outputFormat": "CYCLONE_DX_1_5" }),
        )
        .await;

        assert_eq!(
            empty_status, case.status,
            "case {:?}: expected HTTP {}, got {empty_status}: {empty_response}",
            case.what, case.status
        );
        assert_eq!(
            absent_status, empty_status,
            "case {:?}: the absent form must answer the status the empty form does \
             ({empty_status}), got {absent_status}: {absent_response}",
            case.what
        );

        let empty_observed = case.observed.of(&empty_response);
        let absent_observed = case.observed.of(&absent_response);
        assert_eq!(
            empty_observed, case.expected,
            "case {:?}: expected {:?} {}, got {empty_observed}: {empty_response}",
            case.what, case.observed, case.expected
        );
        assert_eq!(
            absent_observed, empty_observed,
            "case {:?}: the absent form must answer the {:?} the empty form does \
             ({empty_observed}), got {absent_observed}: {absent_response}",
            case.what, case.observed
        );
    }
}

/// The other side of the same rule: a NON-empty value is a value, so it decides
/// the call where the empty string left the decision to the absent reading —
/// the row the table above would pass by reading every value as no value.
#[tokio::test]
async fn a_member_carrying_a_non_empty_value_states_it() {
    let (_engine, router) = emulator();

    // A ref that names an element is claimed by it, so a second element named
    // the same is the repeat CycloneDX's uniqueness rule refuses — where two
    // empty refs above were accepted.
    let repeated = bom(vec![
        entry_with("bom-ref", Some(json!("shared-ref"))),
        entry_with("bom-ref", Some(json!("shared-ref"))),
    ]);
    let (status, response) = post_scan(&router, &json!({ "sbom": repeated })).await;
    assert_eq!(
        status, 400,
        "a repeated bom-ref: expected HTTP 400, got {status}: {response}"
    );
    assert_eq!(
        response["message"].as_str(),
        Some(invalid_value("bom-ref").as_str()),
        "a repeated bom-ref: expected message {:?}, got {response}",
        invalid_value("bom-ref")
    );

    // A name that names a component is accepted and carried over.
    let named = bom(vec![entry_with("name", Some(json!("left-pad")))]);
    let (status, response) = post_scan(
        &router,
        &json!({ "sbom": named, "outputFormat": "CYCLONE_DX_1_5" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a stated name: expected HTTP 200, got {status}: {response}"
    );
    assert_eq!(
        response["sbom"]["components"][0]["name"].as_str(),
        Some("left-pad"),
        "a stated name: expected it carried over, got {}",
        response["sbom"]["components"][0]
    );

    // A serial that names an instance is preserved rather than stamped over.
    let stated = "bom-instance-7";
    let (status, response) = post_scan(
        &router,
        &json!({
            "sbom": document_with_serial(Some(json!(stated))),
            "outputFormat": "CYCLONE_DX_1_5",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a stated serialNumber: expected HTTP 200, got {status}: {response}"
    );
    assert_eq!(
        response["sbom"]["serialNumber"].as_str(),
        Some(stated),
        "a stated serialNumber: expected it preserved, got {}",
        response["sbom"]["serialNumber"]
    );

    // A coordinate that pins a release is resolved at THAT release, not at the
    // component's declared one: the fixed release matches no advisory even
    // though the component declares an affected one.
    let (status, response) = post_scan(
        &router,
        &json!({
            "sbom": document_with_purl(&format!("pkg:npm/{VULNERABLE_PACKAGE}@{FIXED_VERSION}")),
            "outputFormat": "CYCLONE_DX_1_5",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a stated purl version: expected HTTP 200, got {status}: {response}"
    );
    assert_eq!(
        Observed::FindingIds.of(&response),
        json!([]),
        "a stated purl version: the pinned release matches no advisory, got {}",
        response["sbom"]["vulnerabilities"]
    );
}

/// The sites that keep what the caller sent VERBATIM are NOT the sites above: a
/// scan records the serial the document carried, empty string and all, because
/// the record states what was submitted rather than what identified an instance.
#[tokio::test]
async fn a_recorded_scan_keeps_an_empty_serial_number_as_submitted() {
    for (what, sent, recorded) in [
        ("an empty serialNumber", Some(json!("")), Some("")),
        ("no serialNumber member", None, None),
        (
            "a stated serialNumber",
            Some(json!("bom-instance-7")),
            Some("bom-instance-7"),
        ),
    ] {
        let (engine, router) = emulator();
        let (status, response) = post_scan(
            &router,
            &json!({
                "sbom": document_with_serial(sent),
                "outputFormat": "INSPECTOR",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {what:?}: expected HTTP 200, got {status}: {response}"
        );

        let store = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
        let store = store.lock();
        let scans = store.scans();
        assert_eq!(
            scans.len(),
            1,
            "case {what:?}: one scan must be recorded, got {scans:?}"
        );
        assert_eq!(
            scans[0].sbom_serial_number.as_deref(),
            recorded,
            "case {what:?}: expected the recorded serial {recorded:?}, got {:?}",
            scans[0].sbom_serial_number
        );
        assert_eq!(
            scans[0].options.output_format,
            OutputFormat::Inspector,
            "case {what:?}: the recorded scan names the format it answered, got {:?}",
            scans[0].options.output_format
        );
    }
}
