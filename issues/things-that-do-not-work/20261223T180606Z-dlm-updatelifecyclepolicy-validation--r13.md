Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 3a9b23488fa74a1ff3bc2c3bdd1325ca61cbb014

# A schedule's VariableTags values are never judged against the two formats the member documents, although the crate enforces exactly that kind of sentence for the sibling CreateRule.Interval

_Filed: 2026-12-23T18:06:06Z_
_Operation: UpdateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `3a9b23488fa74a1ff3bc2c3bdd1325ca61cbb014`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Schedule$VariableTags` documents BOTH a restriction on which policies may state the member AND an enumeration of the values it admits: "Values must be in one of the two following formats: $(instance-id) or $(timestamp)". The crate implements only the first half (the `[... target instances only]` admission table) and never looks at the values at all: `variable_tags_stated` asks `schedule.variable_tags.is_some()` and nothing else, and `schedule_rule_violation` — the one place the per-schedule nested rules are composed, which both write paths call — lists no rule for it. So an accepted `PolicyDetails` whose schedule carries `VariableTags: [{"Key":"tracker","Value":"anything"}]` is stored and read back verbatim, even though the member admits exactly two values.

This is the same shape of sentence the crate already enforces one member away, in the same `CreateRule`/`Schedule` tree: `CreateRule$Interval`'s "The supported values are 1, 2, 3, 4, 6, 8, 12, and 24" is a model-inexpressible value set, and the crate holds every write to it through `SUPPORTED_CREATE_RULE_INTERVALS` / `schedule_with_unsupported_create_interval`, called from both write handlers right beside `schedule_rule_violation`. The model cannot express the VariableTags set either — `Tag$Value` targets `String` with `@pattern ^[\p{all}]*$` and `@length 0..500`, which admits any text — so the boundary walk cannot refuse it and only a handler rule can.

The same helper is shared by `CreateLifecyclePolicy` (`src/ops/create_lifecycle_policy.rs:300-306`), so a create carrying the same schedule is accepted too; this is one gap in the shared rule, filed once.

## Evidence

Smithy, the sentence that states the admitted values — smithy_query(query="shape", shape="Schedule"), member `VariableTags`: "<b>[AMI policies and snapshot policies that target instances only]</b> A collection of key/value pairs with values determined dynamically when the policy is executed. Keys may be any valid Amazon EC2 tag key. Values must be in one of the two following formats: <code>$(instance-id)</code> or <code>$(timestamp)</code>. Variable tags are only valid for EBS Snapshot Management – Instance policies."

Smithy, why no trait can carry it — smithy_query(query="shape", shape="Tag"): "Value": {"target": "String", "length": {"min": 0, "max": 500}, "pattern": "^[\\p{all}]*$"} — any text is admitted by the walk.

The crate reads the member for its ADMISSION only, never for its value — services/service-com-amazonaws-dlm-dlm-20180112/src/state/configuration_members.rs:290-292:
```
pub(super) fn variable_tags_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_schedules(|schedule| schedule.variable_tags.is_some())
}
```
wired as the one entry for it — src/state/target_resource_type.rs:148-153:
```
    RestrictedMember {
        name: "VariableTags",
        admitted: INSTANCES_ONLY,
        container: None,
        stated: variable_tags_stated,
    },
```
and the module doc that quotes only the admission half — src/state/target_resource_type.rs:43-46: "* `Schedule$VariableTags` — \"[AMI policies and snapshot policies that target instances only] ... Variable tags are only valid for EBS Snapshot Management – Instance policies\", so the policies that take it target instances;".

The composition point that would hold the missing rule names every nested schedule rule it judges and not this one — src/state.rs:3470-3489 (`schedule_rule_violation`): `create_rule_violation(...).or_else(cron_schedule_interval_violation).or_else(retain_rule_violation).or_else(fast_restore_rule_violation).or_else(deprecate_rule_violation).or_else(deprecate_magnitude_violation).or_else(archive_tier_violation).or_else(archive_creation_frequency_violation).or_else(archive_tier_magnitude_violation)` — called from src/ops/update_lifecycle_policy.rs:207-213.

The SIBLING value-set sentence the crate does enforce, in the same shape tree — src/state.rs:460: `pub const SUPPORTED_CREATE_RULE_INTERVALS: [i32; 8] = [1, 2, 3, 4, 6, 8, 12, 24];`, judged by `schedule_with_unsupported_create_interval` (src/state.rs:3173) and called by this very handler at src/ops/update_lifecycle_policy.rs:233-242 with the comment "the documented domain of a custom schedule's creation interval: `CreateRule$Interval`'s supported value set".

Test coverage: the crate's own suite QUOTES the unenforced half and exercises only legal values — tests/all/policy_configuration_validation.rs:1132-1135: "`VariableTags` opens \"[AMI policies and snapshot policies that target instances only]\" and its values \"must be in one of the two following formats: `$(instance-id)` or `$(timestamp)`\"", with every row using `"Value": "$(instance-id)"` (line 1151) or `"Value": "$(timestamp)"` (line 1162); same in tests/all/member_admission_refusal_names.rs:336,360 and tests/all/multi_availability_zone_target_admission.rs:442,453. No test states a reason for accepting a value outside the two formats, and no comment in src/ admits the gap.

## Steps to Reproduce

1. Start the emulator with this service mounted and sign every call for us-east-1.
2. POST /policies with {"ExecutionRoleArn": "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole", "Description": "variable tag subject", "State": "ENABLED", "PolicyDetails": {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["INSTANCE"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 7}}]}} and note the PolicyId.
3. PATCH /policies/{PolicyId} with the same PolicyDetails plus "VariableTags": [{"Key": "tracker", "Value": "not-a-variable"}] on the schedule — observe HTTP 200, the update is accepted.
4. GET /policies/{PolicyId} and read /Policy/PolicyDetails/Schedules/0/VariableTags — it reports {"Key": "tracker", "Value": "not-a-variable"}, a value Schedule$VariableTags documents as outside the two admitted formats.
5. Contrast with the sibling value set the crate does enforce: PATCH the same policy with "CreateRule": {"Interval": 5, "IntervalUnit": "HOURS"} — 5 is outside "1, 2, 3, 4, 6, 8, 12, and 24" and the request is refused with InvalidRequestException (HTTP 400) by schedule_with_unsupported_create_interval.
6. Repeat step 3 as a POST /policies create — the same schedule is accepted there too, since both write paths share schedule_rule_violation.
