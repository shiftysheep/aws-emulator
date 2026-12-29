Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 5a99aa8f23587a50b7a1da99fd788af97c297314

# The "a signed metering call's buyer is the caller's account, named by the account-id form alone" reading is spelled twice, once per handler

_Filed: 2026-12-28T19:16:39Z_
_Operation: MeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `5a99aa8f23587a50b7a1da99fd788af97c297314`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Two handlers of this crate independently compute WHO a signed call meters for, and independently decide WHICH of the two customer forms names that buyer. `MeterUsage` spells it in `src/ops/meter_usage.rs:382-383` and `RegisterUsage` spells the same two steps in `src/ops/register_usage.rs:224` and `src/ops/register_usage.rs:285-289`: take `::engine::emulator_account_id()`, then build a `CustomerIdentity` with the legacy `CustomerIdentifier` form left EMPTY and the account-id form carrying the value. Both copies then feed the SAME single-homed decision, `MeteringState::entitlement_refusal_at`.

This is the one shared reading of this service that is not single-homed. Every other rule the two metering operations share already lives in exactly one module with a doc saying so — the entitlement verdict (`src/state/entitlement.rs`), the catalog lookup (`src/state/catalog.rs`), the dimension verdict (`src/state/usage_dimension.rs`), the quantity pair (`src/state/quantity.rs`), the allocation tags (`src/state/allocation_tags.rs`), the reported-instant window (`src/state/usage_window.rs`), the product-naming clause (`src/service/required_members.rs`) and the platform gate (`src/service/caller_platform.rs`) — and the pairing of a buyer's two customer members is itself declared to have exactly one home (`src/state.rs:48-50`). The two copies here can drift: if one handler were changed to also fill the legacy form (`CustomerIdentity::new(Some(&customer), Some(&customer))`, which is what the publication seam in the sibling agreement crate writes for a grant) the two operations would disagree about whose usage the ledger holds, because `CustomerIdentity::forms()` would then yield a second key for one of them and not the other.

Fix: give this reading one home (a function beside `caller_platform`/`CustomerIdentity` that answers the caller's account id and its `CustomerIdentity`) and have both handlers call it. Both handlers keep passing the same identity to the same helpers, so every response and every existing test is unchanged.

## Evidence

Copy 1 — `src/ops/meter_usage.rs:378-383`:
```
        // The buyer's credentials sign this call, so the usage is metered against the
        // caller's own account: the one canonical account this emulator vends. The buyer is
        // therefore named by its account id alone, which is the pair every decision about
        // whose usage this is — entitlement and the ledger alike — is taken over.
        let customer = ::engine::emulator_account_id().to_string();
        let caller = crate::state::CustomerIdentity::new(None, Some(&customer));
```

Copy 2 — `src/ops/register_usage.rs:222-224`:
```
        // The buyer's credentials sign this call, so the customer being registered is
        // the caller's own account: the one canonical account this emulator vends.
        let customer = ::engine::emulator_account_id().to_string();
```
and `src/ops/register_usage.rs:285-289`:
```
        let not_entitled = state.entitlement_refusal_at(
            &input.product_code,
            crate::state::CustomerIdentity::new(None, Some(&customer)),
            crate::state::now_epoch_secs(),
        );
```

The convention the two copies break, stated by this crate about this very pairing — `src/state.rs:48-50`:
```
/// The pair of members a usage record identifies its buyer by — the one place a record's
/// two customer forms become one identity.
mod customer_identity;
```
and `src/state/entitlement.rs:5-12`, about the decision both copies feed:
```
//! One decision, reached from the same store by every operation that refuses an
//! unentitled buyer — `MeterUsage` and `RegisterUsage` with
//! `CustomerNotEntitledException`, `BatchMeterUsage` with the `CustomerNotSubscribed`
//! record status — so it lives here rather than in each of them
```
`::engine::emulator_account_id` appears in production code in exactly these two places (grep over `src/`: `src/ops/meter_usage.rs:382`, `src/ops/register_usage.rs:224`; every other hit is a `#[cfg(test)]` fixture).

Tests that already cover both copies and must stay green unchanged: `src/service/product_code.rs::a_product_code_the_model_admits_is_judged_by_the_platform_and_the_catalog` (drives `MeterUsage` and `RegisterUsage` against a product whose `entitled_customers` is `[::engine::emulator_account_id()]`, `src/service/product_code.rs:165`), `src/state/entitlement.rs::tests` (seeds grants for `caller_account()`, `src/state/entitlement.rs:187-189`), `src/service/required_members.rs::the_product_naming_clause_is_answered_before_the_caller_and_the_catalog`, and the wire suite `tests/all/metering_loop.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs` at lines 378-383 and read the comment plus the two statements that derive the caller's buyer identity.
2. Open `src/ops/register_usage.rs` at lines 222-224 and 285-289 and read the same derivation written a second time (the account id, then a `CustomerIdentity` whose legacy-identifier form is `None`).
3. Run `rg -n 'emulator_account_id' src/` in the crate and confirm the only two non-test occurrences are those two handlers — there is no shared helper, unlike every other rule the two operations share.
4. Compare with `src/state.rs:48-50` and `src/state/entitlement.rs:5-12`, which state that the pairing of a buyer's two customer forms and the entitlement verdict each have exactly ONE home in this crate.
5. Confirm the duplication is load-bearing: change only `src/ops/register_usage.rs:287` to `crate::state::CustomerIdentity::new(Some(&customer), Some(&customer))`; `MeterUsage` and `RegisterUsage` now disagree about which forms name the caller, and nothing in the crate makes the two agree.
