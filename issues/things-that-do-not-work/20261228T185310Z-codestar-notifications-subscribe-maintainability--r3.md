Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 4e0169dbcbac84ac0342c23f1c71c097d03aa6bd

# The reused-token refusal is the one refusal class this crate renders inline, in two handlers, instead of once beside its condition

_Filed: 2026-12-28T18:53:10Z_
_Operation: Subscribe | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4e0169dbcbac84ac0342c23f1c71c097d03aa6bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every refusal class this crate states from a handler is declared ONCE in `crate::state`, beside the condition it refuses, and the handler supplies only its own error constructor: the rule-name conflict (`RULE_NAME_ALREADY_IN_USE`), the per-rule tag bound (`over_tag_limit`), the per-rule target bound (`over_target_limit`), the `Filters` bound (`over_filter_limit`), the incomplete target (`incomplete_target`), the unpublished target type (`unsupported_target_type`), the unresolvable event type (`event_type_ids_violation`), the undecodable page token (`invalid_next_token`), and the absent rule/resource (`no_rule_with_id`, `no_rule_with_identifier`, `no_resource_with_arn`). Two refusal FAMILIES go further and centralise the class-to-modelled-error mapping as well (`TagKeysRefusal::into_error`, `RuleArnRefusal::into_error`), so a handler hands over only its two constructors.

The ONE exception is the idempotency-replay refusal — "a token reused with a changed parameter". Its condition (`previous.fingerprint != fingerprint`), its class (`ValidationException`) and its sentence are written out inline, verbatim, in BOTH handlers that hold an idempotency ledger: `CreateNotificationRule` and `Subscribe`. The two copies are byte-identical and nothing ties them together, so a change to one leaves the other stating a different sentence for the same class — exactly the drift the crate's own `over_limit` doc says must not be possible. The drift would also go unnoticed: the only two assertions of that sentence in the whole suite both drive `/createNotificationRule`, so the `Subscribe` copy's text is pinned by nothing.

Fix: declare the class once in `crate::state` beside `IdempotentRequest` (the condition it refuses), as every other refusal class of this crate is declared beside its own condition, and have both handlers word it through their existing `invalid` constructor. Every response byte and every existing assertion stays identical.

## Evidence

The rule the crate states for a handler-stated refusal text — `src/ops/create_notification_rule.rs:153-158`:
```
/// HTTP 400 `LimitExceededException`, the modelled shape — "One of the CodeStar
/// Notifications limits has been exceeded" — stating a bound this service keeps.
///
/// `message` is always the crate's ONE text for the bound that was met, as `crate::state`
/// declares it beside the bound itself, so no path renders a bound-refusal sentence of
/// its own that could drift from the one every other path states.
```
and the same rule stated for a whole refusal FAMILY — `src/state.rs:1349-1357` (`TagKeysRefusal::into_error`):
```
    /// The error enums are per-operation generated types, so the two CONSTRUCTORS have to
    /// come from the handler; which condition reaches which of them, and what text it is
    /// stated with, is the business of this ONE function — so no path that takes tag keys
    /// from a caller re-derives either, and a change to a refusal's text or its class
    /// reaches every such path at once.
```
(`src/state/rule_arn.rs:112-116` states the identical rule for `RuleArnRefusal::into_error`.)

Copy 1 — `src/ops/create_notification_rule.rs:303-309`:
```
        if let Some(token) = input.client_request_token.as_deref() {
            if let Some(previous) = store.idempotent_request(&region, Self::NAME, token) {
                if previous.fingerprint != fingerprint {
                    return Err(invalid(format!(
                        "ClientRequestToken {token} was already used with different parameters"
                    )));
                }
```

Copy 2 — `src/ops/subscribe.rs:225-231`:
```
        if let Some(token) = input.client_request_token.as_deref() {
            if let Some(previous) = store.idempotent_request(&region, Self::NAME, token) {
                if previous.fingerprint != fingerprint {
                    return Err(invalid(format!(
                        "ClientRequestToken {token} was already used with different parameters"
                    )));
                }
```

The sentence lives nowhere in `src/state.rs`: a repo-wide grep for `was already used with different parameters` matches exactly four lines — the two handler copies above and two test assertions.

Test coverage, and why the copies can drift unnoticed: `tests/all/notification_rule_lifecycle.rs:1539-1543`
```
                assert_eq!(
                    message(&replayed),
                    format!("ClientRequestToken {TOKEN} was already used with different parameters"),
                    "case {case:?}: got {replayed}"
                );
```
and `tests/all/notification_rule_lifecycle.rs:4778-4782`
```
            assert_eq!(
                message(&replayed),
                format!("ClientRequestToken {token} was already used with different parameters"),
                "case {label:?}: got {replayed}"
            );
```
Both sit in suites that POST `/createNotificationRule` (`tests/all/notification_rule_lifecycle.rs:1512` and `:4754`). No assertion anywhere in `tests/` pins the sentence for `/subscribe`, so routing both handlers through one declared text leaves these two assertions — and every other test — unchanged.

## Steps to Reproduce

1. grep the crate for the sentence: `rg 'was already used with different parameters' services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015` — it matches `src/ops/create_notification_rule.rs:307`, `src/ops/subscribe.rs:229` and two assertions in `tests/all/notification_rule_lifecycle.rs`, and nothing in `src/state.rs`.
2. Compare `src/ops/create_notification_rule.rs:303-309` with `src/ops/subscribe.rs:225-231`: the condition, the modelled class and the format string are identical and independent.
3. Compare that with every other refusal class of the crate, each declared once in `src/state.rs` beside its condition (`RULE_NAME_ALREADY_IN_USE:802`, `over_tag_limit:1201`, `over_target_limit:1184`, `over_filter_limit:1082`, `incomplete_target:1216`, `unsupported_target_type:757`, `invalid_next_token:1018`, `no_rule_with_identifier:829`), and with the two families whose class-to-error mapping is centralised (`TagKeysRefusal::into_error` at `src/state.rs:1358`, `RuleArnRefusal::into_error` at `src/state/rule_arn.rs:117`).
4. Edit the sentence in `src/ops/create_notification_rule.rs:307` only: the two existing assertions are formatted from the same literal in the test file, so the create path has to be updated in two places while `src/ops/subscribe.rs:229` silently keeps the old sentence and no test fails.
