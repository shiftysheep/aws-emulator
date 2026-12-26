Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 79dc0830ac2d376e4bd253dd02841a13c43a1847

# The preserve-and-append rule for a submitted array the report writes into is implemented three times (append_properties plus inline services and vulnerabilities)

_Filed: 2026-12-24T05:46:29Z_
_Operation: ScanSbom | Class: maintainability_

> _Note: this issue was identified against the code base at commit `79dc0830ac2d376e4bd253dd02841a13c43a1847`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The CycloneDX report writes the scan's own entries into three submitted arrays — a component's/`metadata`'s `properties`, `metadata.tools.services`, and the document's `vulnerabilities`. All three follow one rule, which the crate's own documentation and its test suites state as ONE rule: read the member through its accessor (absent or `null` states no value and yields an empty list, another JSON type is refused), keep the submitted entries first and in submitted order, append the scan's entries after them, and write the result back as a JSON array.

The crate owns a single-writer helper for exactly that rule, `append_properties`, whose doc says it is "The one place the report WRITES this member" so the type decision "is stated ONCE for the sites that CHECK a submitted document and the sites that WRITE the report". But `cyclonedx_report` re-implements the identical match-clone-extend-insert sequence inline twice more — once for `services` (scan_sbom.rs:2791-2796) and once for `vulnerabilities` (scan_sbom.rs:2814-2823) — and the comment above the second copy even says it is done "exactly as the arrays above are". Three copies of one rule can drift: a change to how an absent-or-`null` member is seeded, to the order submitted entries are kept in, or to the value the member is written back as, now has to be made in three places, and a change made in one of them silently diverges from the other two for the sibling member.

The fix is to route all three sites through one `append_array(object, member, entries)` helper built on the existing `submitted_array` accessor (which `submitted_properties`, `submitted_services` and `submitted_vulnerabilities` already all delegate to). Every response body and every existing test stays byte-identical: each copy already inserts `Value::Array(submitted_entries ++ scan_entries)` at the same member.

## Evidence

The single-writer helper and its stated intent — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:991-1012:
```
/// The one place the report WRITES this member, for both the sites it appends
/// at — a skipped component's own annotation
/// ([`annotate_skipped_components`]) and the scan summary on the document's
/// `metadata` ([`cyclonedx_report`]). The type decision is taken from
/// [`submitted_properties`], so what the member may hold, and the refusal class
/// and member name a value of another type is refused with, is stated ONCE for
/// the sites that CHECK a submitted document and the sites that WRITE the
/// report: an object stating no value — the member absent, or present as
/// `null` — takes the appended entries as its first ones, and a value of
/// another JSON type is refused rather than overwritten.
fn append_properties(
    object: &mut Map<String, Value>,
    entries: Vec<Value>,
) -> Result<(), ScanSbomError> {
    let mut properties = match submitted_properties(object)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
    properties.extend(entries);
    object.insert("properties".to_string(), Value::Array(properties));
    Ok(())
}
```

Copy two, the same rule inline for `services` — src/ops/scan_sbom.rs:2791-2796:
```
    let mut services = match submitted_services(&tools)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
    services.push(scanner_service(stamp.scanner_version));
    tools.insert("services".to_string(), Value::Array(services));
```

Copy three, the same rule inline for `vulnerabilities`, with the comment that names it as the same rule — src/ops/scan_sbom.rs:2805-2823:
```
    // The scan's findings are APPENDED to whatever vulnerability nodes the
    // submitted document already carried, exactly as the arrays above are: this
    // is the member the report writes its own result at, and a report that
    // replaced it would answer 200 while discarding every node the caller sent.
...
    let mut vulnerabilities = match submitted_vulnerabilities(&report)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
...
    report.insert("vulnerabilities".to_string(), Value::Array(vulnerabilities));
```

The crate's tests assert it is ONE rule across all three members, so the consolidation is covered:
* tests/all/scan_sbom_array_members.rs:3-16 — "ONE rule for every submitted member CycloneDX types as an array, asserted over every such member the handler reads — `components` at the document and at an assembly entry, `properties` on the document's `metadata` and on a component, `services` on `metadata.tools`, and the document's own `vulnerabilities`. … The handler states that rule in ONE accessor that every one of those members is read through", with the site table naming all three append sites at lines 157-184 (`/sbom/metadata/properties`, `/sbom/metadata/tools/services`, `/sbom/vulnerabilities`).
* tests/all/scan_sbom_submitted_vulnerabilities.rs:7-11 — "The rule, the one every array member the scan writes into is read by: the submitted entries are carried into the report FIRST, unchanged and in submitted order, and the scan's own entries are APPENDED after them".
* tests/all/scan_sbom_properties_append.rs:11-12 — "The report appends at two sites — a skipped component's own `properties` and the scan summary on the document's `metadata.properties`".

## Steps to Reproduce

1. Read services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1001-1012 — the `append_properties` helper that holds the preserve-and-append rule for a submitted array the report writes into, documented as "The one place the report WRITES this member".
2. Read src/ops/scan_sbom.rs:2791-2796 — the same match-clone-extend-insert sequence written out inline for `metadata.tools.services`, bypassing the helper.
3. Read src/ops/scan_sbom.rs:2814-2823 — the same sequence a third time for the document's `vulnerabilities`, under a comment saying it is done "exactly as the arrays above are".
4. Observe that changing any part of the rule (how absent-or-`null` is seeded, that submitted entries come first, that the member is written back as an array) in one of the three copies leaves the other two on the old rule for their sibling member.
5. Confirm the consolidation is behaviour-preserving and test-covered by running tests/all/scan_sbom_array_members.rs (all three append sites), tests/all/scan_sbom_properties_append.rs and tests/all/scan_sbom_submitted_vulnerabilities.rs: each copy already inserts `Value::Array(submitted ++ appended)` at the same member, so responses are unchanged.
