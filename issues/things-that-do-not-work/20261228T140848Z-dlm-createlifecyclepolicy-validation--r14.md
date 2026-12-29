Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 4976481fbc5a89eb53bca3349d78bbd8c24d4e7e

# A pre-script-only parameter is accepted on a post-script-only Script, a documented cross-member rule no check in the crate judges

_Filed: 2026-12-28T14:08:48Z_
_Operation: CreateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `4976481fbc5a89eb53bca3349d78bbd8c24d4e7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Script$ExecuteOperationOnScriptFailure` documents a cross-member rule against the sibling `Script$Stages`: the parameter is supported only when the script set runs a PRE script, and a caller running a post script only must omit it. Nothing in this crate reads either member.

A `CreateLifecyclePolicy` (and the same for `UpdateLifecyclePolicy`, which judges a schedule through the same shared helper) carrying `PolicyDetails.Schedules[0].CreateRule.Scripts[0] = { ExecutionHandler: "AWSEC2-CreateVssSnapshot", Stages: ["POST"], ExecuteOperationOnScriptFailure: true }` is accepted and the combination is stored, so `GetLifecyclePolicy` reports a script configuration the member's own documentation says cannot be stated.

The combination is fully decidable from the request: `StageValues` is the two-member enum `PRE | POST` and `StagesList` is `@length(min: 1, max: 2)`, so "runs a post script only" is exactly `Stages == ["POST"]`; a `Script` that omits `Stages` runs a pre script by the member's documented default ("Default: PRE and POST") and is therefore unaffected.

This is the species of sentence the crate already implements a module per — one configuration member bounded by the sibling member beside it, judged on every schedule before the first write (`creation_destination`, `deprecate_magnitude`, `archive_creation_frequency`, `archive_tier_magnitude`) — and `schedule_rule_violation`'s own documentation enumerates which cross-member rules of a schedule it judges and names, one by one, the only ones judged elsewhere. This one is in neither list and is judged nowhere.

## Evidence

The modelled sentence — `smithy_query(query="doc", shape="Script", member="ExecuteOperationOnScriptFailure")`:
```
This parameter is supported only if you run a pre script. If you run a post 
			script only, omit this parameter.

Default: true
```
and the sibling member it is keyed on — `smithy_query(query="shape", shape="StagesList,StageValues")`:
```
"StagesList": { "length": {"min": 1, "max": 2}, "member": {"target": "StageValues"} }
"StageValues": { "values": ["PRE", "POST"] }
```
with `Script$Stages`'s own default (`smithy_query(query="shape", shape="Script")`): `"If you are automating VSS Backups, omit this parameter." / "Default: PRE and POST"`.

Neither member is read anywhere but in the generated type. `grep -n 'execute_operation_on_script_failure|ExecuteOperationOnScriptFailure|Stages|stages'` over `services/service-com-amazonaws-dlm-dlm-20180112/src` returns exactly two hits, both field declarations — `services/service-com-amazonaws-dlm-dlm-20180112/src/ops/types/shared_types.rs:70-79`:
```
#[smithy_macros::smithy(shape = "com.amazonaws.dlm#Script")]
#[derive(Debug, Clone, Default)]
pub struct Script {
    pub stages: Option<Vec<String>>,
    pub execution_handler_service: Option<String>,
    pub execution_handler: String,
    pub execute_operation_on_script_failure: Option<bool>,
    pub execution_timeout: Option<i32>,
    pub maximum_retry_count: Option<i32>,
}
```

The crate's own enumeration of what a schedule is judged for — `services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:3488-3508` composes exactly ten checks and none of them descends into a `Script`:
```
pub fn schedule_rule_violation(details: Option<&PolicyDetails>) -> Option<InvalidRequestException> {
            create_rule_violation(&label, &path, schedule.create_rule.as_ref())
                .or_else(|| cron_schedule_interval_violation(&label, schedule))
                .or_else(|| retain_rule_violation(&label, &path, schedule))
                .or_else(|| fast_restore_rule_violation(&label, &path, schedule))
                .or_else(|| deprecate_rule_violation(&label, &path, schedule))
                .or_else(|| deprecate_magnitude_violation(&label, schedule))
                .or_else(|| archive_tier_violation(&label, &path, schedule))
                .or_else(|| archive_creation_frequency_violation(&label, schedule))
                .or_else(|| archive_tier_magnitude_violation(&label, schedule))
                .or_else(|| variable_tag_value_violation(&label, schedule))
```
and its doc claims that enumeration is complete, naming the only exceptions and where each lives — `src/state.rs:3473-3487`:
```
/// One more documented magnitude is NOT judged here either: the ceiling
/// `RetainRule$Interval`, ... so it is judged over the whole
/// configuration, in [`retention_period_ceiling_violation`] ...
/// One documented cross-member rule of a schedule is NOT judged here: whether
/// the destination its `CreateRule` creates snapshots in admits the
/// `CrossRegionCopyRules` beside it. ... see
/// [`cross_region_copy_location_violation`], which both write paths run there.
```

The crate does already reach `CreateRule$Scripts` — it is an entry of both admission tables — but only to ask whether the member is stated at all, never what it holds. `src/state/configuration_members.rs:360-364`:
```
/// Whether the configuration states `Scripts` on a schedule's creation rule,
/// which is the structure that declares the member.
pub(super) fn scripts_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_create_rules(|create_rule| create_rule.scripts.is_some())
}
```

Sibling sentences of exactly this shape ARE each implemented, one module per sentence, e.g. `src/state/archive_creation_frequency.rs:88-98`:
```
pub fn archive_creation_frequency_violation(
    label: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    schedule.archive_rule.as_ref()?;
    let rule = schedule.create_rule.as_ref()?;
```

Test coverage: `tests/all/schedule_rule_forms.rs` and `tests/all/policy_configuration_validation.rs` pin the schedule-rule refusals; `tests/all/custom_policy_only_parameters.rs` and `tests/all/multi_availability_zone_target_admission.rs` pin that `CreateRule.Scripts` is admitted only for an instance-targeting custom snapshot policy. No test states `Stages` or `ExecuteOperationOnScriptFailure`, so nothing pins the accepted combination.

## Steps to Reproduce

1. POST /policies (SigV4-signed for dlm) with a custom snapshot policy that targets instances: ExecutionRoleArn, Description, State=ENABLED, and PolicyDetails = { PolicyType: "EBS_SNAPSHOT_MANAGEMENT", ResourceTypes: ["INSTANCE"], TargetTags: [{Key: "backup", Value: "daily"}], Schedules: [{ Name: "s1", CreateRule: { Interval: 12, IntervalUnit: "HOURS", Scripts: [{ ExecutionHandler: "AWSEC2-CreateVssSnapshot", Stages: ["POST"], ExecuteOperationOnScriptFailure: true }] }, RetainRule: { Count: 2 } }] }
2. Observe HTTP 200 and a minted PolicyId — the request stated ExecuteOperationOnScriptFailure for a script set that runs a post script only, which Script$ExecuteOperationOnScriptFailure documents as "omit this parameter"
3. GET /policies/{PolicyId} and observe PolicyDetails.Schedules[0].CreateRule.Scripts[0] reports Stages ["POST"] beside ExecuteOperationOnScriptFailure true — a stored configuration whose own member documentation rules the pair out
4. Compare with any sibling sentence of the same shape, e.g. the same schedule carrying an ArchiveRule at a sub-28-day creation frequency, which src/state/archive_creation_frequency.rs refuses with InvalidRequestException before the first write
