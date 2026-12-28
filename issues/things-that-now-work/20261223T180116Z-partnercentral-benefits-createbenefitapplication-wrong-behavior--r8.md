Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: c95645a957a89110ea06b310203dea3b1eb139c0

# A FileURI with no path segment is stored with the URI scheme as its FileName

_Filed: 2026-12-23T18:01:16Z_
_Operation: CreateBenefitApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c95645a957a89110ea06b310203dea3b1eb139c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every write of an application's attachment list runs through `crate::state::file_detail`, which derives `FileDetail$FileName` from the caller's `FileURI` with `crate::state::file_name_of`. That helper documents itself as answering `None` "when the URI names no segment", but its code can never answer `None` for that case: it strips the trailing slashes of the URI with `trim_end_matches('/')` (which eats the scheme's own `//`) and then takes `path.rsplit('/').next()?`, a call that always yields a segment.

So for a `FileURI` the modelled pattern admits but that carries no path segment at all, the stored record reports a fragment of the scheme or the host as the file's name:

* `"s3://"`  -> path `"s3:"`  -> `FileName = "s3:"`
* `"https://"` -> path `"https:"` -> `FileName = "https:"`
* `"https://files.example.com"` -> `FileName = "files.example.com"` (the host, not a file)

The modelled `FileInput$FileURI` is `@pattern("^(s3://|https://).*")` with `@length(min: 1, max: 2000)`, so `"s3://"` passes the centralized walk and reaches the handler; nothing below refuses it, and the invented name is then reported by `GetBenefitApplication` as `FileDetails[].FileName`. The documented `None` branch — "the URI names no segment" — is dead code, and the `?` on `rsplit(...).next()` can never fire.

Secondary symptom of the same derivation (same helper, same write path): `file_type_of` documents `None` only "for an extension FILE_TYPES_BY_EXTENSION does not list", yet it begins with `let name = file_name_of(uri)?`, so it also answers `None` whenever the derived name falls outside the `FileName` length — a `.pdf` attachment whose last URI segment is longer than 255 characters reports no `FileType` either, for a reason that function's contract does not state.

## Evidence

Documented contract vs. code, both in `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs`:

- state.rs:3208-3210 (doc): "/// The last path segment of `uri`, which is the file's name, with any query or fragment\n/// removed. `None` when the URI names no segment, or one outside the modelled\n/// `FileDetail$FileName` length ([`MIN_FILE_NAME_LEN`]..[`MAX_FILE_NAME_LEN`])."
- state.rs:3215-3225 (code):
```
pub fn file_name_of(uri: &str) -> Option<String> {
    let path = uri
        .split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .trim_end_matches('/');
    let name = path.rsplit('/').next()?;
    length_clause(name, MIN_FILE_NAME_LEN, MAX_FILE_NAME_LEN)
        .is_none()
        .then(|| name.to_string())
}
```
  For `uri = "s3://"`: `split(['?','#']).next()` = `"s3://"`, `trim_end_matches('/')` = `"s3:"`, `rsplit('/').next()` = `Some("s3:")`, and `length_clause("s3:", 1, 255)` is `None`, so the function answers `Some("s3:")` where its own doc promises `None`.

The input is one the model admits — `smithy_query(query="shape", shape="FileInput")`: `"FileURI": {"target": "FileURI", "required": true, "length": {"min": 1, "max": 2000}, "pattern": "^(s3://|https://).*"}` — `.*` matches the empty path, so the centralized walk accepts `"s3://"`.

The value reaches the stored record through the one attachment write path: state.rs:3118-3128 `pub fn file_detail(...) -> FileDetail { ... file_name: file_name_of(&input.file_uri), ... }`, called from `merged_file_details` (state.rs:3176-3206), which `create_benefit_application.rs:551-556` (`file_details: crate::state::merged_file_details(&[], &input.file_details.unwrap_or_default(), &principal, now)`), `update_benefit_application.rs:502-507` and `amend_benefit_application.rs:1013-1018` all write through.

Secondary symptom, state.rs:3227-3236:
```
/// The `FileType` the extension of `uri` names, or `None` for an extension
/// [`FILE_TYPES_BY_EXTENSION`] does not list.
pub fn file_type_of(uri: &str) -> Option<String> {
    let name = file_name_of(uri)?;
```

Test coverage: the derivation is pinned only for URIs that DO carry a path segment — `tests/all/benefit_application_lifecycle.rs:769-806`, `async fn file_details_derive_the_file_name_and_type_from_the_uri()`, whose 13 rows are all of the form `("s3://b/plan.pdf", "plan.pdf", Some("application/pdf"))` … `("s3://b/no-extension", "no-extension", None)`. No row covers a URI with no path segment, and `tests/all/file_name_length_bound.rs:176` builds its URIs as `format!("s3://b/{name}")`, so this case is unpinned.

## Steps to Reproduce

1. Call `CreateBenefitApplication` with a valid `Catalog`, `ClientToken`, an ACTIVE `BenefitIdentifier`, and `FileDetails: [{"FileURI": "s3://"}]` (the modelled `^(s3://|https://).*` pattern accepts it, so the centralized walk lets it through).
2. Call `GetBenefitApplication` for the id the create returned.
3. Observe `FileDetails[0].FileName == "s3:"` — the URI scheme reported as the file's name — where `crate::state::file_name_of`'s own doc says the derivation answers `None` because the URI names no segment.
4. Repeat with `FileURI: "https://files.example.com"` and observe `FileName == "files.example.com"` (the host).
