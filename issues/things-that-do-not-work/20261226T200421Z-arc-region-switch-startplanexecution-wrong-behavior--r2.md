Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: e1e139c7d112159c371afc31b87d1e1b3f3d5e56

# StartPlanExecution selects the workflows an execution runs by action alone, ignoring workflowTargetRegion

_Filed: 2026-12-26T20:04:21Z_
_Operation: StartPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e1e139c7d112159c371afc31b87d1e1b3f3d5e56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When an execution is created, `StartPlanExecution` builds the execution's step list by concatenating the steps of EVERY workflow whose `workflowTargetAction` equals the requested `action`, with no regard to each workflow's `workflowTargetRegion`.

This crate stores that member, validates it against the plan's Region pair on both `CreatePlan` and `UpdatePlan`, and renders it back in `GetPlan` and in the generated execution report — and it states, in the ONE place the crate reads that member's meaning, that `workflowTargetRegion` is "the Region an execution of that workflow shifts traffic to". Yet the one code path that decides which workflows an execution runs never looks at it.

Consequence: a plan that carries two `activate` workflows, one designating each of the plan's two covered Regions (a configuration `CreatePlan` accepts, since `WorkflowList` admits it and `uncovered_plan_region_violation` only requires each designated Region to be one of the plan's two), produces an execution whose `stepStates` is the concatenation of BOTH workflows' steps. An execution started with `targetRegion = us-east-1` therefore runs, and reports as its own, the steps of a workflow whose `workflowTargetRegion` is `us-west-2` — steps the crate's own reading says belong to a switch in the opposite direction. The same steps are then driven by the clock, named in the execution's events, and written into the execution report as part of that run.

## Evidence

Smithy model — `Workflow$workflowTargetRegion`:
  smithy_query(query="shape", shape="Workflow") -> "workflowTargetRegion": {"target": "Region", "pattern": "^[a-z]{2}-[a-z-]+-\\d+$", "doc": "<p>The Amazon Web Services Region that the workflow targets.</p>"}

Smithy model — `StartPlanExecutionRequest$targetRegion` (quoted in the handler's own header, services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/start_plan_execution.rs:106-108):
  "//! * `targetRegion` (String) **required** — The Amazon Web Services Region to target with
   //!   this execution. This is the Region that traffic will be shifted to or from, depending on
   //!   the action."

This crate's own reading of the member — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:504-505:
  "/// * every workflow's `workflowTargetRegion` — \"the Amazon Web Services Region that the
   ///   workflow targets\", the Region an execution of that workflow shifts traffic to."

The only path that selects the workflows an execution runs — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/start_plan_execution.rs:444-450:
  "let steps: Vec<&Step> = workflows
       .iter()
       .filter(|workflow| workflow.workflow_target_action == input.action)
       .flat_map(|workflow| {
           crate::state::flattened_steps(workflow.steps.as_deref().unwrap_or_default())
       })
       .collect();"

`workflow_target_region` is reachable here (it is on the cloned `workflows`) and is read in exactly two other places in the crate — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:543 (`workflow.workflow_target_region.as_deref()`, validation only) and services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/execution_reports.rs:405 (`"workflowTargetRegion": workflow.workflow_target_region,`, report rendering only). Nothing in the crate uses it to decide behaviour.

Test coverage: no existing test starts an execution against a plan whose workflows carry a `workflowTargetRegion`. `tests/all/plan_trigger_region.rs:192` only creates/reads such plans; `tests/all/duplicate_step_names.rs:104-109` ("one name across two workflows of the same action") pins that two same-action workflows concatenate, but `tests/all/switch_support.rs:586-588` (`workflow_of`) emits only `workflowTargetAction`, so no workflow in that suite designates a Region.

## Steps to Reproduce

1. CreatePlan with regions ["us-east-1", "us-west-2"] and two workflows, both with workflowTargetAction="activate": workflows[0] with workflowTargetRegion="us-east-1" and a step named "EastStep", workflows[1] with workflowTargetRegion="us-west-2" and a step named "WestStep".
2. StartPlanExecution with action="activate" and targetRegion="us-east-1".
3. GetPlanExecution for the returned executionId and read `stepStates`.
4. Observe that `stepStates` contains both "EastStep" and "WestStep" — the steps of the workflow that targets us-west-2 are part of an execution that shifts traffic to us-east-1.
