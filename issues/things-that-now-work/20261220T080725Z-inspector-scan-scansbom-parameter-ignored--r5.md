Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 2d688594a1524156dc9311d100530fd902d3ca74

# ScanSbom never reads `useVendorAdvisories`: the member is parsed into the input and dropped

_Filed: 2026-12-20T08:07:25Z_
_Operation: ScanSbom | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `2d688594a1524156dc9311d100530fd902d3ca74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The modelled request member `useVendorAdvisories` is deserialized into `ScanSbomInput` and then never read anywhere in the crate. The handler reads exactly three request members besides `sbom` (`outputFormat`, `truncated`, `scanDuplicates`), holds those three in `ScanOptions`, and renders the report from them; `input.use_vendor_advisories` appears in no branch, is not stored on the scan record, and is not part of the key a repeat of this `@idempotent` scan resolves against. A caller that sets the member — in either state — is answered byte-identically to one that omits it, so the member documented to decide whether vendor advisory data is reported has no effect at all.

The crate does carry vendor-advisory data (`vendor_advisories`, emitted on `INSPECTOR_ALT` nodes), so this is not a capability the crate never attempts: it is the one request member governing that data that the handler never consults. Note that `INSPECTOR_ALT` carrying `vendorAdvisories` for a request that states nothing is pinned by a FIXED issue (20261102T024220Z-...-inspector-alt-report-renders-vulnerabilities-as-a) and must stay; the defect reported here is that the member is read nowhere, not that the existing default should be removed.

## Evidence

Smithy, `ScanSbomRequest$useVendorAdvisories` (smithy_query query="doc"):

    "Specifies whether to return vendor advisory IDs as vulnerabilities when available. Currently supported for Amazon Linux 2023 only. The default is false."

The member exists on the input struct — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/types/scan_sbom_types.rs:16-22:

    pub struct ScanSbomInput {
        pub sbom: ::aws_smithy_types::Document,
        pub output_format: Option<String>,
        pub truncated: Option<bool>,
        pub scan_duplicates: Option<bool>,
        pub use_vendor_advisories: Option<bool>,
    }

…and is read by nothing: `grep -r 'use_vendor_advisories'` over the crate matches only that declaration (plus the generated doc echo at src/ops/scan_sbom.rs:107-109 and OPERATIONS.md:29).

The handler reads the other three and nothing else, scan_sbom.rs:3272-3277:

        let options = ScanOptions {
            output_format,
            truncated: input.truncated.unwrap_or(false),
            scan_duplicates: input.scan_duplicates.unwrap_or(false),
        };
        let detail = VulnerabilityDetail::of(options.truncated);

while the type those options are held in claims to carry every such member — src/state.rs:152-169:

    /// What one request asked its REPORT to say, beside the document it scanned:
    /// every member of the request the report's content depends on.
    …
    pub struct ScanOptions { pub output_format: OutputFormat, pub truncated: bool, pub scan_duplicates: bool }

and the handler's own module doc states the same for the request's non-`sbom` members, scan_sbom.rs:21-31: "The request's other members are read as the statements about the REPORT they are, each in both of its states: `truncated` … and `scanDuplicates` …" — two of the three.

The vendor-advisory data the member governs IS produced, unconditionally for `INSPECTOR_ALT`, scan_sbom.rs:2976-2981:

        if detail == VulnerabilityDetail::Full {
            members.insert(
                "vendorAdvisories".to_string(),
                Value::Array(vendor_advisories(&primary.advisory)),
            );
        }

Test coverage: no test in tests/all/ mentions `useVendorAdvisories` (grep over tests/ matches only `vendorAdvisories` assertions keyed on `truncated`, tests/all/scan_sbom_report_options.rs:313-338 and tests/all/scan_inspector_alt_form.rs:331), so nothing pins the member's current no-op behaviour.

## Steps to Reproduce

1. POST /scan/sbom with a CycloneDX 1.5 document containing one vulnerable component and `{"outputFormat":"INSPECTOR_ALT","useVendorAdvisories":true}`.
2. POST the identical request with `"useVendorAdvisories":false`, and again with the member omitted.
3. Diff the three `sbom` bodies: they are identical (and all three resolve to the SAME recorded scan, since `ScanOptions`/`ScanKey` do not carry the member), proving the member is parsed and dropped rather than read.
