Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: e4f5508bde4cfa5f84dad4930913c99ac505403c

# The "is this name held by another resource of this kind" lookup is written out three times in state.rs, once per named resource kind, plus a fourth time inline in state/transfer_billing_groups.rs

_Filed: 2026-12-14T01:19:39Z_
_Operation: CreatePricingRule | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e4f5508bde4cfa5f84dad4930913c99ac505403c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's name-uniqueness rule — "the per-kind name index holds this name for a resource whose ARN is not the one the request is about" — is implemented four times inside this crate's own code.

Three of the copies are the state helpers `conflicting_pricing_rule_name`, `conflicting_pricing_plan_name` and `conflicting_billing_group_name` (src/state.rs:4313, :4324, :4335). They are byte-for-byte the same computation, differing only in which `*_names` map they read, and their own doc comments say so: the plan helper is documented as "decided the same way as for a rule" and the group helper as "decided the same way as for a pricing plan". A FIXED issue in this crate already quoted them this way (issues/20261207T131326Z-billingconductor-createbillinggroup-maintainability.md: "and `conflicting_pricing_plan_name` / `conflicting_billing_group_name` immediately below it, identical but for the index") but collapsed only the REFUSAL construction into `state/refusals.rs` and left the three lookups as they are.

The fourth copy is the automatic transfer-billing-group creation path, which reads the raw index instead of calling the shared predicate with the crate's documented empty-string sentinel: `self.billing_group_names.contains_key(&name)` (src/state/transfer_billing_groups.rs:159). That is exactly the convention the same FIXED issue established for the three CREATE handlers — `CreateBillingGroup` now calls `state.conflicting_billing_group_name(&input.name, "")` (src/ops/create_billing_group.rs:243-245) — so one create path in this crate follows the convention and the other does not.

Four copies of one rule can drift: a change to how a name index is keyed, or to what counts as "another" resource, has to be made in four places and silently reaches only the ones that were edited. One generic helper taking the index (`&BTreeMap<String, String>`) plus the addressed ARN, with the three per-kind methods as thin wrappers and the transfer path calling the billing-group wrapper with `""`, collapses it. The collapse is behaviour-preserving: each helper filters only an owner whose ARN equals the second argument, and no stored ARN is the empty string, so `conflicting_billing_group_name(&name, "")` returns exactly what `billing_group_names.contains_key(&name)` decides today.

This crate has repeatedly taken fixes of exactly this shape (the generation-supersede rule written three times, the taggable-kind tag-map dispatch written twice, the idempotency-token reclamation written four times), so the pattern and its home are established.

## Evidence

Copy 1 — services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:4307-4318:
```
    /// The pricing rule a name is taken by, when it is not `rule_arn`'s own name.
    ///
    /// `rule_arn` is the rule the request is about, and the empty string for a rule that
    /// does not exist yet (the same sentinel
    /// [`Self::other_auto_associate_billing_groups`] takes), so a rename to the name
    /// already held is not a conflict while a create sees every rule holding the name.
    pub fn conflicting_pricing_rule_name(&self, name: &str, rule_arn: &str) -> Option<&str> {
        self.pricing_rule_names
            .get(name)
            .map(String::as_str)
            .filter(|existing| *existing != rule_arn)
    }
```

Copy 2 — src/state.rs:4320-4329, whose doc ADMITS it is the same rule ("decided the same way as for a rule"):
```
    /// The pricing plan a name is taken by, when it is not `plan_arn`'s own name — the
    /// uniqueness index behind "The name must be unique to each pricing plan", decided
    /// the same way as for a rule — the empty string for a plan that does not exist yet
    /// — so a rename to the name already held is not a conflict.
    pub fn conflicting_pricing_plan_name(&self, name: &str, plan_arn: &str) -> Option<&str> {
        self.pricing_plan_names
            .get(name)
            .map(String::as_str)
            .filter(|existing| *existing != plan_arn)
    }
```

Copy 3 — src/state.rs:4331-4340, whose doc admits the same ("decided the same way as for a pricing plan"):
```
    /// The billing group a name is taken by, when it is not `group_arn`'s own name —
    /// the uniqueness index behind "The names must be unique to each billing group",
    /// decided the same way as for a pricing plan — the empty string for a group that
    /// does not exist yet — so a rename to the name already held is not a conflict.
    pub fn conflicting_billing_group_name(&self, name: &str, group_arn: &str) -> Option<&str> {
        self.billing_group_names
            .get(name)
            .map(String::as_str)
            .filter(|existing| *existing != group_arn)
    }
```

Copy 4 — the raw index read in the fourth create path, src/state/transfer_billing_groups.rs:158-174:
```
                let name = transfer_billing_group_name(&transfer.transfer_id, account_id);
                if self.billing_group_names.contains_key(&name)
                    || self
                        .deleted_billing_group_occupying_name(&name, &billing_period)
                        .is_some()
                {
                    // A billing group name is unique, and a deleted group keeps its claim
                    // on the name for the billing periods it billed in, so the name this
                    // group would carry is not always free.
```

The convention the other create path follows — src/ops/create_billing_group.rs:238-245:
```
        // "The billing group name. The names must be unique." Decided through the same
        // index `UpdateBillingGroup` consults, and answered with the one refusal every
        // claim on a taken resource name earns; the group being created has no ARN yet,
        // so the crate's empty-string sentinel is passed for it — as the two sibling
        // rules below pass it — and EVERY group holding the name refuses the request.
        if let Some(owner) = state
            .conflicting_billing_group_name(&input.name, "")
            .map(str::to_string)
```

The call site this issue is filed against — src/ops/create_pricing_rule.rs:236-243:
```
        // "The pricing rule name. The names must be unique to each pricing rule." Decided
        // through the same index `UpdatePricingRule` consults — the rule being created has
        // no ARN yet, so the crate's empty-string sentinel stands for it and every rule
        // holding the name refuses the request — and answered with the one refusal every
        // claim on a taken resource name earns.
        if let Some(owner) = state
            .conflicting_pricing_rule_name(&input.name, "")
            .map(str::to_string)
```

The prior FIXED issue that quoted these three as "identical but for the index" and collapsed only the refusal half — issues/20261207T131326Z-billingconductor-createbillinggroup-maintainability.md:
```
The helper the three updates already share — src/state.rs:4301-4329:
...
(and `conflicting_pricing_plan_name` / `conflicting_billing_group_name` immediately below it, identical but for the index).
```

Existing test coverage that must stay byte-identical — tests/all/shared_resource_name_conflict.rs:3-17 drives the rule through BOTH operations of all three kinds:
```
//! The ONE name-uniqueness refusal, driven through BOTH operations of each named
//! resource this service's uniqueness rule governs: `CreateBillingGroup` /
//! `UpdateBillingGroup`, `CreatePricingPlan` / `UpdatePricingPlan` and
//! `CreatePricingRule` / `UpdatePricingRule`.
```
with `a_taken_name_earns_the_same_refusal_from_a_create_and_from_an_update` (line 240), `a_resource_may_claim_the_name_it_already_carries` (line 321) and `a_name_another_kind_holds_is_free` (line 359); plus tests/all/transfer_billing_group_auto_creation.rs for the fourth path, and tests/all/pricing_rule_core_loop.rs, tests/all/pricing_plan_update.rs, tests/all/update_billing_group.rs, tests/all/account_exclusivity_refusal.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs and read lines 4307-4340: three public methods — `conflicting_pricing_rule_name`, `conflicting_pricing_plan_name`, `conflicting_billing_group_name` — whose bodies are the identical four-line `get(name).map(String::as_str).filter(|existing| *existing != <arn>)`, differing only in which `*_names` map they read.
2. Read their doc comments: the plan helper says "decided the same way as for a rule" and the group helper says "decided the same way as for a pricing plan" — the crate itself states the three are one rule.
3. Grep the crate for the four name indexes: `rg -n 'billing_group_names|pricing_plan_names|pricing_rule_names' services/service-com-amazonaws-billingconductor-awsbillingconductor/src`. Every read goes through one of the three helpers EXCEPT src/state/transfer_billing_groups.rs:159, which reads `self.billing_group_names.contains_key(&name)` directly.
4. Compare that raw read with src/ops/create_billing_group.rs:243-245, the other create path for the same resource, which calls `state.conflicting_billing_group_name(&input.name, "")` with the crate's documented empty-string sentinel (documented at src/state.rs:4335 and src/state.rs:4346-4348).
5. Read issues/20261207T131326Z-billingconductor-createbillinggroup-maintainability.md (FIXED): it quotes these same three helpers as "identical but for the index" and establishes the empty-string-sentinel convention for creates, but collapses only the `ConflictException` construction into src/state/refusals.rs — the three lookups and the fourth raw read are untouched.
6. Confirm the collapse is behaviour-preserving: each helper excludes only an owner whose ARN equals the second argument, and no ARN this service mints is the empty string (src/state.rs:3201 `mint_resource_id`), so `conflicting_billing_group_name(&name, "")` returns `Some(..)` exactly when `billing_group_names.contains_key(&name)` is true. Every response body and every assertion in tests/all/shared_resource_name_conflict.rs and tests/all/transfer_billing_group_auto_creation.rs stays unchanged.
