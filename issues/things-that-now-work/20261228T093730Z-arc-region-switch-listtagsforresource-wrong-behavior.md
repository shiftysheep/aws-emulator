Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 7e7da31a0ee218f13aecb4e4886048a1a065ebff

# The crate's one home for the plan-not-found sentence enumerates four of the eighteen operations that render it, omitting every tagging, update and execution-addressed caller

_Filed: 2026-12-28T09:37:30Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7e7da31a0ee218f13aecb4e4886048a1a065ebff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`plan_not_found_message` is documented as the single place every operation that resolves a plan by ARN words its refusal, and it names the callers explicitly. That census lists four operations plus "the Region-scoped reads". The crate actually calls it from sixteen handlers directly and from two more through `ExecutionMiss::message` — including `ListTagsForResource`, `TagResource`, `UntagResource`, `UpdatePlan`, `GetPlanEvaluationStatus`, `ListPlanExecutions`, `UpdatePlanExecution`, `UpdatePlanExecutionStep`, `ApprovePlanExecutionStep`, `CancelPlanExecution`, `GetPlanExecution` and `ListPlanExecutionEvents`, none of which the list names.

The census is the only statement in the crate of which operations depend on this wording, so it is what a maintainer changing the sentence (or adding a second one) reads to know the blast radius. Stating four of eighteen makes that reading wrong, and the crate has already had to add a second, per-operation wording beside it (`cancel_execution_not_found_message`) — exactly the kind of divergence the census exists to govern.

## Evidence

The census — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:674-682:
```
/// The `ResourceNotFoundException` message for a plan ARN this emulator cannot resolve a
/// plan from, built from the ARN the REQUEST carried.
///
/// One function so every operation that looks a plan up by ARN renders that refusal
/// identically — `GetPlan`, `DeletePlan`, `StartPlanExecution`,
/// `ListRoute53HealthChecks`, and the Region-scoped reads, which answer the same shape
/// and the same message at [`IN_REGION_NOT_FOUND_STATUS`] instead of the status the
/// shape's `@httpError` names.
pub fn plan_not_found_message(arn: &str) -> String {
```

Callers the census does not name (grep of `plan_not_found_message` across src/):
- src/ops/list_tags_for_resource.rs:141 `message: crate::state::plan_not_found_message(&input.arn),`
- src/ops/tag_resource.rs:146, src/ops/untag_resource.rs:138
- src/ops/update_plan.rs:201 — whose own comment at :199-200 calls it "The crate's single plan-not-found sentence, so every operation that resolves a plan by ARN words that refusal identically"
- src/ops/get_plan_evaluation_status.rs:226, src/ops/list_plan_executions.rs:183
- src/ops/update_plan_execution.rs:177, src/ops/update_plan_execution_step.rs:192, src/ops/approve_plan_execution_step.rs:185, src/ops/cancel_plan_execution.rs:167
- src/state.rs:1823 `Self::NoSuchPlan => plan_not_found_message(plan_arn),`, reached by GetPlanExecution (ops/get_plan_execution.rs:213) and ListPlanExecutionEvents (ops/list_plan_execution_events.rs:174)

Test coverage: tests/all/execution_lookup_refusals.rs and tests/all/execution_refusal_messages.rs pin the wording for the execution-addressed operations; tests/all/resource_tags.rs exercises the tagging trio. None of them is reflected in the census above.

## Steps to Reproduce

1. Read src/state.rs:674-682 and list the operations the doc names: GetPlan, DeletePlan, StartPlanExecution, ListRoute53HealthChecks, and the Region-scoped reads.
2. grep -rn 'plan_not_found_message' services/service-com-amazonaws-arcregionswitch-arcregionswitch/src and count the call sites: sixteen handlers plus ExecutionMiss::message.
3. Observe that ListTagsForResource (list_tags_for_resource.rs:141) renders this refusal and is absent from the census the function's own doc states.
