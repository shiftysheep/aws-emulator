Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 730c162b20bf5331fb28f76b889668fda2a57fc4

# The "an empty string states no value" rule is copy-pasted at four sites instead of being stated once beside the absent-or-null rule

_Filed: 2026-12-27T14:24:36Z_
_Operation: ScanSbom | Class: maintainability_

> _Note: this issue was identified against the code base at commit `730c162b20bf5331fb28f76b889668fda2a57fc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate centralises the "what states no value" decision for a submitted member in exactly one place — `submitted_member` — which the module itself advertises as "The ONE place the decision every `submitted_*` accessor takes BEFORE it looks at the type it accepts is stated". But that one place only decides ABSENT and `null`. The other half of the same decision — that an EMPTY string states no value either, which the crate states explicitly ("An EMPTY name states no name, exactly as an absent member does.") — is implemented inline at four separate sites, each with its own `is_empty()` predicate:

1. `submitted_bom_ref` (empty ref -> no ref),
2. `required_component_name` (empty name -> no name -> refusal),
3. `cyclonedx_report`'s `serialNumber` reading (empty serial -> names no instance -> stamp the derived URN),
4. `resolve_component_tree`'s purl version (empty version -> fall back to the component's `version`), which is a second copy of the very same check `parse_purl` already makes one function earlier.

Four copies of one predicate for one rule, in the same file, so they can drift: a site added next to any of them reads `""` as a VALUE unless its author remembers to re-add the filter, which is exactly the drift the already-fixed centralisation of the absent-or-null half (`.../maintainability--r12`) was filed to prevent. The empty-string half was left behind.

The fix is the same shape as that one: state the empty-string reading once (an accessor beside `submitted_string`, or an extra read in `submitted_member`) and have these sites call it. No response changes and no test changes: every site keeps the consequence it has today (no ref / refusal / stamp the URN / fall back to the declared version).

## Evidence

All quotes from `services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs`.

The single-source claim this crate makes for the decision, scan_sbom.rs:1047-1051:
```
/// The ONE place the decision every `submitted_*` accessor takes BEFORE it
/// looks at the type it accepts is stated: a member that is absent, or present
/// as the JSON literal `null`, states NO VALUE and is read exactly as an absent
/// member is;
```

The rule the crate states for an EMPTY value, scan_sbom.rs:1422:
```
/// CycloneDX 1.5 BOM: a consumer reading it would find a component it cannot
/// identify. An EMPTY name states no name, exactly as an absent member does.
```

Copy 1 — scan_sbom.rs:1359 (`submitted_bom_ref`):
```
    let Some(submitted) = submitted_string(object, "bom-ref")?.filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
```

Copy 2 — scan_sbom.rs:1424-1426 (`required_component_name`):
```
    submitted_string(object, "name")?
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid(SbomDefect::InvalidValue("name")))
```

Copy 3 — scan_sbom.rs:2906-2907 (`cyclonedx_report`), under the comment at 2902-2903 "only when the submitted document names none (or names an empty one, which identifies nothing)":
```
    let submitted_serial =
        submitted_serial_number(&report)?.is_some_and(|serial| !serial.is_empty());
```

Copy 4 — scan_sbom.rs:1912-1916 (`resolve_component_tree`):
```
                let version = parsed
                    .version
                    .as_deref()
                    .filter(|v| !v.is_empty())
                    .unwrap_or(declared_version)
```
which re-decides what `parse_purl` already decided at scan_sbom.rs:835-838:
```
    let (path, version) = match rest.rsplit_once('@') {
        Some((path, version)) if !version.is_empty() => (path, Some(version)),
        Some((path, _)) => (path, None),
```
so `ParsedPurl::version` is never `Some("")` and the second filter is a redundant copy of the first.

Test coverage that pins every consequence (so the consolidation must leave them green):
* `tests/all/scan_sbom_component_required_name.rs:46-51` — "a name present as the empty string" (copy 2);
* `tests/all/scan_sbom_serial_number_readings.rs:97-104` — `what: "an empty serialNumber", sent: Some(json!("")), read: Some(""), names_an_instance: false` (copy 3);
* `tests/all/scan_carried_ref_collisions.rs:266-275` — "an empty ref at two sites" (the carried-site reading that deliberately does NOT apply the filter, and must keep not applying it);
* `tests/all/scan_sbom_component_requiredness.rs:140-141` — "an entry whose name is empty".

## Steps to Reproduce

1. Open `services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs` and read `submitted_member` (line 1058) with its doc at 1047-1051: the absent-or-`null` half of "states no value" is deliberately stated in exactly one place.
2. Grep the same file for `is_empty()` on a submitted string: lines 1359, 1425, 1915 and 2907 each re-decide the EMPTY half of that same rule inline, once per call site.
3. Compare line 1915 with line 836: `parse_purl` already drops an empty version, so `resolve_component_tree`'s filter is a second copy of that one check.
4. Note that the crate states the rule as one rule at line 1422 ("An EMPTY name states no name, exactly as an absent member does."), so the four inline predicates are four copies of a single documented decision and can drift independently.
5. Confirm the consolidation is behaviour-preserving by running the tests that pin each consequence: `scan_sbom_component_required_name.rs`, `scan_sbom_serial_number_readings.rs`, `scan_sbom_component_requiredness.rs` and `scan_carried_ref_collisions.rs`.
