Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 017473eae56b1c3592013d7a65f83ae0d0580ba1

# A declined approval writes `failed` onto the step but records no `stepFailed` event, unlike every other path in this crate that writes that status

_Filed: 2026-12-18T11:30:27Z_
_Operation: ApprovePlanExecutionStep | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `017473eae56b1c3592013d7a65f83ae0d0580ba1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsArcregionswitchArcregionswitchState::apply_approval`'s decline arm moves the decided step to `STEP_FAILED` and then appends only the execution-level `EVENT_EXECUTION_CANCELED`. Every OTHER site in this crate that writes `STEP_FAILED` onto a step pairs that status write with the step-level `EVENT_STEP_FAILED` naming the step and carrying the reason: `complete_lambda_step`'s `Err` arm, `advance_execution`'s `PerformanceWindowClosed`, and `advance_execution`'s `ApprovalWindowClosed`.

The crate states both halves of that pairing itself. `STEP_FAILED` is defined as the status of "a step that reached a negative outcome of its own", and the list of what reaches it explicitly includes "one whose manual approval was DECLINED". `EVENT_STEP_FAILED` is defined as the event "recorded when a step reached a negative outcome of its own: the event carries what it failed with". And `cancel_execution`'s own doc spells the rule out: each step whose status a transition writes is "accounted for on the execution's timeline, as the step event its new status corresponds to ... the same pairing of a status write with a step event every other step transition records". The decline is the one transition that writes a step status and records no step event for it.

Observable consequence through `ListPlanExecutionEvents`: `GetPlanExecution` reports the declined step as `status: "failed"`, but the step's filtered timeline (`name=<step>`) carries only `stepPendingApproval` followed by the execution-level `executionCanceled`; nothing on the timeline records that the step itself reached a negative outcome, and no `error` text says the step failed because the approval was declined. A caller that reconstructs per-step outcomes from the event stream (the operation's documented purpose — "These events provide a detailed timeline of the execution process") sees a step that failed with no failure event, while the same `failed` status produced by a Lambda failure or by an approval window closing undecided does carry one.

## Evidence

The decline arm, which writes the status and appends only the execution-level event — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2115-2134:
```
        } else {
            // The decline is the step's OWN negative outcome: the step failed, and the
            // execution it was holding is canceled. ...
            let name = self.mark_step(key, index, STEP_FAILED, at, true);
            ...
            self.push_detailed_event(key, EVENT_EXECUTION_CANCELED, name, comment, None, at);
            self.finish_execution(key);
        }
```
(state.rs:2120 writes `STEP_FAILED`; state.rs:2132 is the only event appended — no `EVENT_STEP_FAILED`.)

The three sibling sites that DO pair the two, in the same file:
- state.rs:1778 + state.rs:1788 (`complete_lambda_step`, `Err` arm): `let name = self.mark_step(key, pending.index, STEP_FAILED, at, true);` ... `self.push_detailed_event(key, EVENT_STEP_FAILED, name, None, Some(reason.clone()), at,);`
- state.rs:1915 + state.rs:1923 (`PerformanceWindowClosed`): `let name = self.mark_step(key, index, STEP_FAILED, at, true);` ... `self.push_detailed_event(key, EVENT_STEP_FAILED, name, None, Some(PERFORMANCE_TIMEOUT_REASON.to_string()), at,);`
- state.rs:1976 + state.rs:1985 (`ApprovalWindowClosed`): `let name = self.mark_step(key, index, STEP_FAILED, at, true);` ... `self.push_detailed_event(key, EVENT_STEP_FAILED, name.clone(), None, Some(APPROVAL_TIMEOUT_REASON.to_string()), at,);`

The crate's own definitions the omission breaks — state.rs:192-195:
```
/// The `StepStatus` of a step that reached a negative outcome of its own: one this
/// emulator could not perform, one whose Lambda invocation failed, one whose manual
/// approval was DECLINED, and one whose approval window closed with nobody deciding it.
pub const STEP_FAILED: &str = "failed";
```
state.rs:234-236:
```
/// The `ExecutionEventType` recorded when a step reached a negative outcome of its own:
/// the event carries what it failed with.
pub const EVENT_STEP_FAILED: &str = "stepFailed";
```
The pairing rule, stated in `cancel_execution`'s doc — state.rs:2265-2269:
```
    /// Each step it stops is accounted for on the execution's timeline, as the step event
    /// its new status corresponds to ([`EVENT_STEP_CANCELED`]) naming that step — the same
    /// pairing of a status write with a step event every other step transition records — and
    /// the execution-level [`EVENT_EXECUTION_CANCELED`] follows them, naming the step the
    /// workflow stood on and carrying the comment the request gave.
```
and `cancel_execution` honours it at state.rs:2332-2335 (`for name in stopped { self.push_detailed_event(key, EVENT_STEP_CANCELED, name, None, None, at); }` before the execution-level event).

The reader this is observed through — src/ops/list_plan_execution_events.rs:179-186:
```
        let timeline: Vec<&ExecutionEvent> = match input.name.as_deref() {
            None => execution.events.iter().collect(),
            Some(step_name) => execution
                .events
                .iter()
                .filter(|event| event.step_name.as_deref() == Some(step_name))
```

Test coverage, both sides:
- The decline timeline is currently pinned WITHOUT `stepFailed` at tests/all/execution_progression.rs:598-608 (`vec!["executionPending", "executionStarted", "stepPendingApproval", "executionCanceled"]`). The test's stated rule (execution_progression.rs:544-546) is "declining the step an execution is waiting on cancels the execution, FAILS that step — its own negative outcome, which `canceled` does not say — leaves the steps behind it unreached, and releases the plan": it states a reason for the step's STATUS being `failed` rather than `canceled`, and no reason at all for the step event being absent.
- The siblings' pairing IS asserted: tests/all/custom_action_lambda_step.rs:429 (`for event_type in ["stepFailed", "executionFailed"] {`) and tests/all/approval_window_closure.rs asserts `stepFailed` then `stepPausedByError` with the reason on the `stepFailed` event.

## Steps to Reproduce

1. CreatePlan with two distinct Regions and an `activate` workflow whose steps are two manual approvals, `Approve` then `Confirm` (as tests/all/execution_progression.rs:551-557 builds).
2. StartPlanExecution(planArn, targetRegion, action="activate"); wait past `crate::state::EXECUTION_START_SPAN` so `Approve` reports `pendingApproval`.
3. ApprovePlanExecutionStep(planArn, executionId, stepName="Approve", approval="decline", comment="not now") — 200.
4. GetPlanExecution(planArn, executionId): `stepStates[0].status == "failed"` and `executionState == "canceled"`.
5. ListPlanExecutionEvents(planArn, executionId, name="Approve"): the step reported `failed` has no `stepFailed` event on its timeline — only `stepPendingApproval` and the execution-level `executionCanceled`.
6. Repeat with a `CustomActionLambda` step whose function fails (tests/all/custom_action_lambda_step.rs) or with a manual-approval window left to close undecided (tests/all/approval_window_closure.rs): there the same `failed` status DOES carry a `stepFailed` event naming the step and the reason.
