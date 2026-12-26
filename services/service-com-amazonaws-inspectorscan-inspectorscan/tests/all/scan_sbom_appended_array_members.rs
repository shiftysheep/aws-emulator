// SPDX-License-Identifier: CC0-1.0

//! The ONE preserve-and-append rule for every array member the CycloneDX report
//! WRITES its own entries into, driven through all of those members in one
//! table.
//!
//! The rule: the member is read through the accessor that states what it may
//! hold (absent, or present as `null`, states no value and yields an empty
//! list), the submitted entries are kept FIRST, unchanged and in submitted
//! order, the scan's own entries are APPENDED after them, and the result is
//! written back as a JSON array.
//!
//! The members: a skipped component's own `properties`, the document's
//! `metadata.properties`, the `services` of `metadata.tools`, and the document's
//! own `vulnerabilities`. The suites beside this one each drive one member from
//! its own subject (`scan_sbom_properties_append.rs` the two `properties` sites,
//! `scan_sbom_submitted_vulnerabilities.rs` the vulnerability nodes,
//! `scan_sbom_array_members.rs` the type half at every site that READS an
//! array); what is this suite's own is the single WRITING path, asserted
//! identically over every member that goes through it, so no member can be
//! seeded, ordered or written back by a rule of its own.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` through the `super` path the test
//! crate root gives them. The advisory catalog the coordinates below are written
//! against is `src/state.rs::seed_vulnerability_db`: `lodash` 4.17.20 is a
//! coordinate it holds a rule for, so the scan has findings of its own to
//! append, and `left-pad` is one it holds no rule for, so that component is
//! skipped and annotated.

use super::scan_sbom::{bom, component, emulator, post_scan};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `outputFormat` whose report IS the submitted document with the scan's own
/// data added to it, so every member the report writes at can be read back where
/// it was submitted.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// A coordinate the catalog holds a rule for: the scan reports a finding of its
/// own for it, so the document's `vulnerabilities` has something appended to it.
fn vulnerable_component() -> Value {
    component(
        "ref-vulnerable",
        "lodash",
        "4.17.20",
        "pkg:npm/lodash@4.17.20",
    )
}

/// A coordinate the catalog holds no rule for: the scan draws no conclusion
/// about it, so it is annotated at its own `properties`.
fn skipped_component() -> Value {
    component(
        "ref-skipped",
        "left-pad",
        "1.0.0",
        "pkg:npm/left-pad@1.0.0",
    )
}

/// The document every case is built from: one component the scan matches and one
/// it skips, so every member below has entries of the scan's own appended to it.
fn base_document() -> Value {
    bom(vec![vulnerable_component(), skipped_component()])
}

/// A CycloneDX name/value property, a valid entry of a `properties` array.
fn property(nth: usize) -> Value {
    json!({ "name": format!("internal:owner-{nth}"), "value": "platform" })
}

/// A CycloneDX service, a valid entry of a `services` array.
fn service(nth: usize) -> Value {
    json!({ "name": format!("generator-{nth}"), "version": "2.0.0" })
}

/// A CycloneDX vulnerability node, a valid entry of a `vulnerabilities` array.
fn vulnerability(nth: usize) -> Value {
    json!({
        "bom-ref": format!("vuln-submitted-{nth}"),
        "id": format!("CVE-1999-000{nth}"),
        "description": "an advisory the caller already knew about",
    })
}

/// The skipped component's own `properties`, which the annotation pass appends
/// at. Nothing else of the document changes, so the entries the scan appends
/// are the same whatever the member carries.
fn at_the_skipped_component(sbom: &mut Value, value: Option<Value>) {
    if let Some(value) = value {
        sbom["components"][1]["properties"] = value;
    }
}

/// The document's `metadata.properties`, which the scan summary appends at.
fn at_the_metadata(sbom: &mut Value, value: Option<Value>) {
    if let Some(value) = value {
        sbom["metadata"]["properties"] = value;
    }
}

/// The `services` of the 1.5 `metadata.tools` object, which the scanning service
/// appends at. The enclosing object is written for every case, including the one
/// that submits no `services` at all, so the two documents a case compares
/// differ in that member ALONE.
fn at_the_tools(sbom: &mut Value, value: Option<Value>) {
    sbom["metadata"]["tools"] = json!({});
    if let Some(value) = value {
        sbom["metadata"]["tools"]["services"] = value;
    }
}

/// The document's own `vulnerabilities`, which the scan's findings append at.
fn at_the_document(sbom: &mut Value, value: Option<Value>) {
    if let Some(value) = value {
        sbom["vulnerabilities"] = value;
    }
}

/// One member the report appends at: where a submitted value goes, a valid entry
/// for it, and the JSON pointer the report carries the result at.
struct Site {
    what: &'static str,
    place: fn(&mut Value, Option<Value>),
    entry: fn(usize) -> Value,
    report_path: &'static str,
}

/// Every member the report WRITES its own entries into.
fn sites() -> Vec<Site> {
    vec![
        Site {
            what: "a skipped component's properties",
            place: at_the_skipped_component,
            entry: property,
            report_path: "/sbom/components/1/properties",
        },
        Site {
            what: "the metadata's properties",
            place: at_the_metadata,
            entry: property,
            report_path: "/sbom/metadata/properties",
        },
        Site {
            what: "the tools' services",
            place: at_the_tools,
            entry: service,
            report_path: "/sbom/metadata/tools/services",
        },
        Site {
            what: "the document's vulnerabilities",
            place: at_the_document,
            entry: vulnerability,
            report_path: "/sbom/vulnerabilities",
        },
    ]
}

/// One form a submitted member can be in, as the rule reads it.
#[derive(Debug, Clone, Copy)]
enum Submitted {
    /// The member left out entirely — the object states no value.
    Absent,
    /// The member present as `null` — the object states no value this way too.
    Null,
    /// An array of this many entries, which IS the value.
    Entries(usize),
}

impl Submitted {
    /// What to write at the member (`None` leaves it out), and the entries the
    /// report must keep ahead of the scan's own for it.
    fn place(self, entry: fn(usize) -> Value) -> (Option<Value>, Vec<Value>) {
        match self {
            Submitted::Absent => (None, Vec::new()),
            Submitted::Null => (Some(Value::Null), Vec::new()),
            Submitted::Entries(count) => {
                let entries: Vec<Value> = (0..count).map(entry).collect();
                (Some(Value::Array(entries.clone())), entries)
            }
        }
    }
}

/// One row of the table: a submitted form, named for the failure message.
struct Case {
    what: &'static str,
    submitted: Submitted,
}

/// The table. Rows differ along the form the member states no value in (absent,
/// `null`), and along the COUNT of entries an array already carries (none, one,
/// two, three) — what the rule generalises over.
fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "the member left out entirely",
            submitted: Submitted::Absent,
        },
        Case {
            what: "the member present as null",
            submitted: Submitted::Null,
        },
        Case {
            what: "an empty array",
            submitted: Submitted::Entries(0),
        },
        Case {
            what: "an array of one entry",
            submitted: Submitted::Entries(1),
        },
        Case {
            what: "an array of two entries",
            submitted: Submitted::Entries(2),
        },
        Case {
            what: "an array of three entries",
            submitted: Submitted::Entries(3),
        },
    ]
}

/// Scan `sbom` and return the array the report carries at `path`.
async fn scanned_array(
    router: &MultiServiceRouter,
    sbom: &Value,
    path: &str,
    what: &str,
) -> Vec<Value> {
    let request = json!({ "sbom": sbom.clone(), "outputFormat": CYCLONEDX_FORMAT });
    let (status, response) = post_scan(router, &request).await;
    assert_eq!(
        status, 200,
        "case {what:?}: expected HTTP 200, got {status}: {response}"
    );
    let reported = response.pointer(path).cloned().unwrap_or(Value::Null);
    assert!(
        reported.is_array(),
        "case {what:?}: expected the report to carry an array at {path}, got {reported}"
    );
    reported.as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn every_member_the_report_appends_at_keeps_the_submitted_entries_first() {
    let (_engine, router) = emulator();
    for site in sites() {
        // What the scan appends of its OWN at this member, read from a document
        // submitting nothing there: the entries every case below must find after
        // whatever it submitted.
        let mut bare = base_document();
        (site.place)(&mut bare, None);
        let own = scanned_array(&router, &bare, site.report_path, site.what).await;
        assert!(
            !own.is_empty(),
            "site {:?}: the scan must append entries of its own at {}, got {own:?}",
            site.what,
            site.report_path
        );

        for case in cases() {
            let (value, kept) = case.submitted.place(site.entry);
            let mut sbom = base_document();
            (site.place)(&mut sbom, value);
            let what = format!("{} with {}", site.what, case.what);
            let reported = scanned_array(&router, &sbom, site.report_path, &what).await;

            assert_eq!(
                reported.get(..kept.len()).map(<[Value]>::to_vec),
                Some(kept.clone()),
                "case {what:?}: expected the submitted entries {kept:?} first, unchanged and in \
                 submitted order, got {reported:?}"
            );
            let expected: Vec<Value> = kept.iter().chain(own.iter()).cloned().collect();
            assert_eq!(
                reported, expected,
                "case {what:?}: expected the submitted entries followed by the scan's own \
                 {own:?}, got {reported:?}"
            );
        }
    }
}
