Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: eeb4436ae873a0c773eb31b138e141d081e09af2

# The narrow-one-association rule is implemented twice: BatchDisassociate hand-rolls `apply_disassociation` beside the crate's shared `remove_association_periods`

_Filed: 2026-12-25T23:37:43Z_
_Operation: BatchDisassociateResourcesFromCustomLineItem | Class: maintainability_

> _Note: this issue was identified against the code base at commit `eeb4436ae873a0c773eb31b138e141d081e09af2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states that taking billing periods out of a resource association is ONE rule with ONE implementation: `crate::state::remove_association_periods` narrows every association a predicate picks, drops one left in effect in no billing period at all, and writes nothing when the span bound refuses the removal. Two of the three callers of that rule use it — `remove_billing_group` (state.rs:3531) ends the associations other percentage items hold to a deleted group through it, and `take_item_association_periods` (state/item_associations.rs:55) narrows the associations keyed on a custom line item through it.

The third site — the one operation whose whole job is to narrow associations — does not. `BatchDisassociateResourcesFromCustomLineItem` carries its own `apply_disassociation` helper, which re-states the same three clauses against one association picked by INDEX rather than by predicate: call `remove_periods(removed)`, drop the record when `is_empty()`, hand the `PeriodsRemoval` outcome back. Its doc comment restates the shared helper's own sentences ("An association left in effect in no period at all is dropped, and one the range shares no period with is left exactly as it is"; "A removal the store's bound on an association's separate stretches of billing periods refuses writes nothing").

So the rule has two copies that can drift: a change to what happens to an emptied association, or to how a refused removal is left unwritten, has to be made in both places or the delete/narrow paths and the disassociate path start disagreeing about the same association record. The handler can call the shared helper with the predicate `|association| association.arn == resource_arn` — exactly one association can carry that ARN, so the returned `PeriodsRemoval` is the same value for the same element, the same record is dropped when it empties, and the same nothing is written at the span bound. Every response, every per-element `SERVICE_LIMIT_EXCEEDED` failure and its message, and every existing test stay byte-identical; only the place the rule is decided moves.

## Evidence

The crate's shared rule, `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:2092-2131`:

```
/// Take the billing periods `removed` names out of the associations of `associations`
/// that `narrowed` picks out, and report what that did to them as a whole.
///
/// Each picked association keeps whatever of itself lies outside the removal and is
/// DROPPED once it is in effect in no billing period at all
/// ([`ResourceAssociationRecord::remove_periods`]), the way the disassociation that ends
/// an association over a range drops it ...
/// The whole narrowing is refused at the [`MAX_BILLING_PERIOD_SPANS`] bound ...
pub fn remove_association_periods(
    associations: &mut Vec<ResourceAssociationRecord>,
    removed: &BillingPeriodSpan,
    narrowed: impl Fn(&ResourceAssociationRecord) -> bool,
) -> PeriodsRemoval {
```

Its two in-crate callers, `src/state.rs:3530-3534`:

```
        for item in self.custom_line_items.values_mut() {
            remove_association_periods(&mut item.associated_resources, &ended, |association| {
                association.arn == group_arn
            });
        }
```

and `src/state/item_associations.rs:54-59`:

```
    for span in removed {
        match remove_association_periods(&mut kept, span, &narrowed) {
            PeriodsRemoval::Changed => outcome = PeriodsRemoval::Changed,
            PeriodsRemoval::Unchanged => {}
            PeriodsRemoval::AtSpanLimit => return PeriodsRemoval::AtSpanLimit,
        }
    }
```

The second copy, hand-rolled in the handler — `src/ops/batch_disassociate_resources_from_custom_line_item.rs:187-213`:

```
/// Apply a disassociation of the billing periods `removed` names to the stored
/// association at `index`, and report what it did.
...
/// An association left in effect in no period at all is dropped, and one the range
/// shares no period with is left exactly as it is, so a retry of the same request
/// changes nothing. A removal the store's bound on an association's separate stretches
/// of billing periods refuses writes nothing
/// ([`crate::state::ResourceAssociationRecord::remove_periods`]).
fn apply_disassociation(
    associations: &mut Vec<crate::state::ResourceAssociationRecord>,
    index: usize,
    removed: &crate::state::BillingPeriodSpan,
) -> crate::state::PeriodsRemoval {
    let Some(association) = associations.get_mut(index) else {
        return crate::state::PeriodsRemoval::Unchanged;
    };
    let outcome = association.remove_periods(removed);
    if association.is_empty() {
        associations.remove(index);
    }
    outcome
}
```

and its only call site, `src/ops/batch_disassociate_resources_from_custom_line_item.rs:390-416`, which looks the association up by ARN first anyway — the very predicate the shared helper takes:

```
            if let Some(index) = target
                .associated_resources
                .iter()
                .position(|association| association.arn == resource_arn)
            {
                match apply_disassociation(&mut target.associated_resources, index, &removed) {
```

Test coverage that a collapse must leave unchanged: `tests/all/batch_disassociate_resources_from_custom_line_item.rs`, `tests/all/resource_association_billing_periods.rs`, `tests/all/bounded_delete_narrows_resource_associations.rs`, `tests/all/resource_re_association_restores_billing_periods.rs`, `tests/all/percentage_custom_line_item_resource_associations.rs`, `tests/all/association_size_is_billing_period_scoped.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs and read the header of `remove_association_periods` (lines 2092-2104): it states the rule for narrowing a picked association — keep what lies outside the removal, drop a record left in effect in no billing period, refuse the whole narrowing at the MAX_BILLING_PERIOD_SPANS bound without writing.
2. Confirm the two in-crate callers of that shared rule: `remove_billing_group` at src/state.rs:3531 and `remove_association_period_spans` at src/state/item_associations.rs:55.
3. Open src/ops/batch_disassociate_resources_from_custom_line_item.rs:187-213 and read `apply_disassociation`: the same three clauses are restated in its doc and re-implemented against one association picked by index.
4. Note at src/ops/batch_disassociate_resources_from_custom_line_item.rs:390-394 that the call site already locates the association by `association.arn == resource_arn` — the exact predicate `remove_association_periods` takes — so the shared helper fits the call without changing its answer.
5. Replace the hand-rolled helper with `crate::state::remove_association_periods(&mut target.associated_resources, &removed, |association| association.arn == resource_arn)` and re-run the named suites: the successfully-disassociated/failed element lists, the SERVICE_LIMIT_EXCEEDED reasons and messages, and every assertion must be identical.
