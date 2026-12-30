Issue-Source: trace-sweep-divergence
Issue-Trace: arc-region-switch-delete-plan-arn-off-pattern-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: arc-region-switch-delete-plan-arn-off-pattern-rejected arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected
Issue-Shape-Id: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Key: arc-region-switch|GetPlan|2xx->2xx|$.plan.workflows[*].steps
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Trace-Services: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 2d1bc5d3261afba34c74853db7f69bff2aa08daf

# GetPlan omits a workflow's empty steps list instead of serializing it

> _Note: this issue was identified against the code base at commit `2d1bc5d3261afba34c74853db7f69bff2aa08daf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlan

## Description
Cause 1 of 1 — GetPlan drops `plan.workflows[].steps` when the workflow has no steps.
AWS: Smithy Workflow.steps -> Steps (a list, "The steps that make up the workflow."); it is not @required, but the recording shows that for a plan whose workflow was created without steps AWS serializes the member as an EMPTY LIST — `"steps": []` — rather than omitting it. A plan created with `workflows: [{"workflowTargetAction": "activate"}]` therefore reads back with `steps` present and empty on every workflow.
Emulator: the member is absent from the GetPlan response body (replay reports `$.plan.workflows[0].steps: missing (expected [], got None)`), so the JSON object for that workflow has no `steps` key at all.
Why: a client that reads `plan["workflows"][i]["steps"]` (or a typed SDK that maps an absent list to null rather than to an empty collection) raises a KeyError/NullPointerException or has to special-case the absent key, where against AWS it iterates an empty list; code that counts a plan's steps, or that round-trips a GetPlan result back into UpdatePlan, loses the member entirely.
Fix: the Plan projection that GetPlan returns — the workflow-to-`Workflow` conversion in this service's state projection (`as_plan`/the workflow projection it calls in services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs, reached from src/ops/get_plan.rs:150-152) must emit `Some(vec![])` for a workflow with no steps instead of `None`, so the serializer writes `[]`.
Traces: arc-region-switch-delete-plan-arn-off-pattern-rejected#task#5 and arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected#task#3 — the same cluster, both reading back a freshly created plan whose workflows carry no steps.

No open issue covers this: the open arc-region-switch issues concern ListPlanExecutionEvents event fields, StartPlanExecution workflow selection, GetPlanEvaluationStatus lastEvaluationTime, validation-refusal error codes and GetPlanExecution paging — none is about an empty list being omitted from a GetPlan response.

## Evidence
Replay of simparity-wire-aws-v1, cluster service=arc-region-switch|GetPlan|status=200->200|keys=$.plan.workflows[0].steps (2 steps affected):
  fixture arc-region-switch-delete-plan-arn-off-pattern-rejected, step task#5, GetPlan, expected_status 200, actual_status 200
  detail: "$.plan.workflows[0].steps: missing (expected [], got None)"
  also affected: arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected#task#3
Expected body fragment: plan.workflows[0] contains "steps": []. Actual body: plan.workflows[0] has no "steps" member.
Model: smithy_query(query="shape", shape="Workflow", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json") -> members steps (target Steps, list), workflowTargetAction (required enum), workflowTargetRegion, workflowDescription.

## Steps to Reproduce
1. Boot the emulator and point an AWS client at the arc-region-switch endpoint.
2. CreatePlan with two distinct regions, recoveryApproach activePassive, a valid executionRole and `workflows=[{"workflowTargetAction": "activate"}]` (no steps).
3. Call GetPlan with the returned plan ARN and inspect the raw JSON body: `plan.workflows[0]` has no `steps` key. AWS returns `"steps": []` for that workflow.
4. Re-replay: arc-region-switch-delete-plan-arn-off-pattern-rejected#task#5 and arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected#task#3.
