Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: e1e139c7d112159c371afc31b87d1e1b3f3d5e56

# Every ExecutionEvent reports executionBlockType and resources as absent, though the crate holds the block type for the step each event names

_Filed: 2026-12-26T20:04:21Z_
_Operation: ListPlanExecutionEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e1e139c7d112159c371afc31b87d1e1b3f3d5e56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`push_detailed_event` is the single constructor for every event on an execution's timeline, and it hardcodes `execution_block_type: None` and `resources: None` on every event it builds. So `ListPlanExecutionEvents` never reports `ExecutionEvent$executionBlockType` for any event — including the step-level events (`stepStarted`, `stepSucceeded`, `stepFailed`, `stepSkipped`, `stepPendingApproval`, `stepCanceled`, `stepExecutionBehaviorChangedToUngraceful`) that DO name the step they are about.

The crate is not missing the value: `Step$executionBlockType` is modelled `@required`, so the generated `Step` carries it as a non-optional `String`, the plan is PINNED onto the execution record when it starts, and the crate already reads that very field in two other projections — once to word an evaluation warning and once to render the execution report. An event that names step X can therefore state the block type of X exactly as the report does, and reports it absent instead.

A second, smaller inconsistency on the same timeline: the handler's own comment claims that "the execution's own lifecycle events carry no step name, so they are not in a filtered timeline", but two execution-level `executionCanceled` events in this crate are pushed WITH a step name, so a `name`-filtered timeline does include them.

## Evidence

The one event constructor — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2972-2982:
  "let event = ExecutionEvent {
       timestamp: Some(at),
       r#type: Some(event_type.to_string()),
       step_name,
       execution_block_type: None,
       resources: None,
       error,
       description,
       event_id,
       previous_event_id,
   };"

The modelled members it leaves absent — smithy_query(query="shape", shape="ExecutionEvent"):
  "executionBlockType": {"target": "ExecutionBlockType", "type": "enum", "doc": "<p>The execution block type for an execution event.</p>"}
  "resources": {"target": "Resources", "type": "list", "doc": "<p>The resources for an execution event.</p>"}

The value IS held and IS rendered elsewhere in this crate:
  services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/types/shared_types.rs:62 — "pub execution_block_type: String," (non-optional: `Step$executionBlockType` is @required)
  services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/execution_reports.rs:412-415 — ".map(|step| json!({ \"name\": step.name, \"executionBlockType\": step.execution_block_type, }))"
  services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:986 — "let block = &step.execution_block_type;"

The filtered-timeline comment vs. what the crate writes:
  services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_plan_execution_events.rs:181-182 — "// `name` selects the events of one step; the execution's own lifecycle events / // carry no step name, so they are not in a filtered timeline."
  services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2683 — "self.push_detailed_event(key, EVENT_EXECUTION_CANCELED, standing, comment, None, at);" (`standing` is the name of the step the workflow stood on)
  services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2450 — "self.push_detailed_event(key, EVENT_EXECUTION_CANCELED, name, comment, None, at);" (`name` is the declined step)

Test coverage: tests/all/step_failure_events.rs, tests/all/execution_start_event.rs and tests/all/execution_progression.rs assert event `type` and ordering; none asserts `executionBlockType`, so nothing pins the absence.

## Steps to Reproduce

1. CreatePlan with one activate workflow holding one step named "Gate" with executionBlockType="ExecutionApproval".
2. StartPlanExecution with action="activate" and the plan's target Region, then wait for the clock to reach the step.
3. ListPlanExecutionEvents for that execution.
4. Observe the `stepPendingApproval` event names stepName="Gate" but carries no `executionBlockType` and no `resources`, while the execution report written for the same run renders "executionBlockType": "ExecutionApproval" for that step.
5. Call ListPlanExecutionEvents again with name="Gate" after CancelPlanExecution and observe the execution-level `executionCanceled` event in the filtered timeline, contrary to the handler comment at list_plan_execution_events.rs:181-182.
