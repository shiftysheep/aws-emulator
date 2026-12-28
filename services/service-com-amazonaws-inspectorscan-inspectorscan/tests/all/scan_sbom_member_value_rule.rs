// SPDX-License-Identifier: CC0-1.0

//! ONE rule for the value a submitted member carries, asserted across every
//! TYPE-FAMILY of member the report is built from — the array members, the
//! object members, the two forms of `metadata.tools`, the string members and
//! the document's own integral `version`.
//!
//! The rule, which the handler takes in a single place every `submitted_*`
//! accessor reads a member through: a member that is absent, or present as the
//! JSON literal `null`, states NO VALUE and the document is scanned without one;
//! a value of the type the member may hold IS the value and is carried into the
//! scan; a value of any other JSON type is refused HTTP 400
//! `ValidationException` saying `Invalid value for "<member>"`, naming the
//! member it was found at.
//!
//! The suites beside this one each drive ONE family end to end
//! (`scan_sbom_array_members.rs`, `scan_sbom_object_members.rs`,
//! `scan_sbom_tool_entry_typing.rs`, `scan_sbom_refusals.rs`,
//! `scan_sbom_document_version.rs`). What is this suite's own is the rule the
//! families SHARE: the refused rows of every family are generated from one pool
//! of JSON types minus the types that family accepts, so a family whose
//! absent/`null`/wrong-type decision drifted away from the others fails here.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` and the refusal sentence of
//! `scan_sbom_refusals.rs` through the `super` path the test crate root gives
//! them.

use super::scan_sbom::{component, emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};

/// The `outputFormat` whose report IS the submitted document with the scan's
/// own data added to it, so a value the member DOES hold can be read back at
/// the site it was sent at.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// The JSON types a value placed at a submitted member can have. A fractional
/// number is its own row because the document's `version` accepts the integral
/// numbers only, so the two halves of the JSON number type are not one class
/// for every member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsonType {
    Array,
    Object,
    String,
    Integer,
    Fraction,
    Boolean,
}

/// One value per JSON type, the pool every family's refused rows are drawn
/// from: whatever a family does NOT accept, it must refuse.
fn value_pool() -> Vec<(JsonType, &'static str, Value)> {
    vec![
        (JsonType::Array, "an array", json!([{ "name": "probe" }])),
        (JsonType::Object, "an object", json!({ "name": "probe" })),
        (JsonType::String, "a string", json!("probe")),
        (JsonType::Integer, "an integer", json!(7)),
        (JsonType::Fraction, "a fractional number", json!(1.5)),
        (JsonType::Boolean, "true", json!(true)),
    ]
}

/// A valid document carrying one clean, scannable component, the base every
/// family places its member on.
fn base_document() -> Value {
    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "components": [component(
            "ref-clean",
            "left-pad",
            "1.0.0",
            "pkg:npm/left-pad@1.0.0",
        )],
    })
}

/// A member of the document itself.
fn at_the_document(member: &'static str) -> impl Fn(Option<Value>) -> Value {
    move |value| {
        let mut document = base_document();
        if let Some(value) = value {
            document[member] = value;
        }
        document
    }
}

/// A member of the document's `metadata`, whose enclosing object is itself a
/// value the object family accepts.
fn in_the_metadata(member: &'static str) -> impl Fn(Option<Value>) -> Value {
    move |value| {
        let mut document = base_document();
        document["metadata"] = json!({});
        if let Some(value) = value {
            document["metadata"][member] = value;
        }
        document
    }
}

/// One value a member DOES hold, and the value of it the report must carry back
/// at a JSON pointer — so an accepted value is pinned to what reaches the
/// report, not merely to a member being present there.
struct Accepted {
    what: &'static str,
    /// The value placed at the member.
    value: Value,
    /// A JSON pointer into the response.
    probe: &'static str,
    /// What the report must carry at `probe`, taken from `value` itself.
    carried: Value,
}

/// One type-family of submitted member: where it is read, which JSON types it
/// accepts, a value it does hold, and where the report carries that value back.
struct Family {
    what: &'static str,
    /// The member name every refusal of this family must state.
    member: &'static str,
    /// Builds a document carrying `value` at this family's member, or carrying
    /// no such member at all when `value` is `None`.
    place: Box<dyn Fn(Option<Value>) -> Value>,
    /// The JSON types this member may hold; every other type in the pool is
    /// refused.
    holds: &'static [JsonType],
    /// A value of an accepted type, with a JSON pointer into the response and
    /// the value of the submitted one the report must carry back there. One per
    /// accepted form.
    accepted: Vec<Accepted>,
    /// What the report carries when the member states no value.
    absent: AbsentReading,
}

/// What a report carries where a member states NO VALUE — the reading an
/// absent member and a member present as `null` must both produce.
enum AbsentReading {
    /// Nothing at all: the value the member would have carried is simply not in
    /// the report.
    Nothing(&'static str),
    /// The schema's own default, stamped over a member stating no value.
    Integer(&'static str, i64),
    /// The BOM instance identifier the scan mints for a document naming none,
    /// in the `urn:uuid:` form CycloneDX requires.
    Urn(&'static str),
}

/// Assert one `AbsentReading` against a report, naming the case and the value
/// found.
fn assert_absent_reading(reading: &AbsentReading, family: &str, what: &str, response: &Value) {
    match reading {
        AbsentReading::Nothing(probe) => assert_eq!(
            response.pointer(probe),
            None,
            "family {family:?} with {what:?}: the report carries no value at {probe} for a \
             member stating none, got {response}"
        ),
        AbsentReading::Integer(probe, expected) => assert_eq!(
            response.pointer(probe).and_then(Value::as_i64),
            Some(*expected),
            "family {family:?} with {what:?}: expected the schema default {expected} at \
             {probe}, got {response}"
        ),
        AbsentReading::Urn(probe) => {
            let minted = response.pointer(probe).and_then(Value::as_str);
            assert!(
                minted.is_some_and(|value| value.starts_with("urn:uuid:")),
                "family {family:?} with {what:?}: expected a minted urn:uuid: value at \
                 {probe}, got {minted:?} in {response}"
            );
        }
    }
}

/// Every type-family, one per accessor the one rule used to be copied into.
fn families() -> Vec<Family> {
    vec![
        Family {
            what: "an array member (the document's vulnerabilities)",
            member: "vulnerabilities",
            place: Box::new(at_the_document("vulnerabilities")),
            holds: &[JsonType::Array],
            accepted: vec![Accepted {
                what: "an array of vulnerability nodes",
                value: json!([{ "id": "CVE-2000-0001", "bom-ref": "ref-submitted-vuln" }]),
                probe: "/sbom/vulnerabilities/0/id",
                carried: json!("CVE-2000-0001"),
            }],
            absent: AbsentReading::Nothing("/sbom/vulnerabilities/0/id"),
        },
        Family {
            what: "an object member (the document's metadata)",
            member: "metadata",
            place: Box::new(at_the_document("metadata")),
            holds: &[JsonType::Object],
            accepted: vec![Accepted {
                what: "a metadata object",
                value: json!({ "supplier": { "name": "acme-platform" } }),
                probe: "/sbom/metadata/supplier/name",
                carried: json!("acme-platform"),
            }],
            absent: AbsentReading::Nothing("/sbom/metadata/supplier/name"),
        },
        Family {
            what: "the two forms of metadata.tools",
            member: "tools",
            place: Box::new(in_the_metadata("tools")),
            holds: &[JsonType::Object, JsonType::Array],
            accepted: vec![
                Accepted {
                    what: "the 1.5 object form",
                    value: json!({
                        "components": [{ "type": "application", "name": "acme-sbom-gen" }]
                    }),
                    probe: "/sbom/metadata/tools/components/0/name",
                    carried: json!("acme-sbom-gen"),
                },
                Accepted {
                    what: "the deprecated 1.4 array form",
                    value: json!([{ "vendor": "acme", "name": "acme-sbom-gen", "version": "2.0.0" }]),
                    probe: "/sbom/metadata/tools/components/0/name",
                    carried: json!("acme-sbom-gen"),
                },
            ],
            absent: AbsentReading::Nothing("/sbom/metadata/tools/components/0/name"),
        },
        Family {
            what: "a string member (the document's serialNumber)",
            member: "serialNumber",
            place: Box::new(at_the_document("serialNumber")),
            holds: &[JsonType::String],
            accepted: vec![Accepted {
                what: "a BOM serial number",
                value: json!("urn:uuid:3e671687-395b-41f5-a30f-a58921a69b79"),
                probe: "/sbom/serialNumber",
                carried: json!("urn:uuid:3e671687-395b-41f5-a30f-a58921a69b79"),
            }],
            absent: AbsentReading::Urn("/sbom/serialNumber"),
        },
        Family {
            what: "the document's integral version",
            member: "version",
            place: Box::new(at_the_document("version")),
            holds: &[JsonType::Integer],
            accepted: vec![Accepted {
                what: "a BOM revision number",
                value: json!(9),
                probe: "/sbom/version",
                carried: json!(9),
            }],
            // CycloneDX 1.5 declares 1 the default of the document's `version`.
            absent: AbsentReading::Integer("/sbom/version", 1),
        },
    ]
}

#[tokio::test]
async fn every_member_family_states_no_value_for_an_absent_or_null_member() {
    let (_engine, router) = emulator();
    for family in families() {
        for (what, value) in [
            ("the member left out entirely", None),
            ("the member present as null", Some(Value::Null)),
        ] {
            let sbom = (family.place)(value);
            let (status, response) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": CYCLONEDX_FORMAT }),
            )
            .await;
            assert_eq!(
                status, 200,
                "family {:?} with {what:?}: expected HTTP 200, got {status}: {response}",
                family.what
            );
            assert!(
                response["sbom"].is_object(),
                "family {:?} with {what:?}: expected a report, got {response}",
                family.what
            );
            assert_absent_reading(&family.absent, family.what, what, &response);
        }
    }
}

#[tokio::test]
async fn every_member_family_carries_a_value_of_a_type_it_accepts_into_the_scan() {
    let (_engine, router) = emulator();
    for family in families() {
        for accepted in &family.accepted {
            let Accepted {
                what,
                value,
                probe,
                carried,
            } = accepted;
            let sbom = (family.place)(Some(value.clone()));
            let (status, response) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": CYCLONEDX_FORMAT }),
            )
            .await;
            assert_eq!(
                status, 200,
                "family {:?} with {what:?}: expected HTTP 200, got {status}: {response}",
                family.what
            );
            assert_eq!(
                response.pointer(probe),
                Some(carried),
                "family {:?} with {what:?}: the report must carry the SUBMITTED value \
                 {carried} at {probe}, got {response}",
                family.what
            );
        }
    }
}

#[tokio::test]
async fn every_member_family_refuses_a_value_of_a_type_it_does_not_accept() {
    let (_engine, router) = emulator();
    for family in families() {
        for (json_type, what, value) in value_pool() {
            if family.holds.contains(&json_type) {
                continue;
            }
            let sbom = (family.place)(Some(value));
            let (status, response) = post_scan(&router, &json!({ "sbom": sbom })).await;
            assert_eq!(
                status, 400,
                "family {:?} with {what:?}: expected HTTP 400, got {status}: {response}",
                family.what
            );
            assert_eq!(
                response["__type"].as_str(),
                Some("ValidationException"),
                "family {:?} with {what:?}: expected the ValidationException error code, got \
                 {response}",
                family.what
            );
            let expected = invalid_value(family.member);
            assert_eq!(
                response["message"].as_str(),
                Some(expected.as_str()),
                "family {:?} with {what:?}: expected message {expected:?}, got {response}",
                family.what
            );
            assert!(
                response.get("sbom").is_none(),
                "family {:?} with {what:?}: a refused call carries no report, got {response}",
                family.what
            );
        }
    }
}
