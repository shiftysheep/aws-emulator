// SPDX-License-Identifier: CC0-1.0

//! ONE rule for every submitted member CycloneDX types as a single object,
//! asserted over every such member the handler reads — the document's own
//! `metadata` and the component that metadata describes
//! (`metadata.component`).
//!
//! The rule: the member is absent, or `null`, or an object; absent and `null`
//! state no value and the document is scanned without one, an object IS the
//! value and is carried into the scan, and a value of any other JSON type is
//! refused `Invalid value for "<member>"` — naming the member it was found at.
//!
//! The handler states that rule in ONE accessor that both of those members are
//! read through, so what the rule allows and the member name a refusal states
//! cannot differ between the two members. The suites beside this one cover
//! single members from their own subjects (`scan_sbom_metadata_component.rs`
//! the describing component's own members, `scan_sbom_refusals.rs` the refusal
//! sentence); what is this suite's own is the shared rule itself, driven
//! through the operation at every site that reads it — the object counterpart
//! of `scan_sbom_array_members.rs`.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` and the refusal sentence of
//! `scan_sbom_refusals.rs` through the `super` path the test crate root gives
//! them.

use super::scan_sbom::{component, emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};

/// The `outputFormat` whose report IS the submitted document with the scan's
/// own data added to it, so a submitted object can be read back at the site it
/// was sent at. The Inspector-native forms render their own envelope instead.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// A value carried on a submitted object that the scan neither reads nor
/// rewrites, so finding it in the report means the submitted object itself was
/// carried through.
const PROBE: &str = "acme-platform";

/// A valid document carrying one clean, scannable component and no `metadata`
/// at all — the base both sites place their member on.
fn document_without_metadata() -> Value {
    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "components": [component(
            "ref-clean",
            "left-pad",
            "1.0.0",
            "pkg:npm/left-pad@1.0.0",
        )],
    })
}

/// The document's own `metadata`.
fn at_the_document(value: Option<Value>) -> Value {
    let mut document = document_without_metadata();
    if let Some(value) = value {
        document["metadata"] = value;
    }
    document
}

/// The `metadata.component` of a document whose `metadata` is an object — the
/// same rule, one level down.
fn in_the_metadata(value: Option<Value>) -> Value {
    let mut document = document_without_metadata();
    document["metadata"] = json!({});
    if let Some(value) = value {
        document["metadata"]["component"] = value;
    }
    document
}

/// A valid `metadata` object: CycloneDX 1.5 makes no member of it required, and
/// `supplier` is one the scan carries over untouched.
fn a_metadata_object() -> Value {
    json!({ "supplier": { "name": PROBE } })
}

/// A valid `metadata.component`: a component object stating the two members
/// CycloneDX 1.5 requires on one, plus the `publisher` the scan carries over
/// untouched.
fn a_describing_component() -> Value {
    json!({
        "type": "application",
        "name": "test-app",
        "version": "1.0.0",
        "publisher": PROBE,
    })
}

/// One site a submitted object member is read at: the member's name as
/// CycloneDX spells it, how a value is placed there, a valid object for it, and
/// where the report carries that object's own probe value back.
struct Site {
    what: &'static str,
    /// The member name the refusal must state.
    member: &'static str,
    /// Builds a document carrying `value` at this site, or carrying no such
    /// member at all when `value` is `None`.
    place: fn(Option<Value>) -> Value,
    /// Builds an object the member may hold at this site.
    object: fn() -> Value,
    /// A JSON pointer into the response at the probe value of that object.
    probe_path: &'static str,
}

/// Every site the handler reads a submitted object member at.
fn sites() -> Vec<Site> {
    vec![
        Site {
            what: "the document's metadata",
            member: "metadata",
            place: at_the_document,
            object: a_metadata_object,
            probe_path: "/sbom/metadata/supplier/name",
        },
        Site {
            what: "the metadata's describing component",
            member: "component",
            place: in_the_metadata,
            object: a_describing_component,
            probe_path: "/sbom/metadata/component/publisher",
        },
    ]
}

/// One value class for an object member, and whether the member may hold it.
struct Case {
    what: &'static str,
    /// The value to place at the member; `None` leaves the member out.
    value: Option<Value>,
    /// `true` when the document is scanned, `false` when it is refused.
    accepted: bool,
}

/// The value classes of the rule: the two forms that state no value, and one
/// row per JSON type that is not an object. The object form itself is site
/// specific — what a valid object for the member is differs between the two
/// members — so it is driven by `the_object_a_member_holds_is_carried_through`
/// below rather than from this table.
fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "the member left out entirely",
            value: None,
            accepted: true,
        },
        Case {
            what: "the member present as null",
            value: Some(Value::Null),
            accepted: true,
        },
        Case {
            what: "an array",
            value: Some(json!([{ "name": "not-an-object" }])),
            accepted: false,
        },
        Case {
            what: "an empty array",
            value: Some(json!([])),
            accepted: false,
        },
        Case {
            what: "a string",
            value: Some(json!("generated by acme")),
            accepted: false,
        },
        Case {
            what: "an empty string",
            value: Some(json!("")),
            accepted: false,
        },
        Case {
            what: "an integer",
            value: Some(json!(42)),
            accepted: false,
        },
        Case {
            what: "a fractional number",
            value: Some(json!(1.5)),
            accepted: false,
        },
        Case {
            what: "true",
            value: Some(json!(true)),
            accepted: false,
        },
        Case {
            what: "false",
            value: Some(json!(false)),
            accepted: false,
        },
    ]
}

#[tokio::test]
async fn every_submitted_object_member_is_read_by_the_same_rule() {
    let (_engine, router) = emulator();
    for site in sites() {
        for case in cases() {
            let sbom = (site.place)(case.value.clone());
            let (status, response) = post_scan(&router, &json!({ "sbom": sbom })).await;
            if case.accepted {
                assert_eq!(
                    status, 200,
                    "site {:?} with {:?}: expected HTTP 200, got {status}: {response}",
                    site.what, case.what
                );
                assert!(
                    response["sbom"].is_object(),
                    "site {:?} with {:?}: expected a report, got {response}",
                    site.what,
                    case.what
                );
            } else {
                assert_eq!(
                    status, 400,
                    "site {:?} with {:?}: expected HTTP 400, got {status}: {response}",
                    site.what, case.what
                );
                assert_eq!(
                    response["__type"].as_str(),
                    Some("ValidationException"),
                    "site {:?} with {:?}: expected the ValidationException error code, got \
                     {response}",
                    site.what,
                    case.what
                );
                let expected = invalid_value(site.member);
                assert_eq!(
                    response["message"].as_str(),
                    Some(expected.as_str()),
                    "site {:?} with {:?}: expected message {expected:?}, got {response}",
                    site.what,
                    case.what
                );
                assert!(
                    response.get("sbom").is_none(),
                    "site {:?} with {:?}: a refused call carries no report, got {response}",
                    site.what,
                    case.what
                );
            }
        }
    }
}

/// And the accepted arm is not merely accepted: an object the member DOES hold
/// is carried into the scan at every site, so a member of the submitted object
/// is a member of the report at that site — while a member the document states
/// no value for (absent, or `null`) carries nothing there.
#[tokio::test]
async fn the_object_a_member_holds_is_carried_through_the_scan_at_every_site() {
    let (_engine, router) = emulator();
    for site in sites() {
        for (what, value) in [
            ("the member left out entirely", None),
            ("the member present as null", Some(Value::Null)),
        ] {
            let sbom = (site.place)(value);
            let (status, response) = post_scan(
                &router,
                &json!({ "sbom": sbom, "outputFormat": CYCLONEDX_FORMAT }),
            )
            .await;
            assert_eq!(
                status, 200,
                "site {:?} with {what:?}: expected HTTP 200, got {status}: {response}",
                site.what
            );
            assert_eq!(
                response.pointer(site.probe_path),
                None,
                "site {:?} with {what:?}: the report carries no value at {} for a member \
                 stating none, got {response}",
                site.what,
                site.probe_path
            );
        }

        let sbom = (site.place)(Some((site.object)()));
        let (status, response) = post_scan(
            &router,
            &json!({ "sbom": sbom, "outputFormat": CYCLONEDX_FORMAT }),
        )
        .await;
        assert_eq!(
            status, 200,
            "site {:?} with an object: expected HTTP 200, got {status}: {response}",
            site.what
        );
        assert_eq!(
            response.pointer(site.probe_path).and_then(Value::as_str),
            Some(PROBE),
            "site {:?} with an object: the submitted object must be carried into the report \
             at {}, got {response}",
            site.what,
            site.probe_path
        );
    }
}
