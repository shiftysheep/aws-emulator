Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 3e18d6b694982dff1d8fbff9d04e87ab6e7ed846

# The absent-or-null-states-no-value / wrong-type-is-refused decision is copied into five submitted-member accessors instead of being stated once

_Filed: 2026-12-26T02:42:03Z_
_Operation: ScanSbom | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3e18d6b694982dff1d8fbff9d04e87ab6e7ed846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every member of a submitted SBOM is read through a `submitted_*` accessor, and each accessor takes the SAME two-part decision before it looks at the type it accepts:

1. the member absent, or present as the JSON literal `null`, states NO VALUE and is read exactly as an absent member is;
2. a value of any JSON type other than the one the member may hold is refused `invalid(SbomDefect::InvalidValue(member))`, naming that member.

That decision is written out five times in `src/ops/scan_sbom.rs` — once in `submitted_array`, once in `submitted_object`, once in `submitted_tools`, once in `submitted_string` and once in `submitted_bom_version`. The ONLY thing that differs between the five copies is which `Value` variant counts as "the value" (`Value::Array`, `Value::Object`, the two `tools` forms, `Value::String`, an integral `Value::Number`); the `None | Some(Value::Null) => Ok(None)` arm and the `Some(_) => Err(invalid(SbomDefect::InvalidValue(member)))` arm are identical in all of them.

The copies can drift, and two of them already differ in shape from the other three: `submitted_array`, `submitted_object` and `submitted_string` take the member name as a `&'static str` parameter and interpolate it into the refusal, while `submitted_tools` and `submitted_bom_version` hard-code `"tools"` / `"version"` in both the `get` and the refusal. `submitted_tools` also carries no doc sentence about the `null` arm at all, where the other four each restate the same sentence — the rule has been copied rather than shared.

The crate states repeatedly that this is ONE rule (the accessor docs, and the test suites' own module docs word it identically for the array family and the object family), and the crate has already paid for the duplication once: the fix that gave `version` an accessor added the fifth copy of the same match rather than reaching a shared one.

The fix is response-preserving: extract one helper that takes the object, the member name and a reader for the accepted type — e.g. `fn submitted_member<'o, T>(object: &'o Map<String, Value>, member: &'static str, read: impl FnOnce(&'o Value) -> Option<T>) -> Result<Option<T>, ScanSbomError>` returning `Ok(None)` for absent/`null`, `Ok(Some(v))` when `read` yields a value and `Err(invalid(SbomDefect::InvalidValue(member)))` otherwise — and let the five accessors become one line each, with `submitted_tools` keeping its two accepted forms. Every refusal sentence, every accepted value and every existing test stays exactly as it is.

## Evidence

Copy 1 — the array family (services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1054-1065):
```
/// A member present as `null` states no value, which is read as absent exactly
/// as an absent member is.
fn submitted_array<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o Vec<Value>>, ScanSbomError> {
    match object.get(member) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(values)) => Ok(Some(values)),
        Some(_) => Err(invalid(SbomDefect::InvalidValue(member))),
    }
}
```

Copy 2 — the object family (src/ops/scan_sbom.rs:1078-1089):
```
/// A member present as `null` states no value, which is read as absent exactly
/// as an absent member is.
fn submitted_object<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o Map<String, Value>>, ScanSbomError> {
    match object.get(member) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(value)) => Ok(Some(value)),
        Some(_) => Err(invalid(SbomDefect::InvalidValue(member))),
    }
}
```

Copy 3 — `metadata.tools`, with the member name hard-coded and no `null` doc sentence (src/ops/scan_sbom.rs:1150-1166):
```
fn submitted_tools(metadata: &Map<String, Value>) -> Result<SubmittedTools<'_>, ScanSbomError> {
    match metadata.get("tools") {
        None | Some(Value::Null) => Ok(SubmittedTools::Absent),
        Some(Value::Object(tools)) => Ok(SubmittedTools::Object(tools)),
        Some(Value::Array(entries)) => Ok(SubmittedTools::Entries(
...
        Some(_) => Err(invalid(SbomDefect::InvalidValue("tools"))),
    }
}
```

Copy 4 — the string family (src/ops/scan_sbom.rs:1211-1222):
```
/// A member present as `null` states no value, which is read as absent exactly
/// as an absent member is.
fn submitted_string<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o str>, ScanSbomError> {
    match object.get(member) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(invalid(SbomDefect::InvalidValue(member))),
    }
}
```

Copy 5 — the document's own `version`, again hard-coded (src/ops/scan_sbom.rs:1250-1261):
```
/// A member present as `null` states no value, which is read as absent exactly
/// as an absent member is — so the report stamps the schema default over it
/// rather than carrying a revision number the caller never asked for.
fn submitted_bom_version(
    document: &Map<String, Value>,
) -> Result<Option<&serde_json::Number>, ScanSbomError> {
    match document.get("version") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) if number.is_i64() || number.is_u64() => Ok(Some(number)),
        Some(_) => Err(invalid(SbomDefect::InvalidValue("version"))),
    }
}
```

The crate's own framing that this is ONE rule, worded identically for two of the families — tests/all/scan_sbom_array_members.rs:9-16:
```
//! The rule: the member is absent, or `null`, or an array; absent and `null`
//! state no value and the document is scanned without one, an array IS the
//! value and is carried into the scan, and a value of any other JSON type is
//! refused `Invalid value for "<member>"` — naming the member it was found at.
//!
//! The handler states that rule in ONE accessor that every one of those members
//! is read through, so what the rule allows and the member name a refusal
//! states cannot differ between two members
```
and tests/all/scan_sbom_object_members.rs:8-15, which is the same paragraph with "array" replaced by "object":
```
//! The rule: the member is absent, or `null`, or an object; absent and `null`
//! state no value and the document is scanned without one, an object IS the
//! value and is carried into the scan, and a value of any other JSON type is
//! refused `Invalid value for "<member>"` — naming the member it was found at.
```
and tests/all/scan_sbom_document_version.rs:6-11 for the integer member:
```
//! One rule, the same one every other member the report is built from goes
//! through: a member present with a JSON type the CycloneDX 1.5 schema does not
//! allow there is refused HTTP 400 `ValidationException` naming that member, a
//! member present as `null` states no value and is read exactly as an absent
//! one is (so the schema's own default is stamped), and a value of the type the
//! schema allows is preserved as submitted.
```

Test coverage that pins every copy end-to-end, so the extraction is verifiable without any test change: tests/all/scan_sbom_array_members.rs (386 lines, `components`/`properties`/`services`/`vulnerabilities`), tests/all/scan_sbom_object_members.rs (304 lines, `metadata` and `metadata.component`), tests/all/scan_sbom_document_version.rs (210 lines, the integer member including the null and float rows), tests/all/scan_sbom_tool_entry_typing.rs (218 lines, the `tools` entry form), and tests/all/scan_sbom_refusals.rs for the string members (`bomFormat`, `specVersion`, `serialNumber`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs and read `submitted_array` (lines 1056-1065), `submitted_object` (1080-1089), `submitted_tools` (1150-1166), `submitted_string` (1213-1222) and `submitted_bom_version` (1253-1261).
2. Observe that all five contain the identical `None | Some(Value::Null) => Ok(None)` arm and the identical `Some(_) => Err(invalid(SbomDefect::InvalidValue(<member>)))` arm, and differ only in which `Value` variant they accept.
3. Observe the two copies that already diverge in shape: `submitted_tools` and `submitted_bom_version` hard-code the member name in both the `get` and the refusal, while the other three take it as a `&'static str` parameter; `submitted_tools` alone carries no doc sentence about the `null` arm it implements.
4. Confirm the intended single rule from the crate's own test suites: tests/all/scan_sbom_array_members.rs:9-16 and tests/all/scan_sbom_object_members.rs:8-15 state the same paragraph for the two families, and tests/all/scan_sbom_document_version.rs:6-11 says the integer member goes through "the same one every other member the report is built from goes through".
5. Extract one `submitted_member(object, member, read)` helper holding the absent/`null` arm and the `InvalidValue(member)` arm, reduce the five accessors to a call each, and run the suites named above: every refusal sentence, accepted value and assertion is unchanged.
