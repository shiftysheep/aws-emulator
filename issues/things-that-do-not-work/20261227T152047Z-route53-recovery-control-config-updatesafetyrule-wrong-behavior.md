Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: acde3ee3f3a2984b24b44af0dcb6062f319a8618

# UpdateSafetyRule cannot leave an unspecified item unchanged — both Name and WaitPeriodMs are mandatory and always overwritten

_Filed: 2026-12-27T15:20:47Z_
_Operation: UpdateSafetyRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `acde3ee3f3a2984b24b44af0dcb6062f319a8618`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AssertionRuleUpdate` and `GatingRuleUpdate` are documented by the model as PARTIAL updates: "You can update the name or the evaluation period (wait period). If you don't specify one of the items to update, the item is unchanged." Both carriers model `Name` and `WaitPeriodMs` as `required` together with `clientOptional: true` — Smithy's statement that a client legally omits them — so a request that updates only the name, or only the wait period, is a request the model admits.

The emulator cannot express that at all. The generated carriers hold `name: String` and `wait_period_ms: i32` (not `Option<..>`), so there is no "unspecified" state for a member to be in, and the handler destructures both out of whichever carrier arrived and writes BOTH unconditionally into the stored record (`record.set_name_and_wait_period(name, wait_period_ms)`), which assigns `self.name` and `self.wait_period_ms` together. An update carrying `SafetyRuleArn` + `Name` and no `WaitPeriodMs` therefore has no path through this handler that leaves the wait period as it was: the generated reader stops at the unfilled slot and the request is refused before `handle` runs (`services/common/src/unstated_members.rs:14-17`), so a caller doing exactly what the shape's documentation describes is answered with a 400 instead of a rule whose other item is unchanged.

This is not a shape the crate has no mechanism for: `src/ops/types/shared_types.rs:82-116` already hand-writes four of this service's structures' schemas and codecs precisely where the derive cannot express what the wire needs, so the same seam can make these two members optional and let the handler apply only the items the request stated.

## Evidence

Smithy (smithy_query query="shape" shape="AssertionRuleUpdate,GatingRuleUpdate"), the sentence that itself states the behaviour:
- `AssertionRuleUpdate` doc: "An update to an assertion rule. You can update the name or the evaluation period (wait period). **If you don't specify one of the items to update, the item is unchanged.**"
- `GatingRuleUpdate` doc: "Update to a gating rule. You can update the name or the evaluation period (wait period). **If you don't specify one of the items to update, the item is unchanged.**"
- Both members carry `"Name": {"clientOptional": true, "required": true, ...}` and `"WaitPeriodMs": {"clientOptional": true, "required": true, ...}`.

Repo, the opposite:
- `services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/ops/types/update_safety_rule_types.rs:21-35`:
  ```
  pub struct AssertionRuleUpdate {
      pub name: String,
      pub safety_rule_arn: String,
      pub wait_period_ms: i32,
  }
  ```
  (and the identical `GatingRuleUpdate`) — no member can be absent.
- `.../src/ops/update_safety_rule.rs:173-186` destructures `(update.safety_rule_arn, update.name, update.wait_period_ms, ..)` out of whichever carrier arrived, and `.../src/ops/update_safety_rule.rs:272-275`:
  ```
  // The name and the wait period are the only two things an update changes; a
  // request naming the ones the rule already carries changes nothing, ...
  record.set_name_and_wait_period(name, wait_period_ms);
  ```
- `.../src/state.rs:581-588` writes both halves together:
  ```
  pub fn set_name_and_wait_period(&mut self, name: String, wait_period_ms: i32) {
      if self.name == name && self.wait_period_ms == wait_period_ms { return; }
      self.name = name;
      self.wait_period_ms = wait_period_ms;
  ```
- Why an omitted member never even reaches the handler: `services/common/src/unstated_members.rs:14-17` — "a `@required` member the request omits is raised by the generated `DeserializableStruct::deserialize`, which assembles its fields in declaration order and returns `SerdeError::MissingMember` at the first slot nothing filled."

Test coverage: `.../tests/all/safety_rules.rs:808-859` is the only suite that drives `UpdateSafetyRule`, and every row sends BOTH members (`{"Name": name, "SafetyRuleArn": arn, "WaitPeriodMs": wait_period_ms}`); the suite header (`safety_rules.rs:24-28`) states only that "an update changes the name and the wait period of the rule it addresses and nothing else". No row omits an item, so nothing in the crate pins the documented partial-update case with a reason.

## Steps to Reproduce

1. Create an assertion rule: POST /safetyrule with {"AssertionRule": {"AssertedControls": [<control arn>], "ControlPanelArn": <panel arn>, "Name": "rule-a", "RuleConfig": {"Inverted": false, "Threshold": 1, "Type": "ATLEAST"}, "WaitPeriodMs": 5000}} and note the returned SafetyRuleArn.
2. Send a name-only update, which `AssertionRuleUpdate`'s documentation admits: PUT /safetyrule with {"AssertionRuleUpdate": {"SafetyRuleArn": <rule arn>, "Name": "rule-b"}}.
3. Expected per the model doc ("If you don't specify one of the items to update, the item is unchanged"): 200, with Name = "rule-b" and WaitPeriodMs still 5000.
4. Actual: the request is refused 400 before the handler runs, because `AssertionRuleUpdate.wait_period_ms` is a non-optional `i32` slot nothing filled; there is no code path in `update_safety_rule.rs` that applies one item and leaves the other as stored.
5. Symmetrically, PUT /safetyrule with {"AssertionRuleUpdate": {"SafetyRuleArn": <rule arn>, "WaitPeriodMs": 10000}} (wait-period-only update) is refused the same way instead of keeping the stored name.
