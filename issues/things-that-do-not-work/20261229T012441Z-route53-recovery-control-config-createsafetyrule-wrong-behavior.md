Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 77963a982db5658190dae7f6a2cb4779b86b38db

# CreateSafetyRule stores WaitPeriodMs 0 for a request that does not specify it, not the documented 5000 ms default

_Filed: 2026-12-29T01:24:41Z_
_Operation: CreateSafetyRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `77963a982db5658190dae7f6a2cb4779b86b38db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`NewAssertionRule$WaitPeriodMs` and `NewGatingRule$WaitPeriodMs` are documented with their own default: "The wait period is 5000 ms by default, but you can choose a custom value." Both members are modelled `@required` together with `@clientOptional` — Smithy's statement that a client legally omits them — and this crate generates them as non-optional `pub wait_period_ms: i32`, so a create that does not specify a wait period reaches the handler with `0`. `__integer` carries no `@range`, so nothing refuses the value and the handler stores it verbatim in `SafetyRuleRecord { .., wait_period_ms, .. }`.

The result is a stored safety rule whose evaluation period is 0 ms — no wait at all, the opposite of the flapping protection the member exists for — where the model documents an unspecified wait period as 5000 ms. Every later read (`DescribeSafetyRule`, `ListSafetyRules`) projects that 0. No comment, constant or test in this crate justifies the divergence: the only place the crate mentions the figure is a test that sends it explicitly and calls 5000 "the wait period AWS documents as the default".

## Evidence

Smithy, `smithy_query(query="doc",shape="NewAssertionRule",member="WaitPeriodMs")`: "An evaluation period, in milliseconds (ms), during which any request against the target routing controls will fail. This helps prevent \"flapping\" of state. The wait period is 5000 ms by default, but you can choose a custom value." — and the member itself: `"WaitPeriodMs": {"target": "__integer", "clientOptional": true, "required": true}` (no `@range`). `NewGatingRule$WaitPeriodMs` carries the same sentence.

This crate's input type — services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/ops/types/create_safety_rule_types.rs:25-30:
```
pub struct NewAssertionRule {
    pub asserted_controls: Vec<String>,
    pub control_panel_arn: String,
    pub name: String,
    pub rule_config: RuleConfig,
    pub wait_period_ms: i32,
}
```

The handler takes the member straight off the carrier and stores it unchanged — services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/ops/create_safety_rule.rs:267-277 (`(Some(rule), None) => (rule.control_panel_arn, rule.name, rule.wait_period_ms, ..)`) and :430-444:
```
        guard.safety_rules.insert(
            safety_rule_arn.clone(),
            crate::state::SafetyRuleRecord {
                ...
                wait_period_ms,
```
The handler applies a default for the one other member whose default it honours (`create_cluster.rs:196-201`, `NetworkType` -> `DEFAULT_NETWORK_TYPE`), so nothing about this create's shape prevents it; there is no `DEFAULT_WAIT_PERIOD_MS` anywhere in the crate (`grep` finds the figure only in tests).

What `@required` + `@clientOptional` means in this tree: services/service-com-amazonaws-ec2-amazonec2/src/ops/create_traffic_mirror_filter_rule.rs:89 — "absent instead: a `clientOptional` integer the request left out reaches a handler as zero."

Test coverage: tests/all/safety_rules.rs:175-186 calls 5000 "the wait period AWS documents as the default (`smithy_query(query=\"doc\",shape=\"NewAssertionRule\",member=\"WaitPeriodMs\"`)" but every row still SENDS `"WaitPeriodMs": case.wait_period_ms` (lines 209, 221), so the unspecified case is untested.

## Steps to Reproduce

1. Create a cluster, a control panel and a routing control in it.
2. `POST /safetyrule` with `{"AssertionRule": {"AssertedControls": ["<rc arn>"], "ControlPanelArn": "<panel arn>", "Name": "no-wait", "RuleConfig": {"Inverted": false, "Threshold": 1, "Type": "ATLEAST"}}}` — `WaitPeriodMs` not specified.
3. Expected per the member's documentation ("The wait period is 5000 ms by default"): the created rule carries `WaitPeriodMs: 5000`. Actual: the response and a following `DescribeSafetyRule` report `WaitPeriodMs: 0`.
4. Repeat with `GatingRule` (same sentence on `NewGatingRule$WaitPeriodMs`) for the same result.
