Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 812045a05e072c62bd3df7108a4b6dc1ab29013c

# A step failed because its execution block is unperformable records no `stepFailed` event, unlike every sibling failure path

_Filed: 2026-12-14T19:03:48Z_
_Operation: ListPlanExecutionEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `812045a05e072c62bd3df7108a4b6dc1ab29013c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsArcregionswitchArcregionswitchState::advance_execution` has four branches that move a step to `STEP_FAILED`. Three of them (`PerformanceWindowClosed`, `ApprovalWindowClosed`, and the `Err` arm of `complete_lambda_step`) capture the step's name from `mark_step` and append an `EVENT_STEP_FAILED` event naming the step and carrying the reason. The fourth, `Advance::UnsupportedStep` — the branch taken for every execution block this emulator does not perform, which is the common case for a Region switch workflow — marks the step `failed`, DISCARDS `mark_step`'s returned name, and appends only the execution-level `EVENT_EXECUTION_FAILED`.

Consequences, both observable through this operation:

1. `GetPlanExecution` reports the step `stepStates[i].status == "failed"`, but `ListPlanExecutionEvents` with `name=<that step>` returns an empty `items` list — the step the switch died on has no event of its own on the timeline at all, while a step that failed for any of the three other reasons does.
2. Because the name is dropped, the single event that does carry `UNSUPPORTED_EXECUTION_REASON` has `stepName: null`, so nothing in the timeline says WHICH step was not performed. For a multi-step workflow the caller cannot tell from the events where the execution stopped.

This contradicts the crate's own two definitions of the pair: `STEP_FAILED` is documented as the status of "a step that reached a negative outcome of its own: one this emulator could not perform, ...", and `EVENT_STEP_FAILED` is documented as the event "recorded when a step reached a negative outcome of its own: the event carries what it failed with". The unperformable step satisfies the first sentence exactly, so by the crate's own rule the second event is owed and is not written.

## Evidence

The branch that omits it — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1775-1789:
```
            Advance::UnsupportedStep(index) => {
                self.mark_step(key, index, STEP_FAILED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = FAILED.to_string();
                    ...
                }
                self.push_event(
                    key,
                    EVENT_EXECUTION_FAILED,
                    Some(UNSUPPORTED_EXECUTION_REASON.to_string()),
                    at,
                );
```
(no `EVENT_STEP_FAILED`, and `mark_step`'s returned name is discarded.)

The three siblings in the same function/module that DO write it:
- state.rs:1753-1766 (`PerformanceWindowClosed`): `let name = self.mark_step(key, index, STEP_FAILED, at, true);` ... `self.push_detailed_event(key, EVENT_STEP_FAILED, name, None, Some(PERFORMANCE_TIMEOUT_REASON.to_string()), at,);`
- state.rs:1796-1810 (`ApprovalWindowClosed`): `let name = self.mark_step(key, index, STEP_FAILED, at, true);` ... `self.push_detailed_event(key, EVENT_STEP_FAILED, name.clone(), None, Some(APPROVAL_TIMEOUT_REASON.to_string()), at,);`
- state.rs:1620-1635 (`complete_lambda_step`, `Err` arm): `let name = self.mark_step(key, pending.index, STEP_FAILED, at, true);` ... `self.push_detailed_event(key, EVENT_STEP_FAILED, name, None, Some(reason.clone()), at,);`

The crate's own definitions that the omission breaks:
- state.rs:183-186: "/// The `StepStatus` of a step that reached a negative outcome of its own: one this\n/// emulator could not perform, one whose Lambda invocation failed, one whose manual\n/// approval was DECLINED, and one whose approval window closed with nobody deciding it.\npub const STEP_FAILED: &str = \"failed\";"
- state.rs:225-227: "/// The `ExecutionEventType` recorded when a step reached a negative outcome of its own:\n/// the event carries what it failed with.\npub const EVENT_STEP_FAILED: &str = \"stepFailed\";"

The reader this is observed through — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_plan_execution_events.rs:177-186:
```
        // `name` selects the events of one step; the execution's own lifecycle events
        // carry no step name, so they are not in a filtered timeline.
        let timeline: Vec<&ExecutionEvent> = match input.name.as_deref() {
            ...
            Some(step_name) => execution
                .events
                .iter()
                .filter(|event| event.step_name.as_deref() == Some(step_name))
```

Test coverage, both sides: tests/all/custom_action_lambda_step.rs:429 asserts BOTH for a failed Lambda step — `for event_type in ["stepFailed", "executionFailed"] {` — and tests/all/approval_window_closure.rs:164-183 asserts `stepFailed` then `stepPausedByError` with the reason on the `stepFailed` event. By contrast tests/all/execution_progression.rs:308-321 currently pins the unperformable-block timeline as exactly `&["executionPending", "executionStarted", "executionFailed"]` for the rows "an ARC routing control block this emulator cannot run" and "a parallel block, whose nested steps this emulator cannot run" — that table row is the pinned expectation, and it states no reason for the `stepFailed` event being absent (the only stated reason nearby, execution_progression.rs:397, is "A failure says WHY, rather than leaving a caller to guess", which is what the missing per-step event would also serve).

## Steps to Reproduce

1. CreatePlan with two distinct Regions and an `activate` workflow whose single step is an execution block this emulator does not perform (e.g. `ARCRoutingControl`, as tests/all/execution_progression.rs:155-177 builds), named `Flip`.
2. StartPlanExecution(planArn, targetRegion, action="activate").
3. Wait past `crate::state::EXECUTION_START_SPAN` (or call `settle` ahead of the clock as the tests do).
4. GetPlanExecution(planArn, executionId) — observe `stepStates[0].status == "failed"`.
5. ListPlanExecutionEvents(planArn, executionId, name="Flip") — observe `items` is EMPTY, although the step is reported failed.
6. ListPlanExecutionEvents(planArn, executionId) with no `name` — observe the only failure event is `executionFailed` with `stepName: null`, so nothing on the timeline names the step that was not performed.
7. Repeat steps 1-6 with a `CustomActionLambda` step whose function fails (tests/all/custom_action_lambda_step.rs) — there the same `failed` step DOES get a `stepFailed` event naming it.
