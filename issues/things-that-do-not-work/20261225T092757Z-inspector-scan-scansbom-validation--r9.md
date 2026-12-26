Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: d4ddc8b5362ac59f9b11d44b958438addb4d3772

# A 1.4 metadata.tools[] entry's nested components[] is depth-bounded one level shallower than the identical member at every other component site

_Filed: 2026-12-25T09:27:57Z_
_Operation: ScanSbom | Class: validation_

> _Note: this issue was identified against the code base at commit `d4ddc8b5362ac59f9b11d44b958438addb4d3772`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`validate_component_subtree` is the crate's ONE rule for a `components[]` array the report carries over verbatim, and it bounds the walk with `if depth > MAX_COMPONENT_NESTING`. The rule is reached from three sites, and two of them seed the walk at depth 0 while the third seeds it at depth 1:

* `metadata.component`'s own assembly — `validate_component_subtree(children, 0)`
* the 1.5 `metadata.tools.components[]` — `validate_component_subtree(components, 0)`
* a deprecated 1.4 `metadata.tools[]` entry's assembly — `validate_component_subtree(children, 1)`

Nothing in the crate states why the third site measures the same bound from a different origin, and the crate's own tests define the measurement as "counting the top of an array as level 0". The consequence is an off-by-one divergence on exactly the member the crate says is read by one rule wherever it is submitted: an assembly chain of `MAX_COMPONENT_NESTING + 1` components is ACCEPTED (HTTP 200, carried over into the report) when it is submitted at `metadata.tools.components[0]` or under `metadata.component`, and REFUSED (HTTP 400, `Input SBOM failed validation: Invalid value for "components"`) when the identical chain is submitted at `metadata.tools[0].components[0]` — even though the handler carries the deprecated array form over INTO that very 1.5 member, so the two spellings describe the same answered document.

This is not a claim about what the bound should be (16 is the crate's own number, enforced identically at the resolution and ref-collection walks, both of which also seed 0); it is that one of three callers of the single-rule helper measures that bound from a different starting level than its siblings and than the crate's tests, so one spelling of the same subtree is refused and the other is not.

## Evidence

The one rule and its bound — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1539-1554:
```
/// The rule holds at every DEPTH, not only at the top of an array: CycloneDX
/// 1.5 lets a component carry its own `components[]` (an assembly), and a
/// carried-over subtree is part of the document the response presents as a
/// CycloneDX 1.5 BOM, so a member the specification does not allow is refused
/// wherever in that subtree it was submitted.
...
fn validate_component_subtree(entries: &[Value], depth: usize) -> Result<(), ScanSbomError> {
    if depth > MAX_COMPONENT_NESTING {
        return Err(invalid(SbomDefect::InvalidValue("components")));
    }
```

Side 1 — the two sites that seed 0, src/ops/scan_sbom.rs:1267-1269 (`metadata.component`'s own assembly) and :1283-1285 (the 1.5 `metadata.tools.components[]`):
```
        if let Some(children) = submitted_components(component)? {
            validate_component_subtree(children, 0)?;
        }
...
            if let Some(components) = submitted_components(tools)? {
                validate_component_subtree(components, 0)?;
            }
```

Side 2 — the third site, which seeds 1 for the same member with no stated reason, src/ops/scan_sbom.rs:2731-2735:
```
    // An assembly's children are carried over with it, so they are components
    // of the report too and the same rule reads them.
    if let Some(children) = submitted_components(object)? {
        validate_component_subtree(children, 1)?;
    }
```

Every other walk over a submitted `components[]` array in this file also seeds 0: `collect_component_refs(entries, 0, ...)` (scan_sbom.rs:2012), `resolve_component_tree(components, 0, ...)` (scan_sbom.rs:2032), `annotate_skipped_components(&mut components, skipped, 0)` (scan_sbom.rs:2886).

The crate's own statement that the 1.4 entry's members are read by the SAME rule — tests/all/scan_sbom_tool_entry_component_members.rs:3-26:
```
//! Every member of a deprecated 1.4-style `metadata.tools[]` entry is read by
//! the rule the identically named member of a `components[]` entry is read by.
...
//! Member names and their types are the CycloneDX 1.5 component object's
//! (`bom-ref`, `purl`, `properties`, `hashes`, `externalReferences`,
//! `publisher`, `components`), the same spellings `src/ops/scan_sbom.rs` reads
//! a submitted document by.
```

How the crate measures the bound, and the value it pins as ACCEPTED at the 1.5 site — tests/all/scan_sbom_tool_object_components.rs:44-53 and :490-497:
```
/// The deepest `components[]` LEVEL the emulator reads, as
/// `src/ops/scan_sbom.rs` states it (`MAX_COMPONENT_NESTING`), counting the top
/// of an array as level 0: an assembly whose deepest component sits exactly at
/// this level is asserted accepted, and one level past it refused.
const MAX_COMPONENT_NESTING: usize = 16;
const LEVELS_AT_THE_BOUND: usize = MAX_COMPONENT_NESTING + 1;
...
            what: format!(
                "a tool component assembly reaching exactly the deepest level read \
                 ({LEVELS_AT_THE_BOUND} components deep)",
            ),
            tools: json!({ "components": [nested_tool_components(LEVELS_AT_THE_BOUND)] }),
```
and the same constants/acceptance for `metadata.component` at tests/all/scan_sbom_metadata_component.rs:44-52.

Test coverage of the gap: tests/all/scan_sbom_tool_entry_component_members.rs exercises the 1.4 entry's `components` member for JSON type (lines 144-223) but has NO depth row at all (no `nesting`/`depth`/`LEVELS_AT_THE_BOUND` occurrence in the file), so nothing pins the one-level-shallower bound this site applies.

## Steps to Reproduce

1. Build a chain of 17 (`MAX_COMPONENT_NESTING + 1`) nested components, each the only child of the one above it, exactly as tests/all/scan_sbom_tool_object_components.rs:78 `nested_tool_components(LEVELS_AT_THE_BOUND)` does.
2. POST /scan/sbom with a valid CycloneDX 1.5 document whose `metadata.tools` is the 1.5 OBJECT form: `{"components": [<the 17-level chain>]}`. It is answered HTTP 200 and the subtree is carried over — the case tests/all/scan_sbom_tool_object_components.rs:490-497 already pins.
3. POST /scan/sbom with the identical chain under the DEPRECATED 1.4 array form instead: `"tools": [{"name": "legacy-generator", "components": [<the same 17-level chain>]}]`. It is answered HTTP 400 with `Input SBOM failed validation: Invalid value for "components"`.
4. Confirm the cause: `tool_component` calls `validate_component_subtree(children, 1)` (src/ops/scan_sbom.rs:2734) so the top of that array is level 1, while `validate_report_members` calls the same helper with 0 for `metadata.component` (:1268) and for `metadata.tools.components` (:1284), and `collect_component_refs`/`resolve_component_tree`/`annotate_skipped_components` all seed 0 as well.
5. Observe that the two documents describe the same answered BOM — the handler carries the 1.4 array over into `metadata.tools.components` (src/ops/scan_sbom.rs:2910-2922) — so one spelling of one subtree is refused and the other accepted.
