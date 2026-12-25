Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: d17959dd37f0cfcba38ddef99b14547d38a47cd9

# The CycloneDX report echoes a submitted `components: null` verbatim instead of writing the resolved component tree, the one null-as-absent member the report does not write

_Filed: 2026-12-19T20:46:24Z_
_Operation: ScanSbom | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d17959dd37f0cfcba38ddef99b14547d38a47cd9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A `components` member present as the JSON literal `null` is ACCEPTED by this handler and read as stating no component list (`submitted_array`, which `submitted_components` delegates to, answers `None` for `None | Some(Value::Null)`). The scan therefore resolves zero components, reports `componentCount: 0`, and `ParsedSbom::components_value` is `None`.

In the `CYCLONE_DX_1_5` form the report is built as `submitted.clone()` and the resolved component tree is written back only when `parsed.components_value` is `Some`. For a submitted `components: null` nothing is written, so the caller's `null` survives untouched into a document the same function declares `bomFormat: "CycloneDX"` / `specVersion: "1.5"`. The answered report's `components` is then NOT "the resolved component tree" the code says it is (scan_sbom.rs:2484-2486) — it is a value the scan never resolved, never stamped a `bom-ref` on and never annotated with a skip reason. The same holds one level down: `resolve_component_tree` clones an assembly entry and re-stamps `components` only when the member holds an array, so a nested `components: null` is likewise carried into the answered document.

`components` is the ONLY member governed by the null-is-absent rule that the report leaves as the submitted `null`. Every sibling member the report builds from is written as the typed value it holds when the submitted one is read as absent: `version: null` gets the schema default `1` stamped over it, `metadata: null` is replaced by the object the scan builds, `metadata.properties: null` and `metadata.tools.services: null` by arrays, `metadata.tools: null` by an object, and a document-level `vulnerabilities: null` by the findings array. So one and the same input class — "the member is present as `null`, i.e. states no value" — is answered as a normalized value at six members and as a bare `null` at the seventh.

## Evidence

The accessor's own rule, services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:908-918:
```
/// A member present as `null` states no value, which is read as absent exactly
/// as an absent member is.
fn submitted_array<'o>(
...
    match object.get(member) {
        None | Some(Value::Null) => Ok(None),
```
and `parse_sbom` restating it for this very member — scan_sbom.rs:1716-1725:
```
    // The same accessor every assembly level reads this member through, so the
    // document level cannot drift from them about what `components` may hold:
    // `None` is the absent-or-`null` document that carries no component list.
    let Some(components) = submitted_components(object)? else {
        return Ok(ParsedSbom {
            components_value: None,
```

The report is the submitted document plus the scan's data — scan_sbom.rs:2447:
```
    let mut report = submitted.clone();
```
and `components` is written back only when the member held an array — scan_sbom.rs:2484-2491:
```
    // The resolved component tree, with the `bom-ref` this scan assigned on
    // every entry — the ref each `affects[].ref` resolves to — and the
    // scanner's own annotation on every component it drew no conclusion about.
    if let Some(components) = &parsed.components_value {
        let mut components = components.clone();
        annotate_skipped_components(&mut components, skipped, 0)?;
        report.insert("components".to_string(), components);
    }
```
so with `components: null` the clone's `null` is what the response carries, under the `bomFormat`/`specVersion` the same function stamps at scan_sbom.rs:2451-2458.

Both sides of the inconsistency sit in that one function. `version` — scan_sbom.rs:2474-2482:
```
    // `version` is the BOM's own revision number. It is PRESERVED as submitted —
    // ... A member present as `null` states no value, so it is read
    // as absent and the default is stamped over it
    if submitted_bom_version(&report)?.is_none() {
        report.insert("version".to_string(), json!(1));
    }
```
`metadata` — scan_sbom.rs:2495-2498 and 2541:
```
    let mut metadata = match submitted_metadata(&report)? {
        Some(existing) => existing.clone(),
        None => Map::new(),
    };
...
    report.insert("metadata".to_string(), Value::Object(metadata));
```
`metadata.properties` — scan_sbom.rs:2534-2539 (`None => Vec::new()` then `metadata.insert("properties".to_string(), Value::Array(properties))`), `metadata.tools.services` — scan_sbom.rs:2524-2529, and `vulnerabilities` — scan_sbom.rs:2552-2561:
```
    let mut vulnerabilities = match submitted_vulnerabilities(&report)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
...
    report.insert("vulnerabilities".to_string(), Value::Array(vulnerabilities));
```

The crate's own rule about not stating a member it holds no value for — tests/all/scan_report_absent_members.rs:342-344:
```
/// No member of an Inspector-native report is the JSON literal `null`: the whole
/// report is computed from the scan, so every member of it is a value the scan
/// holds.
```

Test coverage: the null input class is enumerated and pinned as SCANNABLE, but only for the default (Inspector) form and only on status/`sbom` being an object, so nothing pins the CycloneDX body for it — tests/all/scan_sbom_components_member.rs:53-57:
```
        Case {
            what: "components present as null",
            value: Some(Value::Null),
            scannable: true,
        },
```
and tests/all/scan_sbom_components_member.rs:170-181 asserts only `status == 200` and `response["sbom"].is_object()`. No test states a reason for carrying the `null` through.

## Steps to Reproduce

1. POST /scan/sbom with `{"sbom": {"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"components":null}, "outputFormat":"CYCLONE_DX_1_5"}`.
2. Observe HTTP 200 and `response["sbom"]["components"]` is the JSON literal `null` — the submitted value, not a component list the scan resolved, inside a body whose `bomFormat`/`specVersion` the handler itself stamped as CycloneDX 1.5.
3. Send the same document with `"version": null`, then `"metadata": null`, then `"vulnerabilities": null` instead: each comes back normalized (`version: 1`, a `metadata` object carrying `timestamp`/`tools`/`properties`, a `vulnerabilities` array) — the same null-as-absent input class answered as a value at every member except `components`.
4. Send a valid document whose single top-level component is an assembly (`{"type":"application","bom-ref":"a","name":"assembly","components":null}`) with `outputFormat=CYCLONE_DX_1_5`: the answered entry still carries `"components": null` beside the `bom-ref` the scan re-stamped on it.
