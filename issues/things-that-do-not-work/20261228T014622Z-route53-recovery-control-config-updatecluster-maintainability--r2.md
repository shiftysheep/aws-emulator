Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: d910ac75def9c0a330d157b61f8057ccc9cffb69

# State once the "write nothing unless it changed, otherwise re-deploy" rule the four record writers each copy

_Filed: 2026-12-28T01:46:22Z_
_Operation: UpdateCluster | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d910ac75def9c0a330d157b61f8057ccc9cffb69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every writable record kind in this crate implements the SAME rule in its own method: compare the requested value with the stored one, return without writing when they are equal, otherwise write it and make the deployment due again (`self.deploy_due = deploy_due()`). There are four copies — `ClusterRecord::set_network_type`, `ControlPanelRecord::set_name`, `RoutingControlRecord::set_name` and `SafetyRuleRecord::set_name_and_wait_period` — reached from `UpdateCluster`, `UpdateControlPanel`, `UpdateRoutingControl` and `UpdateSafetyRule` respectively.

That is exactly the kind of shared rule this module states ONCE elsewhere: the module doc declares that the rules the stored kinds share are written once over a trait the kinds implement rather than per kind (`holds_name_in_parent` over `NamedInParent`, `in_creation_order` over `CreatedInScope`), "so the kinds share one compiled predicate and cannot drift apart". The redeploy rule is the one shared rule that was not stated that way, so the four copies can drift: three of them are pinned by their own wire test and the safety-rule copy is not, so a change to that copy alone (for instance dropping the equality guard, or forgetting `deploy_due()`) would not be caught.

The fix is to express the compare/write/re-deploy step once (a helper or trait method the four writers call) and keep each writer's own extra step — `set_network_type` returning whether the record changed, `RoutingControlRecord::set_name` advancing `health_check_sequence_number` — at the call site. No response and no existing test changes: the observable behaviour (same `Status`, same `Route53HealthCheckSequenceNumber`, same no-op semantics) is identical.

## Evidence

The rule, stated once per kind — all four in `services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs`:

state.rs:330-337 (cluster)
```
    pub fn set_network_type(&mut self, network_type: String) -> bool {
        if self.network_type == network_type {
            return false;
        }
        self.network_type = network_type;
        self.deploy_due = deploy_due();
        true
```

state.rs:388-394 (control panel)
```
    pub fn set_name(&mut self, name: String) {
        if self.name == name {
            return;
        }
        self.name = name;
        self.deploy_due = deploy_due();
    }
```

state.rs:453-463 (routing control)
```
    pub fn set_name(&mut self, name: String) {
        if self.name == name {
            return;
        }
        self.name = name;
        self.deploy_due = deploy_due();
        // Deploying the changed configuration advances the backing health check's
        // sequence number with it, ...
        self.health_check_sequence_number = self.health_check_sequence_number.saturating_add(1);
    }
```

state.rs:587-594 (safety rule)
```
    pub fn set_name_and_wait_period(&mut self, name: String, wait_period_ms: i32) {
        if self.name == name && self.wait_period_ms == wait_period_ms {
            return;
        }
        self.name = name;
        self.wait_period_ms = wait_period_ms;
        self.deploy_due = deploy_due();
    }
```

The crate's own statement that shared rules of these kinds are written once, state.rs:34-38:
```
//! The two rules the stored kinds share are stated once each, over a trait the kinds
//! implement rather than per kind: a resource's name identifies it within its parent
//! ([`holds_name_in_parent`] over [`NamedInParent`]), and the records a parent scopes are
//! listed in creation order ([`in_creation_order`] over [`CreatedInScope`]) ...
```
and state.rs:722-725: "Written against [`NamedInParent`] as a trait OBJECT, so the kinds share one compiled predicate and cannot drift apart on how a name is compared or how the renamed resource is excluded."

The callers: `src/ops/update_cluster.rs:217` (`record.set_network_type(input.network_type);`), `src/ops/update_control_panel.rs:226` (`record.set_name(input.control_panel_name);`), `src/ops/update_routing_control.rs:246` (`record.set_name(input.routing_control_name);`), `src/ops/update_safety_rule.rs:275` (`record.set_name_and_wait_period(name, wait_period_ms);`).

Tests that already cover the behaviour and must keep passing unchanged: `src/state.rs:1988-2041` `setting_the_network_type_redeploys_only_when_it_changes`; `tests/all/update_cluster.rs:199` `a_changing_update_redeploys_the_cluster_and_a_no_op_does_not`; `tests/all/update_control_panel.rs:321` `a_changing_rename_redeploys_the_panel_and_a_no_op_does_not`; `tests/all/update_routing_control.rs:356` `a_changing_rename_redeploys_the_control_and_a_no_op_does_not`; `tests/all/safety_rules.rs:746` ("RULE: an update moves the rule it addresses onto the name and wait period it carries") — note that `grep -n 'redeploy' tests/all/safety_rules.rs` returns no match, so the safety-rule copy of the rule has no test of its own.

## Steps to Reproduce

1. Open services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs and read lines 330-337, 388-394, 453-463 and 587-594: four methods implementing the same compare / return-without-writing / write-and-`deploy_due()` rule.
2. Read state.rs:34-38 and 722-725, where the module states that rules the stored kinds share are written once over a trait so the kinds "cannot drift apart".
3. Run `grep -n 'redeploy' services/.../tests/all/safety_rules.rs` — no match, while update_cluster.rs:199, update_control_panel.rs:321 and update_routing_control.rs:356 each pin their own copy, so one of the four copies is unpinned and free to drift.
4. Confirm the fix is behaviour-neutral: factoring the compare/write/re-deploy step into one helper leaves `set_network_type`'s bool return, the routing control's `health_check_sequence_number` bump and every response body unchanged.
