Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 0353934775d2f174e8f6c2374520487a76e20f6e

# RedeemCredits locks the promotional-credit-code registry while holding this service's own state lock, the one thing the crate states must never happen

_Filed: 2026-12-23T12:58:50Z_
_Operation: RedeemCredits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0353934775d2f174e8f6c2374520487a76e20f6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other cross-store path in this crate reads (or writes) the other service's store under its own guard and RELEASES it before this service's store is locked — and the crate states that rule three times as an absolute. `RedeemCredits` is the single exception: it takes this service's billing-ledger guard first (`let mut store = state.lock();`) and then, with that guard still held, takes the guard of the partner-central-benefits credit-code store (`codes.lock().redeem_credit_code(...)`), holding both for the rest of the call.

The handler documents this as a deliberate lock ORDER and asserts an obligation on another crate ("a future reader of billing state from the other service must take them in the same order"), which is exactly the cross-service lock-ordering hazard the crate's own rule exists to make impossible: the discipline every other path follows removes the need for any such ordering contract, because no two guards are ever held at once. The sibling writers of the very same ledger (`SplitCredit`, `TransferCredit`) hold only this service's guard; `GetResourcePolicy` drops this service's guard inside the `if` condition at line 211 before reaching AWS RAM's store at line 223; `billing_group_views`, `organization_management_account_id`, `contract_access`, `enterprise_support_read_refusal` and `subscribed_support_plan_name` all resolve their foreign fact before this store is locked.

The result is that this one operation makes the emulator's billing crate hold two services' mutexes simultaneously, so the no-two-guards invariant the rest of the crate relies on is no longer true of the process, and any future reader of the billing store from the credit-code service (or from anything between them) deadlocks.

## Evidence

The crate states the rule absolutely — services/service-com-amazonaws-billing-awsbilling/src/state/private_pricing_contracts.rs:250-257:

    /// The facts are read under a guard this takes and RELEASES again, so the
    /// refusal a handler composes from them is composed with NO lock of this
    /// service held: composing it resolves the caller's identity
    /// ([`super::caller_identity_arn`]), which reaches another service's store, and
    /// that must never happen inside this service's critical section.

and names it a crate-wide discipline — src/state/recorded_charges.rs:126-132:

    /// Reads that store under its own guard and releases it before answering, so a
    /// caller holds no second guard while it takes one of its own — the lock
    /// discipline every cross-store read of this service follows (see the
    /// `account_relationships` module).

and again — src/state/billing_group_views.rs:26-28:

    //! What a read of this plane reports is therefore the stored views and these
    //! derived ones together ([`visible_billing_views`]); a handler resolves them
    //! BEFORE it locks this service's own store, so serving one request never holds
    //! two services' stores at once.

The handler breaks it — src/ops/redeem_credits.rs:166-171:

        // LOCK ORDER, where this handler is the only holder of both: the billing ledger
        // FIRST, then the credit-code registry below. Taking them in that order is what
        // makes the redemption atomic — the capacity guard that follows cannot be
        // overtaken between the check and the insert — and a future reader of billing
        // state from the other service must take them in the same order.
        let mut store = state.lock();

and src/ops/redeem_credits.rs:183-187, with `store` still live (it is used again at lines 207-208 and 276):

        let codes = partner_state::service_state(&*self.engine)
            .ok_or_else(|| unavailable_store("the promotional credit code registry is unavailable"))?;
        let redeemed = codes
            .lock()
            .redeem_credit_code(&input.promo_code, account_id, now_millis)

The sibling that does follow the rule — src/ops/get_resource_policy.rs:211 and :223:

        if state.lock().custom_view(&input.resource_arn).is_none() {
        ...
        let policy = crate::state::attached_resource_policy(&*self.engine, &input.resource_arn);

(`attached_resource_policy` itself takes the AWS RAM guard — src/state/resource_policy.rs:95-107 — which is why the billing guard is a temporary in the `if` condition.)

Test coverage: tests/all/redeem_credits.rs and tests/all/credit_token_records.rs exercise the redemption end to end; neither pins the order in which the two guards are taken, so restructuring the redemption to hold one guard at a time leaves every response and every test unchanged.

## Steps to Reproduce

1. Read services/service-com-amazonaws-billing-awsbilling/src/state/private_pricing_contracts.rs:250-257 and src/state/recorded_charges.rs:126-132: both state that reaching another service's store while this service's guard is held must never happen, and call it the discipline every cross-store read of this service follows.
2. Read src/ops/redeem_credits.rs:171 — `let mut store = state.lock();` — and then src/ops/redeem_credits.rs:183-187, where the partner-central-benefits store is locked while `store` is still live (it is next used at lines 207-208).
3. Compare with src/ops/get_resource_policy.rs:211/223, src/ops/associate_contract.rs:236-243, src/ops/get_enterprise_support_charge_summary.rs:261-271 and src/state/billing_group_views.rs:97-115: every one of them resolves or releases the foreign store before (or without) holding this service's guard.
4. Confirm the hazard is latent rather than theoretical: `grep -rn awsbilling services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src` returns nothing today, so the ordering contract the comment imposes on that crate is unenforced and unchecked.
