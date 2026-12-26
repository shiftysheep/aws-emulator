Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 6fc635282e6eee6ae1b34744caebd03ce8eb9912

# The "field 4 of an ARN is the account" rule is restated in state.rs although service_common::arn already declares it

_Filed: 2026-12-25T07:48:32Z_
_Operation: BatchUpdateRecommendationResourceExclusion | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6fc635282e6eee6ae1b34744caebd03ce8eb9912`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::arn_account` — the bottom of the one derivation every ownership decision of this crate goes through (`arn_account_id` -> `is_foreign_resource`/`affected_account_keeps` -> `foreign_resource_refusal`, which `BatchUpdateRecommendationResourceExclusion` calls on every entry before any lookup or write) — splits the ARN itself and hard-codes WHICH colon-separated field names the account. `services/common/src/arn.rs` is the workspace's home for exactly that rule: it declares `pub const ARN_ACCOUNT_FIELD: usize = 4` and states in `parse`'s own doc that a service needing more than the vendor "reads it from here rather than splitting the value again, so no two services can disagree about what an ARN is". This crate already depends on that module and already reaches into it for the SIBLING half of the very same derivation — `state::is_account_id` is a one-line delegation to `service_common::arn::is_account_id` — so the ownership rule is half single-homed and half restated: the account FORM comes from the shared module, the account POSITION is written out again here.

So the copies can drift: the shared module's `ARN_ACCOUNT_FIELD` and this crate's literal `4` state the same fact about the ARN format in two places, and nothing forces them to agree. The consolidation is behaviour-preserving if the field index is NAMED from the shared module rather than re-spelled (`arn.split(':').nth(::service_common::arn::ARN_ACCOUNT_FIELD)`): it computes exactly what the line computes today, including the two cases this crate's doc depends on — a string with fewer fields than an ARN answers `None`, and an empty account field answers `Some("")`, which `arn_account_id` then drops via `is_account_id`. Every response byte and every existing test stays unchanged.

## Evidence

The copy in this crate — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2912-2922:
```
/// The account segment of an AWS resource ARN
/// (`arn:<partition>:<service>:<region>:<account>:<resource>`), or `None` for a
/// string with fewer segments than that. ...
pub fn arn_account(arn: &str) -> Option<&str> {
    arn.split(':').nth(4)
}
```

The shared module that already states it — services/common/src/arn.rs:118-119:
```
/// Which of an ARN's fields names the account, counting from zero.
pub const ARN_ACCOUNT_FIELD: usize = 4;
```
and services/common/src/arn.rs:84-88 (`parse`'s doc):
```
/// Well formed here means all six fields are present, the first is literally `arn`,
/// and the partition, the vendor and the resource are non-empty. The ONE parse: a
/// service that needs more than the vendor (the region an ARN names, the resource type
/// it addresses) reads it from here rather than splitting the value again, so no two
/// services can disagree about what an ARN is.
```

That module is already this crate's dependency and already serves the other half of the same derivation — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2930-2934:
```
/// Read through the workspace's ONE reading of that form, so no two callers can
/// disagree about what an account id is.
pub fn is_account_id(segment: &str) -> bool {
    ::service_common::arn::is_account_id(segment)
}
```
services/service-com-amazonaws-trustedadvisor-trustedadvisor/Cargo.toml:13: `service-common = { path = "../common" }`

The call path from this operation — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/batch_update_recommendation_resource_exclusion.rs:270-273:
```
        if let Some(denied) = input
            .recommendation_resource_exclusions
            .iter()
            .find_map(|exclusion| crate::state::foreign_resource_refusal(&exclusion.arn))
```
which reaches `is_foreign_resource` (state.rs:3001) -> `arn_account_id` (state.rs:2953-2956) -> `arn_account`.

Tests that already pin the output of this derivation, so the consolidation is verifiable without new tests: `tests/all/arn_account_segment_form.rs` — `the_account_position_names_an_account_only_in_the_modelled_account_id_form` (lines 134-169, asserting `arn_account_id`/`is_foreign_resource` over every form the account position can hold) and `a_string_with_no_account_position_names_no_account` (lines 171-193, the fewer-than-five-field rows); `tests/all/owning_account_from_arn.rs:379`; `tests/all/resource_arn_owning_account.rs:197-198`; plus `tests/all/batch_exclusion_foreign_account.rs` for this operation's own refusal.

## Steps to Reproduce

1. Open services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2920-2922 and read `arn_account`: the ARN is split here and the account field is named by the literal `4`.
2. Open services/common/src/arn.rs:118-119 and read `pub const ARN_ACCOUNT_FIELD: usize = 4` — the same fact about the ARN format, in the module services/common/src/arn.rs:84-88 declares as the one place a service reads an ARN's fields from "rather than splitting the value again".
3. Note state.rs:2930-2934: the crate already delegates the sibling half of the same derivation (`is_account_id`) to that very module, and Cargo.toml:13 already lists it as a dependency — so one derivation is sourced from two places.
4. Change the field index in one place only (e.g. set `ARN_ACCOUNT_FIELD` to 3) and observe that nothing in this crate changes with it: `arn_account` keeps reading field 4, with nothing forcing the two statements of the rule to agree.
5. Confirm the consolidation is behaviour-preserving by running `tests/all/arn_account_segment_form.rs`, `tests/all/owning_account_from_arn.rs` and `tests/all/batch_exclusion_foreign_account.rs` against `arn.split(':').nth(::service_common::arn::ARN_ACCOUNT_FIELD)`: the same value for every row, including the fewer-than-five-field strings and the empty account position.
