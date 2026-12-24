// SPDX-License-Identifier: CC0-1.0

//! A `bom-ref` carrying a JSON type CycloneDX does not type it, at a site the
//! answered report keeps verbatim.
//!
//! RULE: CycloneDX types `bom-ref` a string wherever a document may carry one,
//! so a submitted document holding the member with any other JSON type is
//! refused HTTP 400 `ValidationException` naming that member — at a site the
//! report copies over unchanged (a `services[]` entry, a submitted
//! `vulnerabilities[]` node, a component's `pedigree` ancestor, a
//! `compositions[]` entry, …) exactly as at the sites a component of the report
//! is built from, which `scan_sbom_refusals.rs` already pins. A value no
//! accessor can read as a ref is a value the uniqueness rule cannot be applied
//! to, and the report cannot rename the site: accepting one answers a 200 whose
//! `sbom`, presented as a CycloneDX 1.5 BOM, may name two of its elements by one
//! ref.
//!
//! `scan_carried_ref_collisions.rs` drives the UNIQUENESS half of the same
//! invariant for the string spelling at those sites; the rows here differ along
//! what the rule generalises over: the JSON TYPE sent for the member (number,
//! boolean, array, object), the SITE it sits at, the DEPTH of that site, and
//! whether the document repeats the value at a second site at all. The accepted
//! table is the same sites carrying the member as the string CycloneDX types it,
//! or as `null` — which states no ref and is read as absent, as every other
//! member of this document is.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, the refusal sentence of
//! `scan_sbom_refusals.rs` and the answered-document ref walk of
//! `scan_carried_ref_collisions.rs`, through the `super` path the test crate
//! root gives them.

use super::scan_carried_ref_collisions::bom_refs;
use super::scan_sbom::{emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};

/// The `outputFormat` whose report IS the submitted document augmented, and so
/// the one every carried-over site reaches.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// The error code the model gives an input-SBOM refusal, as the protocol's
/// discriminator carries it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Every JSON type that is not a string, excluding `null` — which states no
/// value at all and is read as absent, as the accepted table below pins.
fn non_string_values() -> Vec<(&'static str, Value)> {
    vec![
        ("a number", json!(5)),
        ("a boolean", json!(true)),
        ("an array", json!(["dup"])),
        ("an object", json!({ "value": "dup" })),
    ]
}

/// A coordinate the advisory catalog holds a rule for, submitted WITHOUT a
/// `bom-ref` so the scan identifies it itself. The catalog is
/// `src/state.rs::seed_vulnerability_db`.
fn vulnerable_component() -> Value {
    json!({
        "type": "library",
        "name": "lodash",
        "version": "4.17.20",
        "purl": "pkg:npm/lodash@4.17.20",
    })
}

/// A valid CycloneDX 1.5 BOM carrying `components`, with each of `members`
/// written at the document level.
fn bom_with(members: Vec<(&str, Value)>, components: Vec<Value>) -> Value {
    let mut document = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "components": components,
    });
    for (member, value) in members {
        document[member] = value;
    }
    document
}

/// The scanned component of [`vulnerable_component`] carrying a `pedigree`
/// ancestor whose `bom-ref` is `bom_ref`.
fn component_with_ancestor(bom_ref: Value) -> Value {
    let mut component = vulnerable_component();
    component["pedigree"] = json!({
        "ancestors": [
            {
                "type": "library",
                "name": "lodash",
                "version": "4.17.19",
                "bom-ref": bom_ref,
            }
        ]
    });
    component
}

/// One site the report keeps verbatim: how a row names it, and the document
/// that carries the given value at that site's `bom-ref`.
struct KeptSite {
    site: &'static str,
    document: fn(Value) -> Value,
}

/// The kept sites a document may name an element at. Every one of them is a
/// site the report copies over verbatim, named in
/// `src/ops/scan_sbom.rs::ReportRefs::carried_over`.
fn kept_sites() -> Vec<KeptSite> {
    vec![
        KeptSite {
            site: "a document-level services[] entry",
            document: |bom_ref| {
                bom_with(
                    vec![("services", json!([{ "name": "billing", "bom-ref": bom_ref }]))],
                    vec![vulnerable_component()],
                )
            },
        },
        KeptSite {
            site: "a metadata.tools services[] entry",
            document: |bom_ref| {
                bom_with(
                    vec![(
                        "metadata",
                        json!({
                            "tools": {
                                "services": [{ "name": "sbom-api", "bom-ref": bom_ref }]
                            }
                        }),
                    )],
                    vec![vulnerable_component()],
                )
            },
        },
        KeptSite {
            site: "a submitted vulnerabilities[] node",
            document: |bom_ref| {
                bom_with(
                    vec![(
                        "vulnerabilities",
                        json!([{ "bom-ref": bom_ref, "id": "CVE-1999-0001" }]),
                    )],
                    vec![vulnerable_component()],
                )
            },
        },
        // CycloneDX 1.5 names an aggregate of the BOM by a ref too, at a member
        // this scan reads nothing off — the walk is over the member NAME, so the
        // rule reaches it just the same.
        KeptSite {
            site: "a compositions[] entry",
            document: |bom_ref| {
                bom_with(
                    vec![(
                        "compositions",
                        json!([{ "aggregate": "complete", "bom-ref": bom_ref }]),
                    )],
                    vec![vulnerable_component()],
                )
            },
        },
        KeptSite {
            site: "a scanned component's pedigree ancestor",
            document: |bom_ref| bom_with(Vec::new(), vec![component_with_ancestor(bom_ref)]),
        },
        // The same site two assembly levels down: the rule is about the member,
        // not about the depth the document carries it at.
        KeptSite {
            site: "an assembly child's pedigree ancestor",
            document: |bom_ref| {
                bom_with(
                    Vec::new(),
                    vec![json!({
                        "type": "application",
                        "name": "app-tree",
                        "version": "1.0.0",
                        "components": [{
                            "type": "application",
                            "name": "sub-tree",
                            "version": "1.0.0",
                            "components": [component_with_ancestor(bom_ref)],
                        }],
                    })],
                )
            },
        },
    ]
}

/// One row: a submitted document and what it carries the member as, and where.
struct Case {
    what: String,
    document: Value,
}

/// Every kept site crossed with every JSON type that is not a string, plus the
/// repeat that makes the answered document ambiguous: one value at TWO kept
/// sites, which the string spelling is already refused for.
fn mistyped_cases() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for KeptSite { site, document } in kept_sites() {
        for (typed, value) in non_string_values() {
            cases.push(Case {
                what: format!("{site} whose bom-ref is {typed}"),
                document: document(value),
            });
        }
    }
    cases.push(Case {
        what: "two vulnerabilities[] nodes carrying one non-string bom-ref".to_string(),
        document: bom_with(
            vec![(
                "vulnerabilities",
                json!([
                    { "bom-ref": 5, "id": "CVE-1999-0001" },
                    { "bom-ref": 5, "id": "CVE-1999-0002" },
                ]),
            )],
            vec![vulnerable_component()],
        ),
    });
    cases.push(Case {
        what: "a service and a vulnerability node carrying one non-string bom-ref".to_string(),
        document: bom_with(
            vec![
                ("services", json!([{ "name": "billing", "bom-ref": [1, 2] }])),
                (
                    "vulnerabilities",
                    json!([{ "bom-ref": [1, 2], "id": "CVE-1999-0001" }]),
                ),
            ],
            vec![vulnerable_component()],
        ),
    });
    cases
}

/// The same sites carrying the member as a value it CAN hold: the string
/// CycloneDX types it, and `null`, which states no ref.
fn accepted_cases() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for KeptSite { site, document } in kept_sites() {
        cases.push(Case {
            what: format!("{site} naming itself by a string"),
            document: document(json!("kept-1")),
        });
        cases.push(Case {
            what: format!("{site} whose bom-ref is null"),
            document: document(Value::Null),
        });
    }
    cases
}

/// A `bom-ref` of any non-string JSON type at a site the report keeps verbatim
/// is refused for that member, with the sentence and the body every input-SBOM
/// refusal carries, and no report beside it.
#[tokio::test]
async fn a_non_string_ref_at_a_kept_site_is_refused() {
    let expected = invalid_value("bom-ref");
    for case in mistyped_cases() {
        let (_engine, router) = emulator();
        let request = json!({ "sbom": case.document, "outputFormat": CYCLONEDX_FORMAT });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {response}",
            case.what
        );
        assert_eq!(
            response["__type"].as_str(),
            Some(VALIDATION_EXCEPTION),
            "case {:?}: expected the {VALIDATION_EXCEPTION} discriminator, got {response}",
            case.what
        );
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected message {expected:?}, got {response}",
            case.what
        );
        assert!(
            response.get("sbom").is_none(),
            "case {:?}: a refused call carries no report, got {response}",
            case.what
        );
    }
}

/// The refusal is about the TYPE and not about the sites: the same documents
/// carrying the member as a string, or as the `null` that states no ref, are
/// scanned, and every ref of the answered document names exactly one element of
/// it.
#[tokio::test]
async fn a_kept_site_carrying_a_readable_ref_is_scanned() {
    for case in accepted_cases() {
        let (_engine, router) = emulator();
        let request = json!({ "sbom": case.document, "outputFormat": CYCLONEDX_FORMAT });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status}: {response}",
            case.what
        );

        let mut answered = Vec::new();
        bom_refs(&response["sbom"], "sbom", &mut answered);
        for (index, (path, value)) in answered.iter().enumerate() {
            let repeat = answered
                .iter()
                .skip(index + 1)
                .find(|(_, other)| other == value);
            assert!(
                repeat.is_none(),
                "case {:?}: {value:?} names two elements of the answered document, at {path} \
                 and at {}; every bom-ref in it is {answered:?}",
                case.what,
                repeat.map(|(other, _)| other.as_str()).unwrap_or_default()
            );
        }

        let ids: Vec<String> = response["sbom"]["vulnerabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|node| node["id"].as_str().map(str::to_string))
            .collect();
        assert!(
            ids.iter().any(|id| id == "CVE-2021-23337"),
            "case {:?}: the vulnerable component is still ruled on, got {ids:?}",
            case.what
        );
    }
}
