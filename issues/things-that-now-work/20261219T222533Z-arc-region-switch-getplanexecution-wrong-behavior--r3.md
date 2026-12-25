Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: a7cbd070a13d83908171e03a8a124fb58a78c48b

# GetPlanExecution reports the plan as it now stands beside the pinned execution version, so one response carries two disagreeing plan versions

_Filed: 2026-12-19T22:25:33Z_
_Operation: GetPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a7cbd070a13d83908171e03a8a124fb58a78c48b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetPlanExecution` projects `version` from the version the execution was PINNED to when it started (`StoredExecution::plan_version`), but projects the `plan` member by re-reading the live record out of the store (`StoredPlan::as_plan`, which overwrites `Plan$version` with the record's CURRENT revision). After any `UpdatePlan` between the start of an execution and a read of it, the SAME response therefore carries two different values for a quantity the model documents identically on both members — `GetPlanExecutionResponse$version` is "The version for the plan." and `Plan$version` is "The version for the plan." — and the workflow/configuration reported under `plan` is not the configuration the execution actually ran.

This also contradicts the crate's own stated rule for an execution: the start handler pins the version and snapshots the steps precisely so a later write of the plan cannot change what a reader is told about that run, yet the `plan` member of the very operation that reports the run is read live.

Symptoms of the same defect: (a) `version` and `plan.version` disagree; (b) `plan.workflows`, `plan.executionRole`, `plan.associatedAlarms` etc. reported for a finished execution are the post-update ones, while `stepStates` are the pre-update ones captured at start, so a caller correlating a step name against `plan.workflows` can find no such step.

## Evidence

Smithy (both members documented identically):
- `smithy_query(query="doc", shape="GetPlanExecutionResponse", member="version")` -> "<p>The version for the plan.</p>"
- `smithy_query(query="doc", shape="Plan", member="version")` -> "<p>The version for the plan.</p>"

The crate's stated rule, services/.../src/ops/start_plan_execution.rs:329-332:
```
// The version that is latest right now, which is the version `latestVersion`
// asks for: pinned onto the record below, so a later write of the plan does not
// change which version this execution ran.
let plan_version = plan.version();
```
and start_plan_execution.rs:437-439: "`planned_steps` is what the clock needs to decide each transition, captured now so a later edit of the plan cannot change what this execution does."

The code that breaks it, services/.../src/ops/get_plan_execution.rs:235 and 246-249:
```
version: Some(execution.plan_version.clone()),
...
plan: store
    .plans
    .get(&input.plan_arn)
    .map(crate::state::StoredPlan::as_plan),
```
where services/.../src/state.rs:749-753 makes `as_plan` stamp the CURRENT revision:
```
pub fn as_plan(&self) -> Plan {
    let mut plan = self.plan.clone();
    plan.version = Some(self.version());
    plan
}
```

Test coverage proving the two sides diverge: services/.../tests/all/start_plan_execution_latest_version.rs:263-275 asserts `updated["plan"]["version"] == "2"` after `UpdatePlan` and then `execution["version"] == "1"` for the earlier execution — in that same `GetPlanExecution` body `plan.version` is "2". No test asserts anything about `execution["plan"]`, so nothing pins the current behaviour.

## Steps to Reproduce

1. CreatePlan with one `activate` workflow (plan version becomes "1").
2. StartPlanExecution against it; note `planVersion` == "1".
3. UpdatePlan the same plan (plan version becomes "2").
4. GetPlanExecution for the execution started in step 2.
5. Observe the response carries `version` == "1" while `plan.version` == "2", and `plan.workflows` is the post-update configuration rather than the one the execution's `stepStates` were built from.
