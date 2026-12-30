Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 6ec1081d165feb0d38189c2fb3299e72ccdd15bd

# The pricing-plan store cap is justified in three places by "nothing in this slice deletes a pricing plan", although DeletePricingPlan is implemented and removes one

_Filed: 2026-12-29T23:07:52Z_
_Operation: CreatePricingPlan | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6ec1081d165feb0d38189c2fb3299e72ccdd15bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_PRICING_PLANS` is the store cap `CreatePricingPlan` refuses a create at. Its justification — repeated verbatim in three places in this crate — is that no operation of this slice can ever delete a pricing plan, so the cap is the only thing that keeps the map from growing without bound and a caller that reaches it is stuck for good.

That statement is false in the same crate. `src/ops/delete_pricing_plan.rs` is a fully implemented handler (it gates on AWS-managed plans, on billing groups that reference the plan in any generation, and on billing transfer preferences that name it) and then calls `state.remove_pricing_plan(&plan_arn)`, which takes the plan out of `state.pricing_plans` — the very map `MAX_PRICING_PLANS` bounds. `release_idempotent_arns` is called from `remove_pricing_plan` (`src/state.rs:3933`), and `tests/all/pricing_plan_delete.rs` exercises the removal.

The crate already states the correct rule for the sibling resource: `MAX_PRICING_RULES` (`src/state.rs:4675-4679`) says "A rule IS deletable (`DeletePricingRule`), so a caller that reaches the cap can make room by deleting one rather than being stuck", and `CreatePricingRule` repeats it at its own cap check. The pricing-plan half of that same pair says the opposite about an equally deletable resource, and `MAX_BILLING_GROUPS` (`src/state.rs:4545-4546`) points a reader at `MAX_PRICING_PLANS` "for why it exists", so the stale sentence is what a maintainer of a third cap reads as the rule.

Consequences of the drift, all on maintainers rather than on the wire: a reader following the census believes a caller at the pricing-plan cap has no way out (so a 402 at the cap looks terminal instead of recoverable by `DeletePricingPlan`), and believes `pricing_plans` is append-only — which is exactly the assumption that makes it safe to key other structures on a plan ARN without a reclamation path. Nothing about `MAX_PRICING_PLANS`, the 402, or `DeletePricingPlan` should change: the three sentences are the stale half, and correcting them leaves every response and every existing test unchanged.

## Evidence

Site 1 — the constant's own doc, `src/state.rs:4536-4543`:
```
/// How many pricing plans this emulator stores for the account.
///
/// A CHOSEN bound, not an AWS limit (the real service's quota is adjustable per
/// account). It exists because nothing in this slice deletes a pricing plan, so
/// without it one caller could grow the store with every request. A create past the
/// cap is REFUSED with the modelled `ServiceLimitExceededException` rather than
/// evicting someone else's resource: a stored resource must stay readable.
pub const MAX_PRICING_PLANS: usize = 1000;
```

Site 2 — the cap check this issue is filed against, `src/ops/create_pricing_plan.rs:230-233`:
```
        // Nothing in this slice deletes a pricing plan, so the store is bounded by
        // an explicit maximum and a create past it is refused rather than served by
        // evicting a plan a later caller must still be able to read.
        if state.pricing_plans.len() >= crate::state::MAX_PRICING_PLANS {
```

Site 3 — `src/ops/create_billing_group.rs:420-424`:
```
        // Nothing in this slice deletes a pricing plan and a group is deleted only
        // when the caller asks, so both stores are bounded by an explicit maximum
        // and a create past it is refused rather than served by evicting a resource
        // a later caller must still be able to read.
        if state.billing_groups.len() >= crate::state::MAX_BILLING_GROUPS {
```

The other side — the delete that does exist, `src/ops/delete_pricing_plan.rs:263-269`:
```
        // One state method removes the plan and the index entries that only existed
        // because of it: its name-index entry (so the name can be reused) and the
        // idempotency entries that named it. It keeps the plan's own record of the
        // billing periods it existed in, which the delete ends at the period the call is
        // made in rather than erasing: the periods before it are closed bills the plan
        // really priced, and they go on reporting it and its associations.
        state.remove_pricing_plan(&plan_arn);
```

The rule the crate states for the structurally identical sibling cap, `src/state.rs:4675-4679`:
```
/// How many pricing rules this emulator stores for the account. A CHOSEN bound;
/// see [`MAX_PRICING_PLANS`] for why it exists and how it is enforced. A rule IS
/// deletable (`DeletePricingRule`), so a caller that reaches the cap can make room
/// by deleting one rather than being stuck.
pub const MAX_PRICING_RULES: usize = 1000;
```
and the matching comment at the sibling cap check, `src/ops/create_pricing_rule.rs:305-308`:
```
        // The store is bounded by an explicit maximum and a create past it is refused
        // rather than served by evicting a rule a later caller must still be able to
        // read; a caller at the cap makes room with `DeletePricingRule`.
        if state.pricing_rules.len() >= crate::state::MAX_PRICING_RULES {
```

And the third cap that forwards to the stale sentence, `src/state.rs:4545-4547`:
```
/// How many billing groups this emulator stores for the account. A CHOSEN bound;
/// see [`MAX_PRICING_PLANS`] for why it exists and how it is enforced.
pub const MAX_BILLING_GROUPS: usize = 1000;
```

Test coverage of the surface the stale sentences describe (none of them reads the census, which is why the drift is not caught): `tests/all/pricing_plan_delete.rs`, `tests/all/deleted_pricing_plan_period_reads.rs`, `tests/all/deleted_pricing_plan_holds_pricing_rule_back.rs`, `tests/all/idempotency_token_reclamation.rs`, `tests/all/pricing_plan_list.rs`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:4539`: the `MAX_PRICING_PLANS` doc justifies the cap with "It exists because nothing in this slice deletes a pricing plan, so without it one caller could grow the store with every request."
2. Read `src/ops/create_pricing_plan.rs:230-232`: the comment above the cap check repeats "Nothing in this slice deletes a pricing plan".
3. Read `src/ops/create_billing_group.rs:420-421`: the same claim appears a third time ("Nothing in this slice deletes a pricing plan and a group is deleted only when the caller asks").
4. Read `src/ops/delete_pricing_plan.rs:160-285`: `DeletePricingPlan` is implemented (it is not a scaffold — it validates the ARN, refuses AWS-managed plans, gates on referencing billing groups and transfer preferences) and at line 269 calls `state.remove_pricing_plan(&plan_arn)`, which removes the entry from `state.pricing_plans` — the map `MAX_PRICING_PLANS` bounds.
5. Read `src/state.rs:4675-4679` and `src/ops/create_pricing_rule.rs:305-307`: the sibling cap for pricing rules states the opposite and correct rule — "A rule IS deletable (`DeletePricingRule`), so a caller that reaches the cap can make room by deleting one rather than being stuck" — proving the pricing-plan sentences are the half that drifted.
6. Read `src/state.rs:4545-4546`: `MAX_BILLING_GROUPS` refers a reader to `MAX_PRICING_PLANS` "for why it exists", so the stale justification is the one a maintainer of another cap inherits.
