// SPDX-License-Identifier: CC0-1.0

//! What the `components` member of a `CYCLONE_DX_1_5` report says, end-to-end
//! over the same router the emulator serves with.
//!
//! RULE: that member carries the component tree the scan RESOLVED — the entries
//! with the `bom-ref` this scan assigned on each — so a submitted object the
//! scan resolved no tree from gets no such member at all, and the submitted
//! member is never echoed. A member present as the JSON literal `null` states no
//! component list and is read exactly as an absent member is, so BOTH ways of
//! stating no list are answered the same way: the report for the one is the
//! report for the other.
//!
//! The rule holds at every level the member is written at — the document's own
//! member and every assembly entry of the resolved tree — because one writer
//! states it (`src/ops/scan_sbom.rs::state_resolved_components`, called by
//! `cyclonedx_report` and `resolve_component_tree`).
//!
//! The rows differ along what the rule generalises over: WHERE the member
//! stating no list sits (the document, a first-level assembly, an assembly
//! nested below one, several assemblies at once), HOW MANY components the scan
//! resolves beside it (none, one, three), and whether one of them is ruled
//! vulnerable, so the tree the findings' `affects[].ref` resolve against is the
//! answered one.
//!
//! What stays carried over as submitted is not this suite's subject: the tool
//! components of `metadata.tools` are copied verbatim, pinned by
//! `scan_sbom_tool_object_components.rs`, and the documents below submit none.
//!
//! The advisory this suite's vulnerable coordinate matches comes from
//! `src/state.rs::seed_vulnerability_db`.

use super::scan_sbom::{component, emulator, post_scan};
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `serialNumber` every document below states. A document naming none is
/// stamped with a URN derived from its own content, and the two readings of one
/// document differ in exactly that content, so the submitted value — which the
/// report preserves — is what lets the two reports be compared member for
/// member.
const SUBMITTED_SERIAL: &str = "urn:uuid:3e671687-395b-41f5-a30f-a58921a69b79";

/// The vulnerable coordinate used below, and the advisory it matches.
const VULNERABLE_PURL: &str = "pkg:npm/minimist@1.2.5";
const VULNERABLE_CVE: &str = "CVE-2021-44906";

/// A CycloneDX 1.5 document carrying `components` as submitted; the member is
/// written only when `components` is `Some`, and `Some(Value::Null)` is the
/// member present as the JSON literal `null`.
fn document(components: Option<Value>) -> Value {
    let mut document = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "serialNumber": SUBMITTED_SERIAL,
        "metadata": {
            "component": { "type": "application", "name": "test-app", "version": "1.0.0" }
        },
    });
    if let Some(components) = components {
        document["components"] = components;
    }
    document
}

/// An assembly component carrying `children` at its OWN `components` member —
/// written only when `children` is `Some`, so `Some(Value::Null)` is the member
/// present as `null` and `None` is the entry carrying no such member.
fn assembly(bom_ref: &str, children: Option<Value>) -> Value {
    let mut entry = json!({
        "type": "application",
        "bom-ref": bom_ref,
        "name": format!("assembly-{bom_ref}"),
        "version": "1.0.0",
    });
    if let Some(children) = children {
        entry["components"] = children;
    }
    entry
}

/// The component the seeded advisory store rules vulnerable.
fn vulnerable(bom_ref: &str) -> Value {
    component(bom_ref, "minimist", "1.2.5", VULNERABLE_PURL)
}

/// One submitted document, and what the scan resolves from it.
struct Case {
    what: &'static str,
    /// The document as submitted, stating no component list as the JSON literal
    /// `null` at every site this row is about.
    document: Value,
    /// How many components the scan resolves from it — the number of entries the
    /// answered tree carries a scan-assigned `bom-ref` on.
    resolved: usize,
    /// The vulnerability ids the report must list, so a row proves the tree
    /// beside a stated-none member is still resolved and ruled on.
    findings: Vec<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "the document itself states no component list",
            document: document(Some(Value::Null)),
            resolved: 0,
            findings: Vec::new(),
        },
        Case {
            what: "the document states no component list beside a vulnerability node of its own",
            document: {
                let mut submitted = document(Some(Value::Null));
                submitted["vulnerabilities"] = json!([{ "bom-ref": "carried-node", "id": "CVE-2000-0001" }]);
                submitted
            },
            resolved: 0,
            findings: vec!["CVE-2000-0001"],
        },
        Case {
            what: "a first-level assembly entry states no children",
            document: document(Some(json!([assembly("ref-assembly", Some(Value::Null))]))),
            resolved: 1,
            findings: Vec::new(),
        },
        Case {
            what: "an assembly stating no children sits beside a vulnerable sibling",
            document: document(Some(json!([
                assembly("ref-assembly", Some(Value::Null)),
                vulnerable("ref-vulnerable"),
            ]))),
            resolved: 2,
            findings: vec![VULNERABLE_CVE],
        },
        Case {
            what: "an assembly nested below another states no children",
            document: document(Some(json!([assembly(
                "ref-outer",
                Some(json!([assembly("ref-inner", Some(Value::Null))])),
            )]))),
            resolved: 2,
            findings: Vec::new(),
        },
        Case {
            what: "one assembly states no children while its sibling states a vulnerable list",
            document: document(Some(json!([
                assembly("ref-empty", Some(Value::Null)),
                assembly("ref-filled", Some(json!([vulnerable("ref-vulnerable")]))),
            ]))),
            resolved: 3,
            findings: vec![VULNERABLE_CVE],
        },
        Case {
            what: "every assembly of the document states no children",
            document: document(Some(json!([
                assembly("ref-first", Some(Value::Null)),
                assembly("ref-second", Some(Value::Null)),
                assembly("ref-third", Some(Value::Null)),
            ]))),
            resolved: 3,
            findings: Vec::new(),
        },
        Case {
            what: "a vulnerable component sits under an assembly whose own sibling states none",
            document: document(Some(json!([
                assembly(
                    "ref-outer",
                    Some(json!([
                        assembly("ref-inner", Some(Value::Null)),
                        vulnerable("ref-vulnerable"),
                    ])),
                ),
                assembly("ref-last", Some(Value::Null)),
            ]))),
            resolved: 4,
            findings: vec![VULNERABLE_CVE],
        },
    ]
}

/// The same document with every `components` member present as `null` LEFT OUT —
/// the other way one and the same input class, "this object states no component
/// list", is written.
fn with_the_member_left_out(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut out = Map::new();
            for (name, member) in members {
                if name == "components" && member.is_null() {
                    continue;
                }
                out.insert(name.clone(), with_the_member_left_out(member));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(with_the_member_left_out).collect()),
        other => other.clone(),
    }
}

/// The report `sbom` answers for `sbom` in `output_format`.
async fn report(
    router: &MultiServiceRouter,
    sbom: &Value,
    output_format: &str,
    case: &str,
) -> Value {
    let request = json!({ "sbom": sbom, "outputFormat": output_format });
    let (status, response) = post_scan(router, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?} in {output_format}: expected HTTP 200, got {status}: {response}"
    );
    response["sbom"].clone()
}

/// Every path of `value` where a member named `components` carries the JSON
/// literal `null`.
fn null_component_paths(value: &Value, path: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let child = format!("{path}.{name}");
                if name == "components" && member.is_null() {
                    out.push(child.clone());
                }
                null_component_paths(member, &child, out);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                null_component_paths(item, &format!("{path}[{index}]"), out);
            }
        }
        _ => {}
    }
}

/// The report with the one value two scans of two DIFFERENT documents must
/// differ in replaced: `metadata.timestamp` is the instant a scan was received
/// at, minted per distinct document, so it says nothing about the member under
/// test.
fn without_the_scan_instant(report: &Value) -> Value {
    let mut report = report.clone();
    if let Some(metadata) = report.get_mut("metadata").and_then(Value::as_object_mut) {
        metadata.insert("timestamp".to_string(), json!("the scan instant"));
    }
    report
}

/// Every `bom-ref` the answered component tree carries, in document order,
/// parents before children.
fn tree_refs(components: &Value, out: &mut Vec<String>) {
    let Some(entries) = components.as_array() else {
        return;
    };
    for entry in entries {
        if let Some(bom_ref) = entry["bom-ref"].as_str() {
            out.push(bom_ref.to_string());
        }
        if let Some(children) = entry.get("components") {
            tree_refs(children, out);
        }
    }
}

/// The vulnerability ids a CycloneDX report lists, in report order.
fn reported_ids(report: &Value) -> Vec<String> {
    report["vulnerabilities"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|node| node["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_report_states_no_components_member_where_the_scan_resolved_no_tree() {
    let (_engine, router) = emulator();
    for case in cases() {
        let stated_null = report(&router, &case.document, "CYCLONE_DX_1_5", case.what).await;

        let mut echoed = Vec::new();
        null_component_paths(&stated_null, "sbom", &mut echoed);
        assert!(
            echoed.is_empty(),
            "case {:?}: the report states the member only where the scan resolved a tree, got \
             null at {echoed:?} in {stated_null}",
            case.what
        );

        // The two ways of stating no component list are read as one, so they are
        // answered as one: the whole report, member for member.
        let left_out = report(
            &router,
            &with_the_member_left_out(&case.document),
            "CYCLONE_DX_1_5",
            case.what,
        )
        .await;
        assert_eq!(
            without_the_scan_instant(&stated_null),
            without_the_scan_instant(&left_out),
            "case {:?}: a member stating no component list is answered as an absent one; got \
             {stated_null} for the stated null and {left_out} for the omitted member",
            case.what
        );
    }
}

#[tokio::test]
async fn the_member_the_report_states_is_the_tree_the_scan_resolved() {
    let (_engine, router) = emulator();
    for case in cases() {
        let report_value = report(&router, &case.document, "CYCLONE_DX_1_5", case.what).await;

        // Every resolved component is in the answered tree, each under the ref
        // this scan assigned it — none under the ref the document submitted.
        let mut refs = Vec::new();
        tree_refs(&report_value["components"], &mut refs);
        assert_eq!(
            refs.len(),
            case.resolved,
            "case {:?}: expected {} resolved entries in the answered tree, got {refs:?} in {}",
            case.what,
            case.resolved,
            report_value["components"]
        );
        let unique: std::collections::BTreeSet<&String> = refs.iter().collect();
        assert_eq!(
            unique.len(),
            refs.len(),
            "case {:?}: one ref names one component of the report, got {refs:?}",
            case.what
        );
        for bom_ref in &refs {
            assert!(
                !case.document.to_string().contains(&format!("\"{bom_ref}\"")),
                "case {:?}: expected a scan-assigned ref, got the submitted {bom_ref:?}",
                case.what
            );
        }

        // And the findings are drawn against THAT tree: a report that dropped
        // the member would leave an `affects[].ref` resolving to nothing.
        assert_eq!(
            reported_ids(&report_value),
            case.findings
                .iter()
                .map(|id| (*id).to_string())
                .collect::<Vec<String>>(),
            "case {:?}: expected the findings {:?}, got {}",
            case.what,
            case.findings,
            report_value["vulnerabilities"]
        );
        for node in report_value["vulnerabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            for affected in node["affects"].as_array().cloned().unwrap_or_default() {
                let Some(target) = affected["ref"].as_str() else {
                    continue;
                };
                assert!(
                    refs.iter().any(|bom_ref| bom_ref == target),
                    "case {:?}: the affected ref {target:?} must name a component of the \
                     answered tree {refs:?}",
                    case.what
                );
            }
        }
    }
}

/// The same resolution the CycloneDX tree states is what the Inspector-native
/// forms count: a member stating no component list adds no component to the
/// scan, at the document level or inside an assembly.
#[tokio::test]
async fn the_inspector_form_counts_the_same_resolved_components() {
    let (_engine, router) = emulator();
    for case in cases() {
        for output_format in ["INSPECTOR", "INSPECTOR_ALT"] {
            let report_value = report(&router, &case.document, output_format, case.what).await;
            assert_eq!(
                report_value["componentCount"].as_u64(),
                Some(case.resolved as u64),
                "case {:?} in {output_format}: expected {} resolved components, got {report_value}",
                case.what,
                case.resolved
            );
        }
    }
}
