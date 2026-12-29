Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: d0048a74b85c464ad1f66368ba0bf0fe061ed3de

# The "is this resource hosted on the addressed cluster" predicate is written three times in state.rs

_Filed: 2026-12-27T03:24:13Z_
_Operation: ListRoutingControls | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d0048a74b85c464ad1f66368ba0bf0fe061ed3de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The cluster-endpoint narrowing rule — "a resource is served here only when the cluster whose endpoint the request reached hosts it, and a request that named no cluster is held to none" — is implemented three separate times in this crate's own `src/state.rs`, once per lookup, instead of once in a helper the three lookups call.

`DataPlane::record` (the single-control lookup behind `GetRoutingControlState` and both updates) writes the predicate inline; `DataPlane::routing_controls_in` (the listing behind `ListRoutingControls`) writes a second, character-identical copy over the same `RoutingControlRecord` type rather than reaching the rule through `record`; and `DataPlane::holds_control_panel` (the `ControlPanelArn` filter's existence check, also in `ListRoutingControls`) writes a third, structurally identical copy over a control-panel record.

The copies can drift: the listing's copy and the single-control copy are the same rule about the same record type, so a change to how "hosted here" is decided has to be made in two places that nothing ties together, and the doc on `record` already states the rule is meant to be read in one place ("the ONE reading"), enumerating only the lookups that do go through it. Collapsing the three into one predicate (e.g. a private `fn hosted_here(addressed, cluster_arn) -> bool` the three call) changes no response and no existing test: each copy already evaluates to exactly the same boolean for the same inputs.

## Evidence

All three copies live in `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/state.rs`, in the one `impl DataPlane`:

Copy 1 — the single-control lookup, state.rs:252-261:
```
    fn record(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        routing_control_arn: &str,
    ) -> Option<&RoutingControlRecord> {
        self.registry
            .routing_controls
            .get(routing_control_arn)
            .filter(|record| addressed.is_none_or(|cluster| cluster.hosts(&record.cluster_arn)))
    }
```

Copy 2 — the listing, state.rs:314-320 (character-identical predicate over the same record type, and it does NOT go through `record`):
```
        self.registry
            .routing_controls
            .values()
            .filter(|record| {
                addressed.is_none_or(|cluster| cluster.hosts(&record.cluster_arn))
                    && control_panel_arn.is_none_or(|panel| record.control_panel_arn == panel)
            })
```

Copy 3 — the control-panel filter's existence check, state.rs:277-283:
```
        self.registry
            .control_panels
            .get(arn)
            .is_some_and(|panel| {
                addressed.is_none_or(|cluster| cluster.hosts(&panel.cluster_arn))
            })
```

The rule is documented as belonging in one place, state.rs:248-251 (doc on `record`):
```
    /// The registry's record for `routing_control_arn` as the cluster endpoint this request
    /// reached serves it: the ONE reading of "a routing control this endpoint hosts", so
    /// every lookup of this plane — the state read, the cluster an update resolves and the
    /// write itself — narrows the registry the same way.
```

The single shared primitive the three copies all bottom out in already exists — `src/service/cluster_endpoint.rs:63-68`:
```
    /// Whether `cluster_arn` names the cluster this request was addressed to — the test a
    /// resource of the control plane's registry is held to before this endpoint reports it.
    #[must_use]
    pub fn hosts(self, cluster_arn: &str) -> bool {
```

Test coverage that pins the behaviour of all three copies and must stay unchanged:
- `tests/all/cluster_scoped_listing.rs:184` `an_unfiltered_listing_reports_the_routing_controls_of_the_cluster_addressed`, `:252` `a_control_panel_filter_is_served_only_at_its_own_clusters_endpoint`, `:336` `an_address_that_names_no_cluster_is_held_to_none`
- `tests/all/cluster_scoped_state_updates.rs:372` `an_address_that_names_no_cluster_holds_a_batch_to_one_cluster`
- `tests/all/state_read_agrees_with_listing.rs`, `tests/all/update_agrees_with_listing.rs`
- `src/service/cluster_endpoint.rs:94` `only_a_clusters_own_published_address_names_it`

## Steps to Reproduce

1. Open `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/state.rs` and read `impl DataPlane`.
2. Read `DataPlane::record` (lines 252-261): the hosting test is `addressed.is_none_or(|cluster| cluster.hosts(&record.cluster_arn))`.
3. Read `DataPlane::routing_controls_in` (lines 309-323), the lookup `ListRoutingControls` calls at `src/ops/list_routing_controls.rs:286`: the same expression is written again instead of reaching the rule through `record`.
4. Read `DataPlane::holds_control_panel` (lines 272-283), called from `src/ops/list_routing_controls.rs:274`: a third structurally identical copy, over `panel.cluster_arn`.
5. Compare with the doc on `record` at lines 248-251, which states the narrowing is "the ONE reading of 'a routing control this endpoint hosts'", and note the listing is not among the lookups it lists.
6. Observe that changing the hosting rule requires editing two independent copies of the same predicate over the same `RoutingControlRecord` type, with nothing tying them together.
