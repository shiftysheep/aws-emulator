Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: a8a73d8f75081e404c2f4b6e3d7a5a4a200bb3cf

# body_validation_refusals re-implements support's primed_record/prime instead of using the shared ones

_Filed: 2026-12-21T18:02:45Z_
_Operation: UpdateAccountCustomizations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a8a73d8f75081e404c2f4b6e3d7a5a4a200bb3cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate's shared test-expectation module `tests/all/support.rs` already publishes the "prime the record, then prove nothing was written" fixture — `pub fn primed_record()` and `pub async fn prime(router)` — and two sibling suites call it (`non_object_body_refusal.rs:30` and `unreadable_body_refusal.rs:24` both `use crate::support::{... prime ...}`). `tests/all/body_validation_refusals.rs` needs the same fixture for the same claim (its own doc header: "is refused at the front door with HTTP 400 and the error code `BadRequestException`, and nothing is written") but imports nothing from `crate::support` (`body_validation_refusals.rs:20-23` imports only `crate::wire`) and instead declares a private, byte-identical copy of both items, plus a private copy of the shared `BAD_REQUEST_EXCEPTION` constant.

The copies can drift: the record a refusal is compared against for "nothing was written" is the rule these suites share, so changing it in `support.rs` (e.g. to a different colour or a different pair of catalog identifiers) silently leaves `body_validation_refusals` asserting a different primed state, and the two suites would then no longer be testing one rule. The fix is to delete the private copies and import the existing public ones; no response and no assertion changes.

## Evidence

Shared copy — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs:217-225 and :248-257:
```
/// A record to prime state with before a refused request, so "nothing was
/// written" is an observable claim rather than the absence of one.
pub fn primed_record() -> Value {
    json!({
        "accountColor": "red",
        "visibleServices": ["s3", "ec2"],
        "visibleRegions": ["eu-west-1", "us-east-1"],
    })
}
...
pub async fn prime(router: &MultiServiceRouter) -> Value {
    let (status, _, body) = update_customizations(router, primed_record()).await;
    assert_eq!(
        status, 200,
        "priming the record must succeed, got {status} ({body})"
    );
    body
}
```
Private duplicate — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/body_validation_refusals.rs:38-58:
```
/// A record to prime state with before a refused request, so "nothing was
/// written" is an observable claim rather than the absence of one. Its members
/// are identifiers and Region codes legal under their modelled constraints.
fn primed_record() -> Value {
    json!({
        "accountColor": "red",
        "visibleServices": ["s3", "ec2"],
        "visibleRegions": ["eu-west-1", "us-east-1"],
    })
}

/// Prime the record and return it as the state every assertion below compares
/// against.
async fn prime(router: &MultiServiceRouter) -> Value {
    let (status, _, body) = update_customizations(router, primed_record()).await;
    assert_eq!(
        status, 200,
        "priming the record must succeed, got {status} ({body})"
    );
    body
}
```
The same file also re-declares the shared constant — body_validation_refusals.rs:32 `const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";` versus support.rs:211 `pub const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";`.

Proof the shared helper is reachable and already used by siblings: `unreadable_body_refusal.rs:24` — `use crate::support::{answer, prime, reference_answer, BAD_REQUEST_EXCEPTION, BODY_MEMBERS};` and `non_object_body_refusal.rs:30` — `use crate::support::{answer, prime, reference_answer, BODY_MEMBERS};`.

Tests that cover the duplicated fixture and must stay green unchanged: `body_validation_refusals::a_body_breaking_a_modelled_constraint_is_refused_as_bad_request` (:85), `::values_at_a_modelled_bound_pass_the_body_check` (:185), `::a_uri_bound_value_outside_its_constraint_keeps_the_modelled_code` (:296), `::resetting_the_service_list_is_not_refused` (:335), plus `non_object_body_refusal::*` and `unreadable_body_refusal::*`, which already drive `support::prime`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs and read lines 205-257: `BAD_REQUEST_EXCEPTION`, `primed_record()` and `prime()` are all `pub` in the crate's shared expectation module.
2. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/body_validation_refusals.rs and read lines 20-58: the file imports only `crate::wire` and re-declares `BAD_REQUEST_EXCEPTION` (:32), `primed_record()` (:41) and `prime()` (:51) with identical bodies.
3. Compare with unreadable_body_refusal.rs:24 / non_object_body_refusal.rs:30, which import `prime` from `crate::support` for the same "nothing was written" claim.
4. Change the JSON literal in support.rs::primed_record (e.g. `"accountColor": "teal"`): the two suites that import it change the state they prime, while body_validation_refusals keeps priming the old record — the copies have drifted with nothing failing.
