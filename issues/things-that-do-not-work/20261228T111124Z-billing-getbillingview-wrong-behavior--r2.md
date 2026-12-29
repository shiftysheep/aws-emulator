Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 34bc8a86732b583e5140106e7d7e5c8dcd6ff2a3

# The health walk finalizes a view before a non-cyclic source resolves, although its own doc says only a cycle can leave a source unresolved

_Filed: 2026-12-28T11:11:24Z_
_Operation: GetBillingView | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34bc8a86732b583e5140106e7d7e5c8dcd6ff2a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsBillingAwsbillingState::view_health` — the one derivation `GetBillingView`, `ListBillingViews`, `ListBillingViewSegments` and the three source-view writers all report and gate on — walks the source chain with an explicit stack and an `expanded` set. Its doc states that the only way a source can be unresolved when the view drawing from it is finalized is a cycle ("which is only a view whose own source chain leads back to it, the state every writer of a source list refuses to create"), and `own_health` relies on that: a source whose health is absent from `resolved` falls into the `Some(BILLING_VIEW_STATUS_HEALTHY) | None => {}` arm, i.e. is counted as contributing nothing unsound.

That claim is false for a shape with NO cycle in it. Because a source is pushed only when `expanded.insert(source)` succeeds, a view that draws from a source some EARLIER sibling branch already queued is finalized while that source still sits lower on the stack, unresolved. Concretely, with the stored shape A -> [B, C] and C -> [B] (every writer of a source list admits this: nothing draws from itself), the walk finalizes C before B is resolved, so B's `UNHEALTHY` contributes nothing to C inside that walk and C is resolved as HEALTHY.

The answer `GetBillingView(A)` serves is not visibly wrong in that example — A also draws from B directly, and B IS resolved before A is finalized, so A still reports UNHEALTHY/SOURCE_VIEW_UNHEALTHY — which is why this is filed LOW. The defect is that the invariant the `None` arm is written against does not hold: the derivation's result depends on the order sources happen to be queued in, in a shape the service's own writers accept, and the doc asserting otherwise is what a later change to the propagation rules would be read against.

## Evidence

The claim — services/service-com-amazonaws-billing-awsbilling/src/state/health.rs:193-200:
```
    /// The walk expands each view at most once and keeps what it resolved, so a
    /// chain this store holds costs one visit per view and per association
    /// however many views share a source; it holds no recursion, so no stored
    /// chain can size the stack. A source on the walk that is not resolved yet —
    /// which is only a view whose own source chain leads back to it, the state
    /// every writer of a source list refuses to create (see
    /// [`ComAmazonawsBillingAwsbillingState::draws_from`]) — contributes nothing
    /// rather than looping.
```

The code that breaks it — src/state/health.rs:216-239 (a source already in `expanded` is NOT pushed again, so it can stay below the marker of a view that draws from it):
```
        let mut resolved: BTreeMap<&str, ViewHealth> = BTreeMap::new();
        let mut expanded: BTreeSet<&str> = BTreeSet::new();
...
        let mut pending: Vec<(&str, bool)> = vec![(view.arn.as_str(), false)];
        expanded.insert(view.arn.as_str());
        while let Some((arn, sources_pushed)) = pending.pop() {
...
            if !sources_pushed {
                pending.push((current.arn.as_str(), true));
                for source in &current.source_views {
                    if expanded.insert(source.as_str()) {
                        pending.push((source.as_str(), false));
                    }
                }
                continue;
            }
```

What an unresolved source then counts as — src/state/health.rs:288-297:
```
            match resolved
                .get(source.arn.as_str())
                .map(|health| health.status_code.as_str())
            {
                Some(BILLING_VIEW_STATUS_UNHEALTHY) => source_unhealthy = true,
                Some(BILLING_VIEW_STATUS_HEALTHY) | None => {}
```

That `source_unhealthy` is the only path by which a resolved source's UNHEALTHY reaches the view drawing from it (src/state/health.rs:303-323), the status `GetBillingView` reports through `crate::state::health_status` (src/ops/get_billing_view.rs:240-245, 263) and every writer gates on (e.g. src/ops/associate_source_views.rs:253-258, 321-330).

Test coverage: the propagation suite exercises only a LINEAR chain — tests/all/billing_view_health_propagation.rs:220-244 ("A three-link chain: `source` draws from two views of its own, `drawing` draws from `source`, and `far` draws from `drawing`") — so no row stores a view that draws from both another view and that view's own source, and nothing pins the unresolved-source arm. The UPDATING rows would not catch it either: `source.definition_settling(now)` is read directly off the record (src/state/health.rs:285-287) rather than out of `resolved`.

## Steps to Reproduce

1. Store three CUSTOM billing views of the caller's account so that A.source_views = [B, C] and C.source_views = [B] (both writers admit this: `AssociateSourceViews` only refuses a source that `draws_from` the target, src/ops/associate_source_views.rs:264-283).
2. Put B into a state the derivation makes UNHEALTHY — e.g. give B a source whose backing resource is gone, which `own_health` turns into SOURCE_VIEW_NOT_FOUND/UNHEALTHY (src/state/health.rs:272-283, 317-318).
3. Trace `view_health` from A (src/state/health.rs:221-248): pending = [(A,true),(B,false),(C,false)]; the pop takes (C,false), pushes (C,true), and skips re-pushing B because `expanded.insert("B")` already returned false; the next pop is (C,true), so `own_health(C, …, resolved)` runs with `resolved` holding no entry for B.
4. Observe that C is therefore resolved HEALTHY inside that walk — the `None` arm at src/state/health.rs:293 — although B, the only view C draws from, is UNHEALTHY, and no cycle exists anywhere in the stored shape that the doc at src/state/health.rs:196-200 says is the only way this happens.
5. Contrast with `GetBillingView(C)`, where the walk starts at C: B is popped and resolved before (C,true), so the same stored state reports C as UNHEALTHY/SOURCE_VIEW_UNHEALTHY — the same records, two derivations.
