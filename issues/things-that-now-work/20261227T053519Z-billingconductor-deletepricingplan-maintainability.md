Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 4e9b7e298f31c06750b72d0f0ea6b68cb11833ac

# The "a record created and deleted in one billing period is reported in no period" guard is implemented twice in state/deleted_records.rs

_Filed: 2026-12-27T05:35:19Z_
_Operation: DeletePricingPlan | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4e9b7e298f31c06750b72d0f0ea6b68cb11833ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeletedRecord` answers two questions about the periods a deleted resource is still REPORTED in, and both of them open by reading the same two month counts (the record's creation billing period and the delete's billing period), bailing out when either is not a billing period, and bailing out again when `created >= deleted`.

`DeletedRecord::reported_versions` writes that guard out at `state/deleted_records.rs:79-87`, and `DeletedPricingPlanRecord::reports_rule_association` — the predicate `DeletePricingPlan`'s conflict gate reaches through `billing_groups_referencing_pricing_plan`'s sibling `pricing_plans_referencing_rule_in_any_period`/`reports_rule_association` — writes the identical guard out again at `state/deleted_records.rs:237-248`. The second copy's own comment points at the first as the place the rule is "stated", which is the admission that there are two copies of one rule.

The module already owns the shared reader for exactly those two keys (`DeletedRecord::period_keys`, `state/deleted_records.rs:105-111`), and the module header states the intent the duplication works against: "Every versioned resource a delete removes ... answers those questions the same way, so they are written once" (`state/deleted_records.rs:14-18`). Two copies can drift: a correction to what "reported in some period" means (for instance if the delete's own period ever became reportable) would have to be made in both, and only one of them is reachable from the pricing-plan/pricing-rule delete gates.

The fix is to read the pair of bounds through one helper beside `period_keys` and have both callers use it. No response and no existing test changes: the two call sites keep returning `Vec::new()` / `false` for exactly the same inputs.

## Evidence

Copy 1 — `DeletedRecord::reported_versions`, services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/deleted_records.rs:78-87:
```
    pub fn reported_versions(&self) -> Vec<Record::Generation> {
        let (Some(created), Some(deleted)) = (
            billing_period_key(&self.record.creation_billing_period()),
            billing_period_key(&self.deletion_billing_period()),
        ) else {
            return Vec::new();
        };
        if created >= deleted {
            return Vec::new();
        }
```

Copy 2 — `DeletedPricingPlanRecord::reports_rule_association`, services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/deleted_records.rs:236-248, whose own comment names the other copy as the statement of the rule:
```
    pub fn reports_rule_association(&self, rule_arn: &str) -> bool {
        let (Some(created), Some(deleted)) = (
            billing_period_key(&self.record.creation_billing_period()),
            billing_period_key(&self.deletion_billing_period()),
        ) else {
            return false;
        };
        // A record whose delete was made in the very period it was created in is reported
        // by no period at all, the guard [`Self::reported_versions`] states for the
        // generations of the same record.
        if created >= deleted {
            return false;
        }
```

The helper that already reads that same pair of keys (plus the period asked about), services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/deleted_records.rs:105-111:
```
    fn period_keys(&self, billing_period: &str) -> Option<(i64, i64, i64)> {
        Some((
            billing_period_key(billing_period)?,
            billing_period_key(&self.record.creation_billing_period())?,
            billing_period_key(&self.deletion_billing_period())?,
        ))
    }
```

The module header stating the one-implementation intent, services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/deleted_records.rs:14-18:
```
//! Every versioned resource a delete removes ([`VersionedResource`]) answers those
//! questions the same way, so they are written once: a resource's own deleted-record type
//! is this one applied to its record ([`DeletedBillingGroupRecord`],
//! [`DeletedPricingRuleRecord`], [`DeletedPricingPlanRecord`]), and none can drift from
//! the others.
```

Test coverage of the surface either copy decides, which must stay unchanged: `tests/all/deleted_pricing_plan_holds_pricing_rule_back.rs` and `tests/all/pricing_rule_delete_reader_agreement.rs` (copy 2, through the pricing-rule delete gate), `tests/all/deleted_pricing_plan_period_reads.rs`, `tests/all/deleted_pricing_rule_period_reads.rs` and `tests/all/deleted_billing_group_period_reads.rs` (copy 1, through the period-scoped listings), plus `tests/all/deleted_billing_group_holds_pricing_plan_back.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/deleted_records.rs and read `DeletedRecord::reported_versions` at lines 78-99: lines 79-87 read `billing_period_key(&self.record.creation_billing_period())` and `billing_period_key(&self.deletion_billing_period())`, bail on either being `None`, and bail again on `created >= deleted`.
2. Read `DeletedPricingPlanRecord::reports_rule_association` at lines 236-266: lines 237-248 repeat exactly the same two `billing_period_key` reads, the same `None` bail-out and the same `created >= deleted` bail-out, differing only in the value returned.
3. Read the comment at lines 243-245: it names `Self::reported_versions` as the place the guard it is re-implementing is "stated", so the second copy documents itself as a copy.
4. Read `DeletedRecord::period_keys` at lines 105-111: the module already has one reader of those two keys, so the duplicated pair has an existing home to move into.
5. Read the module header at lines 14-18, which states that these questions "are written once" so the deleted-record types "cannot drift from the others" — the property the two copies of this one guard break.
