Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 5ab73dd7067c518540d29c6896de8374257ea041

# An update of a MultiAvailabilityZone policy accepts and stores the whole custom-policy configuration (Schedules, TargetTags, Parameters, EventSource, Actions) that the crate says such a policy is built from none of

_Filed: 2026-12-17T11:44:11Z_
_Operation: UpdateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `5ab73dd7067c518540d29c6896de8374257ea041`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`custom_policy_only_violation` is the crate's rule that a `PolicyDetails` member documented for a CUSTOM policy only may be stated only for a custom policy. Its gate is `if !default_policy { return None; }`, i.e. it fires for a DEFAULT policy and for nothing else — so a policy carrying the MultiAvailabilityZone class, which this crate treats as a kind of its own (neither default nor plain custom), passes it unchecked.

The consequence is on `UpdateLifecyclePolicy` only, because `CreateLifecyclePolicy` refuses the `PolicyDetails` structure outright for a policy of that class (`policy_details_structure_violation`). A PATCH of a MultiAvailabilityZone policy carrying `PolicyDetails: {"ResourceTypes": ["VOLUME"], "TargetTags": [...], "Schedules": [...], "Parameters": {...}}` passes every other gate in the handler:

* `DefaultPolicyOnlyRequest::violation` — none of those members is in the `[Default policies only]` set;
* `MultiAvailabilityZoneOnlyRequest::violation` — only about `CrossRegionCopyConfiguration`;
* `custom_policy_only_violation(policy.default_policy = false, ..)` — returns `None`, the gap;
* `immutable_configuration_violation` — the replacement restates the VOLUME the class fixes and (via `carry_over_policy_type`) the policy's own `EBS_SNAPSHOT_MANAGEMENT`, so nothing is being "changed";
* `omitted_configuration_members(details, PolicyKind::Custom { multi_availability_zone: true })` — returns an empty list;
* `target_resource_type_violation` / `policy_type_violation` — `Schedules`, `TargetTags`, `Parameters`, `ResourceTypes` are all admitted for a VOLUME-targeting snapshot policy.

The replacement is then stored (`policy.policy_details = Some(details)`), so `GetLifecyclePolicy` reports a MultiAvailabilityZone policy carrying a complete custom snapshot-policy configuration, and `GetLifecyclePolicies`' `targetTags` / `tagsToAdd` filters start selecting that policy by `target_tag_filters()` / `tags_to_add_filters()` read out of schedules no request for a policy of that class may state. That contradicts the crate's own two statements that a policy of this class is built from NO member of the structure, and it lets an update produce a stored record that no create could ever have produced.

## Evidence

The gate, in the handler under its own comment — `services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:311-321`:
```
        // And that rule read the other way: the members a CUSTOM policy alone is
        // configured from may be stated only for a custom policy, so an update
        // addressing a DEFAULT policy may state none of them inside its
        // replacement configuration.
...
        if let Some(refusal) = crate::state::custom_policy_only_violation(
            policy.default_policy,
            input.policy_details.as_ref(),
        ) {
```

The rule it calls, which asks only whether the policy is a DEFAULT one — `src/state.rs:2763-2772`:
```
pub fn custom_policy_only_violation(
    default_policy: bool,
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    if !default_policy {
        return None;
    }
```
with its own doc at `src/state.rs:2747-2752`: "a configuration member the documentation gives to one kind of policy is accepted only by a request for a policy of that kind".

The sibling rule in the SAME handler that states a MultiAvailabilityZone policy is built from none of those members — `src/state.rs:3064-3070`:
```
        // The members a CUSTOM policy is built from are documented for a custom
        // policy alone ("[Custom snapshot policies only]", "[Custom snapshot and
        // AMI policies only]"), so none of them is required of a policy of that
        // class.
        PolicyKind::Custom {
            multi_availability_zone: true,
        } => return Vec::new(),
```

The read projection, which says such a record holds no structure at all — `src/state.rs:1195-1199`:
```
                // A MultiAvailabilityZone policy states its parameters in the
                // request body, and `CreateLifecyclePolicyRequest$PolicyDetails`
                // rules the structure out for it, so the record may hold none at
                // all.
```

The create path that makes this unreachable at create time — `src/ops/create_lifecycle_policy.rs:250-257`:
```
        if let Some(refusal) = crate::state::policy_details_structure_violation(
            multi_availability_zone,
            input.policy_details.as_ref(),
        ) {
```

The crate names the class a kind of its own, distinct from "custom" — `src/state.rs:698-708` (`PolicyKind::kind_name`): `PolicyKind::Custom { multi_availability_zone: true } => MULTI_AVAILABILITY_ZONE_POLICY_KIND` against `.. { multi_availability_zone: false } => CUSTOM_POLICY_KIND`; and the model places it outside "custom" too — `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or MultiAvailabilityZone policy. / `STANDARD` To create a custom policy."

Test coverage: `tests/all/custom_policy_only_parameters.rs:6-15` pins this rule for DEFAULT policies alone ("a request creating or updating a DEFAULT policy that states a member a custom policy alone is configured from is refused ... while a custom policy states it and reports it back"); no row covers a policy of the MultiAvailabilityZone class. `tests/all/update_replacement_structure_and_body_level_parameters.rs:353` builds the MultiAvailabilityZone subject and its rows at `:227`, `:326` and `:418` only ever patch it with `"PolicyDetails": {}`, so no existing assertion pins the acceptance of a custom configuration for one.

## Steps to Reproduce

1. POST /policies (SigV4-signed for dlm) with a valid ExecutionRoleArn, Description, State and "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY" and NO PolicyDetails (the create refuses the structure for that class); note the PolicyId
2. GET /policies/{PolicyId} and observe Policy.PolicyDetails carries no Schedules and no TargetTags
3. PATCH /policies/{PolicyId} with body {"PolicyDetails": {"TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 7}}]}} — accepted with HTTP 200
4. GET /policies/{PolicyId} again and observe Policy.PolicyDetails now reports Schedules and TargetTags on a MultiAvailabilityZone policy, although src/state.rs:3064-3070 states none of those members belongs to a policy of that class and src/state.rs:1195-1199 states such a record may hold no structure at all
5. GET /policies?targetTags=backup%3Ddaily and observe the MultiAvailabilityZone policy is now selected by a target-tag filter read out of schedules no request for its class may state
