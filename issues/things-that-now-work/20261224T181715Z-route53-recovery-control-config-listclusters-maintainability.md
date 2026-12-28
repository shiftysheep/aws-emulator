Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 4a0dc0883880b7057d1074c45df6c370f9fc6606

# The "records of a parent, in creation order" projection is written out four times in state.rs instead of being shared the way the naming rule already is

_Filed: 2026-12-24T18:17:15Z_
_Operation: ListClusters | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4a0dc0883880b7057d1074c45df6c370f9fc6606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every list operation of this crate pages through a projection built by the same two-step computation: collect the records that belong to the parent, then sort them by the record's `seq` (the creation-order number `Store::next_seq` hands out). That computation is written out FOUR separate times in `src/state.rs` — once per record kind (`ordered_clusters`, `ordered_control_panels`, `ordered_routing_controls`, `ordered_safety_rules`) — so the four copies can drift: a copy that loses its `sort_by_key(|…| ….seq)` silently changes the page order of its list operation to the store's `BTreeMap` ARN order, and nothing in the other three copies notices.

The crate already shows the shape of the fix for exactly this situation one screen above, for the OTHER rule the same three nested record kinds share ("a resource's name identifies it within its parent"): that rule is stated once as `holds_name_in_parent` over the `NamedInParent` trait object, with the stated rationale that the kinds "share one compiled predicate and cannot drift apart". The ordering rule has no such single statement even though it is about the same records and the same parents. Sharing it (one `seq`-and-parent accessor trait, one ordering function) leaves every response byte-for-byte identical and every existing test unchanged — the projection it computes is the same list in the same order.

A by-product visible in `delete_cluster.rs`: because there is no shared way to ask "the panels of this cluster", that handler calls `ordered_control_panels(Some(..))` — which allocates and SORTS a vector — only to `.count()` the non-default panels, next to a sibling count (`routing_control_count`, `safety_rule_count`) that scans in place.

## Evidence

Copy 1 — `services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs:987-991`:

    pub fn ordered_clusters(&self) -> Vec<&ClusterRecord> {
        let mut found: Vec<&ClusterRecord> = self.clusters.values().collect();
        found.sort_by_key(|cluster| cluster.seq);
        found
    }

Copy 2 — `src/state.rs:998-1006`:

    pub fn ordered_control_panels(&self, cluster_arn: Option<&str>) -> Vec<&ControlPanelRecord> {
        let mut found: Vec<&ControlPanelRecord> = self
            .control_panels
            .values()
            .filter(|cp| cluster_arn.is_none_or(|arn| cp.cluster_arn == arn))
            .collect();
        found.sort_by_key(|cp| cp.seq);
        found
    }

Copy 3 — `src/state.rs:975-983`:

    pub fn ordered_routing_controls(&self, control_panel_arn: &str) -> Vec<&RoutingControlRecord> {
        let mut found: Vec<&RoutingControlRecord> = self
            .routing_controls
            .values()
            .filter(|rc| rc.control_panel_arn == control_panel_arn)
            .collect();
        found.sort_by_key(|rc| rc.seq);
        found
    }

Copy 4 — `src/state.rs:932-940`:

    pub fn ordered_safety_rules(&self, control_panel_arn: &str) -> Vec<&SafetyRuleRecord> {
        let mut found: Vec<&SafetyRuleRecord> = self
            .safety_rules
            .values()
            .filter(|rule| rule.control_panel_arn == control_panel_arn)
            .collect();
        found.sort_by_key(|rule| rule.seq);
        found
    }

The crate's own statement of how such a shared rule is kept from drifting, for the sibling rule over the same records — `src/state.rs:716-719`:

    /// rename onto the name that resource already carries is never refused as taken. Written
    /// against [`NamedInParent`] as a trait OBJECT, so the kinds share one compiled predicate
    /// and cannot drift apart on how a name is compared or how the renamed resource is
    /// excluded.

The by-product call site — `src/ops/delete_cluster.rs:195-199`:

        let user_panels = guard
            .ordered_control_panels(Some(&input.cluster_arn))
            .iter()
            .filter(|panel| !panel.default_control_panel)
            .count();

Call sites that must keep answering identically: `src/ops/list_clusters.rs:169`, `src/ops/list_control_panels.rs:206`, `src/ops/list_routing_controls.rs:200`, `src/ops/list_safety_rules.rs:197`.

Existing tests that cover the ordering the fix must preserve: `tests/all/list_clusters.rs:159-197` (paging "must yield every stored cluster once", the first page's `NextToken` naming the next item); `tests/all/recovery_control_lifecycle.rs:1436` ("caller-created panels in a known order: the expected order is creation order") and its `ListRoutingControls` paging rows at `tests/all/recovery_control_lifecycle.rs:478-511`; `tests/all/safety_rules.rs:467` ("expected every rule once, in creation order"); plus the `state.rs` unit tests in `mod tests` (`src/state.rs:1868+`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs and read the four `ordered_*` methods at lines 932-940, 975-983, 987-991 and 998-1006: each one collects the matching records and then sorts them by `seq`, i.e. the same creation-order rule written four times.
2. Compare with src/state.rs:710-729, where the sibling rule shared by the same record kinds (name-identifies-within-parent) is stated ONCE as `holds_name_in_parent` over the `NamedInParent` trait object, with the explicit rationale that the kinds 'cannot drift apart'.
3. Delete the `found.sort_by_key(..)` line from any ONE of the four copies and run the crate's tests: only that kind's ordering test fails, proving the four copies carry the rule independently.
4. Confirm the fix is response-neutral: the shared projection returns the same records in the same order, so tests/all/list_clusters.rs, tests/all/recovery_control_lifecycle.rs and tests/all/safety_rules.rs must all pass unchanged.
