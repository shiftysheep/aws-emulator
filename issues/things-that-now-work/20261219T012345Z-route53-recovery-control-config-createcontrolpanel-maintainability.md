Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: ed3f8b386e7565959bf38f3ff50f1a7fa5da7381

# Collapse the three identical "name taken inside its parent" lookups in state.rs into one

_Filed: 2026-12-19T01:23:44Z_
_Operation: CreateControlPanel | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ed3f8b386e7565959bf38f3ff50f1a7fa5da7381`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule in three places: "a resource's name identifies it within its parent, excluding the resource being renamed". `Store::safety_rule_named`, `Store::control_panel_named` and `Store::routing_control_named` are three structurally identical copies of that predicate, differing only in which map they scan and which field names the parent. Each is the sole gate the create AND the rename of its resource kind pass before taking a name, so the three copies can drift independently: changing the name comparison (for example to make it case-insensitive) or changing how `except_arn` excludes the resource being renamed in one copy silently leaves the other two behaving differently, and a `except_arn` regression would make a rename onto a resource's own current name be refused as "already exists". Collapsing the three into one shared predicate (the records already all expose an `arn`, a `name` and a parent ARN) leaves every response byte-identical and every existing test unchanged - it is a pure de-duplication of the three bodies in `src/state.rs`.

## Evidence

Three copies of one predicate in this crate's own `src/state.rs`:

1. `src/state.rs:816-827` (`safety_rule_named`):
```
    ) -> Option<&SafetyRuleRecord> {
        self.safety_rules.values().find(|rule| {
            rule.control_panel_arn == control_panel_arn
                && rule.name == name
                && except_arn.is_none_or(|arn| rule.arn != arn)
        })
    }
```

2. `src/state.rs:836-847` (`control_panel_named`):
```
    ) -> Option<&ControlPanelRecord> {
        self.control_panels.values().find(|panel| {
            panel.cluster_arn == cluster_arn
                && panel.name == name
                && except_arn.is_none_or(|arn| panel.arn != arn)
        })
    }
```

3. `src/state.rs:881-892` (`routing_control_named`):
```
    ) -> Option<&RoutingControlRecord> {
        self.routing_controls.values().find(|rc| {
            rc.control_panel_arn == control_panel_arn
                && rc.name == name
                && except_arn.is_none_or(|arn| rc.arn != arn)
        })
    }
```

The crate's own docs confirm the three state ONE rule, in near-identical wording. `src/state.rs:812-815`: "A rule's name identifies it within its control panel, so this is what the create and the update both ask before taking a name; the record is answered rather than a yes/no because the refusal names the colliding rule's own id." `src/state.rs:832-835`: "A control panel's name identifies it within its cluster, so this is what the create and the rename both ask before taking a name; the record is answered rather than a yes/no because the refusal names the colliding panel's own id." `src/state.rs:877-880`: "A routing control's name identifies it within its control panel, so this is what the create and the update both ask before taking a name; the record is answered rather than a yes/no because the refusal names the colliding control's own id."

All six call sites build the SAME refusal from the result, through the single shared sentence helper `crate::state::already_exists_message` (`src/state.rs:1570-1575`):
- `src/ops/create_control_panel.rs:259-272` - `guard.control_panel_named(&input.cluster_arn, &input.control_panel_name, None)`
- `src/ops/update_control_panel.rs:202-217` - `guard.control_panel_named(&cluster_arn, &input.control_panel_name, Some(&input.control_panel_arn))`
- `src/ops/create_routing_control.rs:302-315` - `guard.routing_control_named(&panel_arn, &input.routing_control_name, None)`
- `src/ops/update_routing_control.rs:222-237` - `guard.routing_control_named(&panel_arn, &input.routing_control_name, Some(&input.routing_control_arn))`
- `src/ops/create_safety_rule.rs:351-357` - `guard.safety_rule_named(&panel_arn, &name, None)`
- `src/ops/update_safety_rule.rs:255-266` - `guard.safety_rule_named(&panel_arn, &name, Some(&safety_rule_arn))`

Existing tests that cover all three copies and pin the responses the refactor must leave unchanged:
- `tests/all/duplicate_name_message.rs` - the shared "already exists" sentence across the kinds
- `tests/all/update_control_panel.rs` - rename onto a taken name, and the no-op rename onto the panel's own name (the `except_arn` arm)
- `tests/all/update_routing_control.rs:5-17` - "a name another routing control of the same control panel already holds is refused on the request's input" and "the no-op rename onto the name the control already carries"
- `tests/all/safety_rules.rs` - the safety-rule create/update name rules

## Steps to Reproduce

1. Open `services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs` and read `safety_rule_named` (lines 816-827), `control_panel_named` (lines 836-847) and `routing_control_named` (lines 881-892) side by side: the three bodies are the same three-clause predicate over three different maps.
2. Confirm the six call sites all feed the result into the one shared sentence `crate::state::already_exists_message`: grep for `_named(` under `src/ops/`.
3. Observe the drift risk: editing the name comparison or the `except_arn` self-exclusion in one of the three leaves the other two kinds behaving differently, with no compiler or test signal tying them together.
4. The fix is a pure de-duplication inside `src/state.rs` - no handler, response body or existing test changes.
