Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 80ba339f761c50b1204272d370e725d4c9d391a0

# A decision on an execution the plan DID issue but which has ended is refused as "Execution not found" when another execution is ongoing

_Filed: 2026-12-15T16:22:24Z_
_Operation: ApprovePlanExecutionStep | Class: error-response_

> _Note: this issue was identified against the code base at commit `80ba339f761c50b1204272d370e725d4c9d391a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`apply_approval` resolves the execution by comparing the request's `executionId` with the plan's CURRENT `active_execution`, and answers `ApprovalOutcome::NoSuchExecution` whenever the two differ. That branch is reached for an execution the plan really does hold — any execution of the plan that has already reached a terminal state, while a NEWER execution of the same plan is ongoing. The handler then renders `execution_not_found_message`, i.e. the crate's sentence for an id the plan never issued, telling the caller the execution does not exist when the very next `GetPlanExecution` on that id answers 200.

Three things disagree inside this crate:

1. `ApprovalOutcome::NoSuchExecution`'s own doc states the condition the variant stands for, and the code returns it for the opposite condition.
2. The two sibling operations that resolve the same `(planArn, executionId, stepName)` triple — `UpdatePlanExecution` (`apply_execution_update`) and `UpdatePlanExecutionStep` (`apply_step_update`) — look the execution up directly in `self.executions` and report a terminal one as a STATE error naming the state it reached, never as a not-found.
3. The same request against the same ended execution gets a *different* answer depending only on whether some other execution happens to be running: with no execution ongoing it is `NoOngoingExecution` ("There is no active execution ongoing for plan <arn>", pinned by tests/all/approve_plan_execution_step.rs:392); with one ongoing it becomes "Execution not found for execution: <bare id>" — the message tests/all/approval_window_closure.rs reserves for ids the plan never issued.

## Evidence

The variant's documented meaning, src/state.rs:1306-1307:
```
    /// This plan holds no execution with that id.
    NoSuchExecution,
```
The code that returns it for an execution the plan DOES hold, src/state.rs:1885-1887 (inside `apply_approval`, after `ongoing` has been resolved to the plan's `active_execution`):
```
        if ongoing != key.1 {
            return ApprovalOutcome::NoSuchExecution;
        }
```
The handler rendering the never-issued sentence for it, src/ops/approve_plan_execution_step.rs:200-204:
```
            crate::state::ApprovalOutcome::NoSuchExecution => Err(
                ApprovePlanExecutionStepErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: crate::state::execution_not_found_message(&input.execution_id),
```
The siblings, which resolve the execution directly and report a terminal one as a state error — src/state.rs:1983-1990 (`apply_execution_update`):
```
        let Some(execution) = self.executions.get(key) else {
            return ExecutionUpdateOutcome::NoSuchExecution;
        };
        if execution.is_terminal() {
            return ExecutionUpdateOutcome::StateDisallows {
                state: execution.execution_state.clone(),
            };
```
and src/state.rs:2165-2172 (`apply_step_update`):
```
        let Some(execution) = self.executions.get(key) else {
            return StepUpdateOutcome::NoSuchExecution;
        };
        if execution.is_terminal() {
            return StepUpdateOutcome::ExecutionEnded {
                state: execution.execution_state.clone(),
            };
```
Test coverage, and why this case is not pinned: tests/all/approval_window_closure.rs:391-393 scopes the "Execution not found for execution: {bare}" assertion to ids the plan never issued — "The rows are well-formed `ExecutionId`s — `<region>/<16 hex digits>` ... that this plan never issued" — and tests/all/approve_plan_execution_step.rs:390-395 pins only the NO-ongoing-execution wording ("There is no active execution ongoing for plan {plan_arn}"). Neither covers an issued-but-ended execution while another is ongoing.

## Steps to Reproduce

1. CreatePlan with an `activate` workflow whose first step is an ARC routing-control execution block (a block this emulator cannot perform) followed by a ManualApproval step.
2. StartPlanExecution (action `activate`); let the clock settle — the execution reaches `failed`, a terminal state, and releases the plan. Record its `executionId` as E1.
3. UpdatePlan (or just start again): StartPlanExecution a second time; let the clock settle so the second execution E2 stands at `pendingManualApproval` and is the plan's `active_execution`.
4. GetPlanExecution with `executionId` = E1 → 200, so the emulator plainly still holds E1.
5. ApprovePlanExecutionStep with `executionId` = E1 and any `stepName` → 404 ResourceNotFoundException "Execution not found for execution: <bare id of E1>", the sentence the crate reserves for ids the plan never issued.
6. Compare UpdatePlanExecution (action `pause`) and UpdatePlanExecutionStep (`skip`) on the same E1 → each answers IllegalStateException naming E1's terminal state, i.e. acknowledging the execution exists.
