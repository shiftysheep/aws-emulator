Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 77a00bda72cb74b298b8dd2ffc5199b93b7be913

# The "three input rules the MODEL cannot express" census in CreateNotificationRule's header omits two the same handler applies, and validation.rs states a third, differently incomplete census

_Filed: 2026-12-27T02:28:56Z_
_Operation: CreateNotificationRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `77a00bda72cb74b298b8dd2ffc5199b93b7be913`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's design rests on an explicit split: the framework's constraint walk applies every modelled trait, and a handler states "only the rules the MODEL cannot express". Both places that enumerate which rules those are for this service are wrong, and they disagree with each other.

1. `create_notification_rule.rs` opens by counting them: "Three input rules the MODEL cannot express are applied here, before anything is inserted", and names `Resource`'s supported resource type, `EventTypeIds`' catalog membership and `Targets`' published target type. The same handler body, before anything is inserted, applies two MORE rules the model cannot express:
   * `st::rule_targets_from` (line 247) refuses a `Target` that does not carry BOTH of its members with `ConfigurationException` (`st::incomplete_target` => "Target.{member} is required for every target"). The model marks NEITHER `Target$TargetAddress` nor `Target$TargetType` `@required` (`smithy_query(query="shape",shape="Target")`), so this is exactly a rule the model cannot express.
   * `st::rule_tags_from` (line 255) applies the per-rule tag COUNT bound (`MAX_TAGS_PER_RULE`) and the reserved-tag-key rule (`RESERVED_TAG_KEY_PREFIX`). `Tags` carries no modelled length, as state.rs itself says.
   The handler's own inline comment at lines 248-254 describes that second rule as applied here ("That bound and the reserved-key rule are both applied by the one shared helper"), so the file contradicts its own header count within forty lines.

2. `src/service/validation.rs` states the same census for the WHOLE service and enumerates a different, also incomplete, set: "a handler states only the rules the MODEL cannot express \u2014 which resource types this service supports, which event types it publishes, how many `Filters` entries one request may carry". That one omits the published target-type rule (which `CreateNotificationRule`, `UpdateNotificationRule` and `Subscribe` all apply), the target-completeness rule and both tag rules \u2014 while naming the `Filters` bound that the create path does not apply at all.

No response changes, but the census is the thing a reader checks a handler against: a crate that re-derives "which unmodelled rules exist" from a header that names three of five is how the next path skips one (the fixed UntagResource reserved-tag-key gap, 20261129T221241Z, is that failure mode already realised once).

## Evidence

The header's count \u2014 `src/ops/create_notification_rule.rs:14-20`:
```
//! Three input rules the MODEL cannot express are applied here, before anything is
//! inserted: `Resource` must name a resource of a type this service supports, every
//! `EventTypeIds` entry must be an event type the service publishes, and every `Targets`
//! entry must carry a target type the service publishes (see
//! [`crate::state::SUPPORTED_RESOURCE_SERVICES`],
//! [`crate::state::event_type_ids_violation`] and
//! [`crate::state::target_types_violation`]).
```

The fourth and fifth such rules, in the same handler body before the insert \u2014 `src/ops/create_notification_rule.rs:247-255`:
```
        let targets = st::rule_targets_from(&input.targets).map_err(misconfigured)?;
        // A rule holds a bounded number of tags, for the same reason the store holds a
        // bounded number of rules: tagging is caller-driven growth of a stored resource.
        // That bound and the reserved-key rule are both applied by the one shared helper,
        // in the one order every tag-supplying path applies them \u2014 the count bound is a
        // property of the request as a whole, so it is refused before any of the map's
        // keys is looked at \u2014 and each condition is worded in the error class it belongs
        // to.
        let tags = st::rule_tags_from(input.tags.as_ref()).map_err(refused_tags)?;
```
(the insert itself is `src/ops/create_notification_rule.rs:371`, `store.rules.insert(arn.clone(), rule);`)

That the target-completeness rule is unmodelled \u2014 `src/state.rs:1209-1211`:
```
pub fn incomplete_target(member: &str) -> String {
    format!("Target.{member} is required for every target")
}
```
against the model, `smithy_query(query="shape",shape="Target")`: `"members": {"TargetType": {"target": "TargetType", "pattern": "^[A-Za-z]+$"}, "TargetAddress": {"target": "TargetAddress", "length": {"min": 1, "max": 320}, "sensitive": true}}` \u2014 neither member carries `required`.

That the tag rules are unmodelled \u2014 `src/state.rs:1181-1188`: "`Tags` carries no modelled length, and tagging is the one path by which a caller can grow a stored rule without creating another resource, so this service caps it" / `pub const MAX_TAGS_PER_RULE: usize = 50;`, and `src/state.rs:1259`: `pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";`.

The second, differently incomplete census \u2014 `src/service/validation.rs:41-45`:
```
//! Because this is the WHOLE wording, no handler re-checks a modelled constraint: the walk
//! refuses a value no enum's value set lists, a value outside a `@length` or a `@pattern`
//! and an absent `@required` member before any handler runs, so a handler states only the
//! rules the MODEL cannot express \u2014 which resource types this service supports, which
//! event types it publishes, how many `Filters` entries one request may carry.
```
It omits the published target-type rule the create path applies three lines above the ones it does name \u2014 `src/ops/create_notification_rule.rs:244-246`:
```
        if let Some(reason) = st::target_types_violation(&input.targets) {
            return Err(invalid(reason));
        }
```
and which `src/state.rs:722-733` declares (`SUPPORTED_TARGET_TYPES`, "The service \u2014 not the model \u2014 restricts the type").

Test coverage: the unmodelled rules the header omits ARE exercised \u2014 `tests/all/tag_resource.rs:698` drives the tag-key rules "through all three paths that take tag keys from a caller \u2014 the create path, \u2026", and `tests/all/error_message_rules.rs:315` covers the incomplete-target refusal across "which of the three operations that store a target carried it". So the behaviour is pinned; only the two censuses that are supposed to enumerate it are wrong.

## Steps to Reproduce

1. Read `src/ops/create_notification_rule.rs:14-20`: the header states "Three input rules the MODEL cannot express are applied here, before anything is inserted" and lists exactly three.
2. Read the same file's handler body at lines 247 and 255: `st::rule_targets_from(&input.targets)` and `st::rule_tags_from(input.tags.as_ref())` both run before `store.rules.insert(...)` at line 371, and both refuse requests on rules the model does not carry.
3. Confirm those rules are unmodelled: `smithy_query(query="shape",shape="Target")` shows neither `TargetAddress` nor `TargetType` is `required` (so `state::incomplete_target`, state.rs:1209, is the service's rule), and `src/state.rs:1181-1188` states `Tags` carries no modelled length (so `MAX_TAGS_PER_RULE` and `RESERVED_TAG_KEY_PREFIX` are the service's).
4. Read the handler's own comment at lines 248-254, which describes the tag count bound and the reserved-key rule as applied in this handler \u2014 contradicting the header's count of three in the same file.
5. Read `src/service/validation.rs:41-45`: the service-wide census of the same category names resource types, event types and the `Filters` count, omitting the published target-type rule applied at `src/ops/create_notification_rule.rs:244-246` (and in `update_notification_rule.rs:205` and `subscribe.rs:194`), the target-completeness rule and both tag rules \u2014 so the two censuses neither agree with each other nor with the code.
