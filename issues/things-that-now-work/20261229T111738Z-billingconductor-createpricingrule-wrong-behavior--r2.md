Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: ccfbbddc9c4034fe7f2ae4bbb37f02394d163718

# CreatePricingRule's module header still states the payer-account gate is absent and "tracked by its own issue", although the same crate implements it and routes this very operation through it

_Filed: 2026-12-29T11:17:38Z_
_Operation: CreatePricingRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ccfbbddc9c4034fe7f2ae4bbb37f02394d163718`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/create_pricing_rule.rs` opens with a `NOT DECIDED HERE` note that tells a reader the payer-account authorization gate is an OUTSTANDING gap of this service: it states that AWS gates every Billing Conductor operation on the caller being the organization's payer account, and that this "is tracked by its own issue (`billingconductor-payer-account-authorization-gate-absent-across-the`)".

The same crate implements that gate. `src/service.rs` declares `PAYER_UNGATED_OPERATIONS` (the three tagging operations only), derives `is_payer_gated` from it, registers `create_pricing_rule::CreatePricingRule` in the `PreHandlerChecks` table built with `is_payer_gated(name)`, and denies a non-payer caller with HTTP 403 `AccessDeniedException` before dispatching to the handler. `CreatePricingRule` is not in `PAYER_UNGATED_OPERATIONS`, so the branch is taken for exactly this operation.

Every OTHER handler whose header mentions the gate names the implemented seam rather than a gap — `tag_resource.rs`, `untag_resource.rs` and `list_tags_for_resource.rs` each say "This operation is NOT payer-account-gated (`crate::service::PAYER_UNGATED_OPERATIONS`)", i.e. they point at the live constant. `create_pricing_rule.rs` is the one header left pointing at an issue instead, and that issue is recorded as fixed.

There is no behavioral impact — the gate runs for `CreatePricingRule` today. The defect is that the handler's own documentation asserts a service-wide refusal is missing when it is present: a later change reading that header would believe `CreatePricingRule` answers an unauthorized caller 200/501 and could add a second, per-handler gate (the duplication `src/service.rs` exists to avoid: "in ONE place every operation shares rather than in 34 handlers"), or could remove the operation from the pre-handler table on the belief that nothing depends on it. The fix is to re-word the note so it names `crate::service::PAYER_UNGATED_OPERATIONS` / `crate::state::caller_is_payer_account` as the place the decision lives, exactly as the three tagging headers do. Every response and every existing test (`tests/all/payer_account_gate.rs`, `tests/all/payer_account_authorization.rs`, `tests/all/payer_gate_precedes_idempotency_existence_and_assembly.rs`) stays unchanged.

## Evidence

The stale claim — `src/ops/create_pricing_rule.rs:8-14`:
```
//! NOT DECIDED HERE: AWS gates every Billing Conductor operation on the caller being
//! the organization's payer (management) account, answering 403
//! `AccessDeniedException` to anyone else. That gate is a property of the CALLER, not
//! of this request, so it belongs to the service's dispatch path rather than to one
//! handler, and it is tracked by its own issue
//! (`billingconductor-payer-account-authorization-gate-absent-across-the`). This
//! handler decides what the request says and what state holds.
```

The gate the same crate implements — `src/service.rs:186-193`:
```
pub const PAYER_UNGATED_OPERATIONS: &[&str] =
    &["ListTagsForResource", "TagResource", "UntagResource"];

/// Whether AWS gates `operation` on the caller being the payer account. See
/// [`PAYER_UNGATED_OPERATIONS`].
fn is_payer_gated(operation: &str) -> bool {
    !PAYER_UNGATED_OPERATIONS.contains(&operation)
}
```

`CreatePricingRule` is registered through that gate — `src/service.rs:257-259` and `src/service.rs:273`:
```
                        Box::new(PreHandlerChecks::<crate::ops::$module::$operation<Eng>, Eng>::new(
                            Arc::clone(engine),
                            is_payer_gated(name),
```
```
        create_pricing_rule::CreatePricingRule,
```

And the denial it produces — `src/service.rs:487-488`:
```
            if self.payer_gated && !crate::state::caller_is_payer_account(&*self.engine) {
                return payer_account_denial(protocol, ctx, Op::NAME, started);
```

The headers that are up to date, for contrast — `src/ops/tag_resource.rs:35-37`:
```
//! This operation is NOT payer-account-gated
//! (`crate::service::PAYER_UNGATED_OPERATIONS`): a recorded call from a non-payer
//! account is answered by resolution.
```
and `src/ops/list_tags_for_resource.rs:18-19`:
```
//! This operation is NOT payer-account-gated
//! (`crate::service::PAYER_UNGATED_OPERATIONS`).
```

The issue the header still points at is recorded as fixed: `list_existing_issues(query="payer-account-authorization", status="all")` returns a single entry, `[fixed] billingconductor payer-account authorization gate absent across the control plane` (id `20261022T200837Z-billingconductor-payer-account-authorization-gate-absent-across-the.md`).

Test coverage of the surface this touches (none of which reads the handler header, which is why the drift is not caught): `tests/all/payer_account_gate.rs` (`every_payer_gated_operation_denies_a_caller_that_is_not_the_payer_account`, named at `src/service.rs:242-243`), `tests/all/payer_account_authorization.rs`, `tests/all/payer_gate_precedes_idempotency_existence_and_assembly.rs`, `tests/all/pricing_rule_core_loop.rs`, `tests/all/pricing_rule_lifecycle.rs`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/create_pricing_rule.rs:8-14`: the header says the payer-account gate is "NOT DECIDED HERE" and "is tracked by its own issue (`billingconductor-payer-account-authorization-gate-absent-across-the`)".
2. Read `src/service.rs:186-193`: `PAYER_UNGATED_OPERATIONS` lists only `ListTagsForResource`, `TagResource` and `UntagResource`, and `is_payer_gated` is its complement — so `CreatePricingRule` is gated.
3. Read `src/service.rs:265-299`: `create_pricing_rule::CreatePricingRule` is one of the 34 operations registered into the `PreHandlerChecks` table, which is constructed with `is_payer_gated(name)` (`src/service.rs:257-259`).
4. Read `src/service.rs:487-488`: for a payer-gated operation the wrapper answers `payer_account_denial(...)` — HTTP 403 `AccessDeniedException` — before dispatching, i.e. before `CreatePricingRule::handle` ever runs.
5. Compare with `src/ops/tag_resource.rs:35-37`, `src/ops/untag_resource.rs:22` and `src/ops/list_tags_for_resource.rs:18-19`: every other header that mentions the gate names `crate::service::PAYER_UNGATED_OPERATIONS`, the live seam, rather than an issue.
6. Run `list_existing_issues(query="payer-account-authorization", status="all")`: the issue the header names is reported `[fixed]`, so the header documents a gap the crate closed.
