Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: de5039c7ece2a3f967e441e27f1804fa21abc902

# The exportArn gate re-states the modelled @length(20, 2048) in BYTES, so an in-bounds non-ASCII ARN is refused InvalidParameterValueException instead of NoSuchExportException

_Filed: 2026-12-28T02:02:17Z_
_Operation: GetExport | Class: error-response_

> _Note: this issue was identified against the code base at commit `de5039c7ece2a3f967e441e27f1804fa21abc902`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetExport` defers the `exportArn` length bound to the centralized walk in its own comment, and then re-checks that SAME modelled bound a second time inside `crate::state::is_export_arn` — but in a different unit. The framework enforces `@length` on a string in Unicode code points; `is_export_arn` compares `candidate.len()`, which is UTF-8 BYTES. The two readings diverge at the maximum: a value of at most 2048 characters whose UTF-8 encoding is longer than 2048 bytes passes the walk and is then refused by the handler as not being "a valid AWS SimpleDB Domain Export ARN" — a refusal on a bound the model does not state in bytes.

The crate contradicts itself here twice. The constants' own doc claims they ARE the modelled bound ("which every ARN this service mints or accepts must satisfy"), while the accepted set is a byte-measured one; and the crate's other length rule, `simpledb_domains::domain_name_violation`, measures its documented character bound with `name.chars().count()`, the same unit the framework uses — so one crate reads two length bounds in two units.

The consequence a client sees: no ARN this service mints is ever multi-byte (`domain_name_rejection` admits only `a-z A-Z 0-9 _ - .`, and `request_region` only alphanumerics and `-`), so every such value names no stored export, and the answer the model documents for it is `NoSuchExportException` ("Export with specified ARN does not exist."). Instead the request draws `InvalidParameterValueException` from a length gate the model does not impose. Both are 400s, hence LOW — but the error shape a client branches on is the wrong one, and the divergence is between this crate's own code and the bound it cites.

## Evidence

The handler defers the bound to the walk — services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/get_export.rs:167-169:
```
        // `exportArn`'s modelled `@length(20, 2048)` is already refused outside its
        // bounds by the centralized walk, so what is left to check here is whether the
        // value is an ARN of this service's export resource at all.
```
and the walk counts CHARACTERS — vendor/smithy-schema-server/src/constraints.rs:1111-1114:
```
    fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
        // `@length` on a string counts characters, not bytes (`chars().count()`).
        let len = value.chars().count();
```

The crate's constants claim to BE that bound — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:130-134:
```
/// The `@length` bounds of the modelled `ExportArn` (20..2048), which every ARN this
/// service mints or accepts must satisfy.
pub const MIN_EXPORT_ARN_LEN: usize = 20;
/// See [`MIN_EXPORT_ARN_LEN`].
pub const MAX_EXPORT_ARN_LEN: usize = 2048;
```
but the gate compares BYTES — state.rs:808-811:
```
pub fn is_export_arn(candidate: &str) -> bool {
    if !(MIN_EXPORT_ARN_LEN..=MAX_EXPORT_ARN_LEN).contains(&candidate.len()) {
        return false;
    }
```
(`str::len()` is "the length of this String, in bytes".)

The sibling length rule in this same crate counts characters — src/state/simpledb_domains.rs:64-67:
```
pub fn domain_name_violation(name: &str) -> Option<DomainNameViolation> {
    let length = name.chars().count();
    if !(MIN_DOMAIN_NAME_LEN..=MAX_DOMAIN_NAME_LEN).contains(&length) {
        return Some(DomainNameViolation::Length);
```

What the model documents for an ARN that names nothing — `smithy_query(query="operation",operation="GetExport")`: `NoSuchExportException` (HTTP 400) — "Export with specified ARN does not exist." — while the handler answers the other modelled error for this case, get_export.rs:177-188:
```
        if !crate::state::is_export_arn(&input.export_arn) {
            access(ctx, "refused-invalid-parameter-value");
            return Err(GetExportErrorModeled::InvalidParameterValueException(
```

Test coverage: tests/all/export_arn_grammar.rs exercises the ARN gate and tests/all/minted_identifier_layout.rs the minted form; grep for `chars().count()` under this crate's `src/` matches only simpledb_domains.rs:65, so no test or comment pins the byte reading of the `ExportArn` bound — the divergence is unpinned.

## Steps to Reproduce

1. Declare a domain and leave the store otherwise empty (tests/all/domain_export_lifecycle.rs `emulator_with_domains`).
2. Build an `exportArn` of at most 2048 characters whose UTF-8 encoding exceeds 2048 bytes, e.g. `"arn:aws:sdb:us-west-2:000000000000:domain/" + "é".repeat(1500) + "/export/abc"` (1553 characters, ~3053 bytes).
3. POST it to `/v2/GetExport` as `{"exportArn": "<that value>"}`. The centralized walk admits it: its character count is inside the modelled `@length(20, 2048)`.
4. Observe 400 `InvalidParameterValueException` with `Found invalid value for parameter ExportArn. ExportArn must be a valid AWS SimpleDB Domain Export ARN.` — produced by the byte comparison at state.rs:809, not by the ARN grammar (the value's resource path is a well-formed `domain/<name>/export/<id>`, which `service_common::arn::parse_of` plus the element walk accept).
5. Expected: the gate measures the modelled bound the way the model and the rest of this crate measure it (characters), so this value reaches the lookup and is answered 400 `NoSuchExportException` — "The specified export does not exist." — the error the model documents for an ARN naming no export.
