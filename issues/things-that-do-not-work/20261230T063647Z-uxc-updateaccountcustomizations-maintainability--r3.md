Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: 29b3ff7d015fb26b01e4adda25ffc879167e6162

# visible_service_catalog_membership re-implements support's primed_record/prime instead of using the shared ones

_Filed: 2026-12-30T06:36:47Z_
_Operation: UpdateAccountCustomizations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `29b3ff7d015fb26b01e4adda25ffc879167e6162`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate's shared test-expectation module `tests/all/support.rs` publishes the "prime the record, then prove nothing was written" fixture as `pub fn primed_record()` (support.rs:219) and `pub async fn prime(router)` (support.rs:250), and three sibling suites already drive it (`non_object_body_refusal.rs`, `unreadable_body_refusal.rs`, `body_validation_refusals.rs` after the fix for 20261221T180245Z). `tests/all/visible_service_catalog_membership.rs` needs exactly the same fixture for exactly the same claim — its own helper doc says "Prime the account with a complete, settable record, and return it as the state every refusal below must leave untouched" — but declares a private copy of it (visible_service_catalog_membership.rs:73-89) even though the file already imports from the shared module (`use crate::support::members;` at :30).

The rule the two copies state is one rule: compose a complete customization record whose members are legal and settable, PATCH it, assert HTTP 200, and hand the answered body back as the state a later read must still report. Having it written twice lets the copies drift: changing the shared `primed_record` (a different colour, a different pair of catalog identifiers) silently leaves this suite priming a different record, and the three suites that import the shared one would then be asserting "nothing was written" about a different state than this suite does — with nothing failing. That is the same drift the already-fixed issue 20261221T180245Z describes for `body_validation_refusals.rs`.

The fix is to delete the private copy and import the existing public `prime`. Every member of `support::primed_record()` is settable here — `s3` and `ec2` are both entries of `SEED_SERVICE_CATALOG` (state.rs:321, :421) so the priming PATCH still answers 200, and every assertion in this suite only compares a later read against whatever `prime` returned. No response and no assertion changes.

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

Private duplicate — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/visible_service_catalog_membership.rs:71-89:
```
/// Prime the account with a complete, settable record, and return it as the state
/// every refusal below must leave untouched.
async fn prime(router: &MultiServiceRouter) -> Value {
    let primed = catalog_services(router, 3).await;
    let (status, error_type, body) = update_customizations(
        router,
        json!({
            "accountColor": "red",
            "visibleServices": primed,
            "visibleRegions": ["eu-west-1", "us-east-1"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "priming the record must succeed, got {status} [{error_type}] ({body})"
    );
    body
}
```

Proof the shared module is already reachable from this very file — visible_service_catalog_membership.rs:30:
```
use crate::support::members;
```

Proof the shared record's members are settable here (so the swap keeps the priming green) — services/service-com-amazonaws-uxc-awsaccountuxsetting/src/state.rs:321 and :421 list `"ec2",` and `"s3",` in `SEED_SERVICE_CATALOG`, and `tests/all/account_customizations.rs:346` (`every_catalog_entry_is_accepted_as_a_visible_service`) already asserts every catalog entry is accepted.

Proof the precedent is this crate's own accepted rule — issue 20261221T180245Z (`body_validation_refusals re-implements support's primed_record/prime instead of using the shared ones`, status fixed) states: "The copies can drift: the record a refusal is compared against for 'nothing was written' is the rule these suites share".

Tests that cover the duplicated fixture and must stay green unchanged: `visible_service_catalog_membership::an_identifier_the_catalog_does_not_name_is_refused_and_nothing_is_written` (:220, uses `prime` at :231 and compares at :258), `::a_refused_request_applies_none_of_its_other_settings` (:283, :306, :320), `::a_shape_violation_in_the_same_list_keeps_the_front_doors_code` (:389, :430, :447) and `::resetting_the_setting_names_no_identifier_and_is_accepted` (:458, :460); plus `non_object_body_refusal::*`, `unreadable_body_refusal::*` and `body_validation_refusals::*`, which already drive `support::prime`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs and read lines 217-257: `primed_record()` and `prime(router)` are both `pub` in the crate's shared expectation module.
2. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/visible_service_catalog_membership.rs and read line 30 (`use crate::support::members;` — the shared module is already imported) and lines 71-89 (a private `prime` doing the same job).
3. Compare with non_object_body_refusal.rs:30 and unreadable_body_refusal.rs:24, which import `prime` from `crate::support` for the same "nothing was written" claim.
4. Change the JSON literal in support.rs::primed_record (e.g. `"accountColor": "teal"`): the suites that import it prime a different record while visible_service_catalog_membership keeps priming its own — the copies have drifted with nothing failing.
5. Confirm the swap is behaviour-preserving: `grep -n '"s3",\|"ec2",' services/service-com-amazonaws-uxc-awsaccountuxsetting/src/state.rs shows both are catalog entries, so `support::prime` still answers HTTP 200 here.
