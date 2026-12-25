Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 6f8fc9309ccd3e3714c91de8cee20645006dcd75

# Duplicate-component detection compares the raw version string while the advisory lookup reduces it, so one package carried twice under two spellings of one release is ruled on twice

_Filed: 2026-12-25T05:02:18Z_
_Operation: ScanSbom | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6f8fc9309ccd3e3714c91de8cee20645006dcd75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`scanDuplicates` is implemented by `duplicate_component_refs`, which marks a `components[]` entry as a duplicate when it resolves to a coordinate an earlier entry already resolved to. Its own documentation states that the coordinate is folded EXACTLY as the advisory lookup folds it, "so two entries are one package here exactly when the lookup would read them as one". The code only holds that for three of the four parts: the ecosystem, distribution and package name go through `crate::state::lookup_key` (the same folding the index uses), but the fourth part — the release — is pushed into the key as the RAW submitted string (`component.version.clone()`), while the lookup reads the release through `crate::state::normalize_version` (called by `version_in_range`, which `matching_advisories` filters every candidate advisory with).

The crate's own `version_in_range` documentation says why the lookup reduces it: "a package version as it appears in an SBOM carries decorations an advisory's bounds never do (a `v` prefix, a Debian epoch, a distribution release suffix)". So two entries for ONE package release spelled `3.0.6` and `3.0.6-1ubuntu1` (or `1:3.0.6`, or `v3.0.6`) are read by the lookup as the same release and therefore match the IDENTICAL advisory set — the lookup "would read them as one" — yet `duplicate_component_refs` keys them as two coordinates, so neither is marked a duplicate and both are scanned even though the request did not ask for duplicates.

Consequences on a request that states nothing for `scanDuplicates` (documented default false, "the scan skips them"): the report carries two vulnerability nodes for one package, `ScanSummary::of` counts the same advisory twice in the per-severity totals (`vulnerability_count` / the `…:critical_vulnerabilities` CycloneDX properties) and `findingCount`, and `ScanRecord::finding_ids` records the advisory twice — i.e. the scan does exactly what the handler's own module doc says the flag prevents ("one package carried twice is ruled on once"). The crate already owns the folding helper the duplicate test needs (`crate::state::normalize_version`, public and used by the matching path); this path simply does not call it, while the sibling parts of the very same key do go through the shared `lookup_key` helper.

## Evidence

Side 1 — the duplicate test claims it folds the coordinate exactly as the lookup does, then keys on the raw version string (services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:420-441):
```
/// The coordinate is folded exactly as the advisory lookup folds it
/// ([`crate::state::lookup_key`]) with the resolved release beside it, so two
/// entries are one package here exactly when the lookup would read them as one.
...
fn duplicate_component_refs(components: &[ScannedComponent]) -> BTreeSet<String> {
    ...
        let (package_type, distribution, package_name) = crate::state::lookup_key(
            &component.package_type,
            component.distribution(),
            &component.package_name,
        );
        let coordinate = (
            package_type,
            distribution,
            package_name,
            component.version.clone(),
        );
        if !seen.insert(coordinate) {
```

Side 2 — the lookup does NOT read the release as the raw string; it reduces it first, and says why (services/service-com-amazonaws-inspectorscan-inspectorscan/src/state.rs:597-627):
```
/// Does `version` fall inside the release interval `range`?
///
/// `version` is first reduced to its upstream release numbers by
/// [`normalize_version`], because a package version as it appears in an SBOM
/// carries decorations an advisory's bounds never do (a `v` prefix, a Debian
/// epoch, a distribution release suffix).
...
pub fn version_in_range(version: &str, range: &VersionRange) -> bool {
    let Some(parsed) = normalize_version(version) else {
```
and that is the function the per-component lookup filters with — state.rs:341-351:
```
        candidates
            .iter()
            .copied()
            .filter(|&i| {
                self.vulnerability_db
                    .get(i)
                    .is_some_and(|record| version_in_range(version, &record.affected))
            })
```

The skip that the duplicate set drives — scan_sbom.rs:3535-3537:
```
                if !options.scan_duplicates && duplicates.contains(&component.bom_ref) {
                    continue;
                }
```

The rule the handler states for the flag — scan_sbom.rs:24-27: "`scanDuplicates` decides whether an entry the submitted document identifies as a duplicate of an earlier one — one that resolves to the same package coordinate — is scanned at all ([`duplicate_component_refs`])", and the model's own member doc (`smithy_query(query="shape", shape="ScanSbomRequest")`): "Specifies whether to scan components that the SBOM identifies as duplicates. If `true`, the scan includes them. If `false` or not set, the scan skips them."

Test coverage: tests/all/scan_sbom_report_options.rs:393-510 is the duplicate table. It proves the crate intends "the same coordinate spelled differently" to fold (row "one package whose second entry spells its distribution in another case", lines 406-418, expects `ruled_on_without_duplicates: &["comp-1"]`), and its only version rows are genuinely different releases (`4.17.20` vs `4.17.19`, lines 432-442). No row covers two spellings of ONE release, so no existing test pins the behaviour reported here.

## Steps to Reproduce

1. POST /scan/sbom with no `scanDuplicates` member (documented default false) and a CycloneDX 1.5 SBOM whose `components[]` carries the same package release twice under two spellings the matcher reduces to one release, e.g. entry A `{"type":"library","bom-ref":"a","name":"openssl","version":"3.0.6","purl":"pkg:deb/debian/openssl@3.0.6"}` and entry B `{"type":"library","bom-ref":"b","name":"openssl","version":"3.0.6-1ubuntu1","purl":"pkg:deb/debian/openssl@3.0.6-1ubuntu1"}` (the seeded record for CVE-2022-3602 at state.rs:908-915 covers `deb`/`debian`/`openssl`).
2. Read the answered report: both components are scanned and the advisory is reported twice (two `vulnerabilities[]` nodes naming `comp-1` and `comp-2`), `vulnerability_count` counts the advisory twice and `findingCount` is 2.
3. Repeat with the two entries spelled identically (`3.0.6` twice): only `comp-1` is ruled on, which is what the flag's documented default and the handler's own doc say must happen for one package carried twice.
4. Confirm the cause: `duplicate_component_refs` (scan_sbom.rs:426-446) keys the fourth part of the coordinate on `component.version.clone()`, while the lookup that decides what the component matches reduces the same string through `normalize_version` (state.rs:624-684) — so the two spellings match the identical advisory set but are not recognised as one package.
