Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: f3e2f0540df10683604f224077fa9e3aedaced9e

# is_export_arn hand-rolls the six-field ARN parse that service_common::arn::parse_of already provides

_Filed: 2026-12-22T19:21:23Z_
_Operation: GetExport | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f3e2f0540df10683604f224077fa9e3aedaced9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::is_export_arn` — the one reader of a caller-supplied `exportArn`, called from the `GetExport` handler — splits the value into six colon-separated fields itself and re-checks the `arn` literal, the non-empty partition and the vendor field. The workspace crate this service already depends on (`service-common`, Cargo.toml:19, used throughout this crate for `page_tokens`, `s3_client`, `uri_path`, `uuid_from_random_bytes`) carries that exact parse as `::service_common::arn::parse` / `::service_common::arn::parse_of`, whose module header states it exists precisely so a service does not split the value again.

The two spans compute the same thing on the same inputs: `parse` requires six fields, a first field of literally `arn`, and a non-empty partition, vendor and resource; `is_export_arn` requires six fields, `prefix != "arn"`, a non-empty partition and `service != ARN_SERVICE` (a vendor equal to `sdb` is non-empty, and an empty resource is already rejected by the `export/<id>` element walk that follows, which is this service's own part of the rule and stays). So `parse_of(candidate, ARN_SERVICE)` is behaviour-identical here: every ARN the existing tests send — the five malformed forms and the three well-formed ones — is classified exactly as now, and no response or test changes. What drops out is this crate's private copy of the ARN grammar, which can drift from the shared one (the shared module already names one other service whose inlined copy is to be migrated).

Filed under `GetExport` because its handler is the only caller of `is_export_arn` (src/ops/get_export.rs:177). The earlier GetExport/maintainability issue (20261218T092054Z) was a different span entirely — the duplicated indexed-parameter-group reader in `QueryParameters` on the 2009-04-15 surface — and is fixed; this is a distinct, untouched code span in `src/state.rs`.

## Evidence

The hand-rolled parse — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:743-756:
```
    let mut fields = candidate.splitn(6, ':');
    let (Some(prefix), Some(partition), Some(service), Some(_region), Some(_account), Some(resource)) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return false;
    };
    if prefix != "arn" || partition.is_empty() || service != ARN_SERVICE {
        return false;
    }
```

The same parse in the crate this one already depends on — services/common/src/arn.rs:90-108:
```
pub fn parse(value: &str) -> Option<Arn<'_>> {
    // `splitn(6, …)` leaves the whole resource — colons included — as the last field.
    let mut fields = value.splitn(6, ':');
    if fields.next()? != "arn" {
        return None;
    }
    let partition = fields.next()?;
    let vendor = fields.next()?;
```
and the vendor-filtered form a service reads its OWN resource ARNs with — services/common/src/arn.rs:312-317:
```
/// `value`'s fields when it is a well-formed resource ARN whose vendor is `expected`,
/// the form a service reads its OWN resource ARNs with.
pub fn parse_of<'a>(value: &'a str, expected: &str) -> Option<Arn<'a>> {
    parse(value).filter(|arn| arn.vendor == expected)
}
```

That module's own statement that the parse is not to be copied per service — services/common/src/arn.rs:85-88 and :29-32:
```
/// and the partition, the vendor and the resource are non-empty. The ONE parse: a
/// service that needs more than the vendor (the region an ARN names, the resource type
/// it addresses) reads it from here rather than splitting the value again, so no two
/// services can disagree about what an ARN is.
```
```
//! `service-com-amazonaws-emrserverless-awstoledowebservice/src/service.rs` still
//! carries its own copy of this parse (as `arn_vendor`), inlined before this module
//! existed and pinned by that service's own refusal-wording suite; it is to be
//! migrated onto this one rather than copied again.
```

The dependency is already declared — services/service-com-amazonaws-simpledbv2-simpledbv2/Cargo.toml:19:
```
service-common = { path = "../common" }
```

The caller — src/ops/get_export.rs:177:
```
        if !crate::state::is_export_arn(&input.export_arn) {
```

Test coverage that pins the behaviour this must not change: tests/all/domain_export_lifecycle.rs:683-718 (the malformed rows `"this-is-not-an-arn-at-all"`, `"arn:aws:sdb:us-west-2:export/abc123xyz"` (five fields), `"arn:aws:sdb:us-west-2:000000000000:domain/my-domain"`, `"arn:aws:sdb:us-west-2:000000000000:notexport/abc123"`, `"arn:aws:sdb:us-west-2:000000000000:domain/my-domain/export/"` → `InvalidParameterValueException`) and :727-736 (the well-formed rows `arn:aws:sdb:us-east-1:123456789012:export/abc123` and `…:domain/testDomain/export/<id>` → `NoSuchExportException`), plus tests/all/refusal_message_wording.rs:117-144 and :307-317, which assert the same classification through the refusal wording.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:739-767 and read `is_export_arn`: it splits the candidate into six colon-separated fields, checks the literal `arn`, a non-empty partition and the vendor equals `ARN_SERVICE`.
2. Open services/common/src/arn.rs:90-108 and :312-317 and read `parse` / `parse_of`: the identical six-field split with the identical `arn` literal, non-empty partition and vendor checks, with the vendor comparison built in.
3. Confirm the crate already depends on that crate (services/service-com-amazonaws-simpledbv2-simpledbv2/Cargo.toml:19) and already reaches other modules of it (src/state.rs uses `::service_common::page_tokens`, `::service_common::uuid_from_random_bytes`; src/service/sdb_query_api.rs uses `::service_common::uri_path`).
4. Note that the duplicate grammar is unanchored to this service: nothing in the crate states a reason to re-split an ARN, and the shared module states the opposite (`arn.rs:85-88`), so the two copies can drift the moment either side's notion of a well-formed ARN changes.
5. Verify a response-preserving fix is available: replace the field split and the three field checks with `::service_common::arn::parse_of(candidate, ARN_SERVICE)?` and keep the existing length bound and the `export/<id>` element walk; re-run tests/all/domain_export_lifecycle.rs and tests/all/refusal_message_wording.rs, which pin every ARN form this function classifies.
