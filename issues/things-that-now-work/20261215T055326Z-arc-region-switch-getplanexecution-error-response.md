Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 4063595e5cec2f3c9256b9605bac2a1bc821377f

# GetPlanExecution answers an unresolvable plan ARN with the execution-not-found sentence, not the crate's plan-not-found sentence

_Filed: 2026-12-15T05:53:26Z_
_Operation: GetPlanExecution | Class: error-response_

> _Note: this issue was identified against the code base at commit `4063595e5cec2f3c9256b9605bac2a1bc821377f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetPlanExecution` never resolves the plan the request names before it looks the execution up: an `arn` this emulator holds no plan under produces `ResourceNotFoundException` with the EXECUTION sentence ("Execution not found for execution: <id>"), telling the caller the execution is missing when it is the plan that is.

Every sibling that keys on `(planArn, executionId)` resolves the plan FIRST and renders the crate's single plan-not-found sentence for that case: `ListPlanExecutions` (the other `@readonly` listing keyed on `planArn`), and `apply_approval` / `apply_execution_update` / `apply_step_update` / `cancel_execution` in the state module, which all open with a `plans.contains_key` check that maps to `NoSuchPlan`. `ListPlanExecutionEvents` has the identical omission (`list_plan_execution_events.rs:167-175`), so the fix covers both reads.

The result is that the same bad `planArn` is described two different ways depending on which read the caller used, which is exactly what this crate's one-message helper exists to prevent.

## Evidence

The crate's rule for the message — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:484-493:
```
/// The `ResourceNotFoundException` message for a plan ARN this emulator cannot resolve a
/// plan from, built from the ARN the REQUEST carried.
///
/// One function so every operation that looks a plan up by ARN renders that refusal
/// identically — `GetPlan`, `DeletePlan`, `StartPlanExecution`,
/// `ListRoute53HealthChecks`, and the Region-scoped reads ...
pub fn plan_not_found_message(arn: &str) -> String {
    format!("Plan not found for ARN: {arn}")
}
```
and the test that states it as a rule — tests/all/execution_progression.rs:820-823: "RULE 4: every operation that looks a plan up by the ARN the request carries answers the same not-found message, built from that ARN".

The sibling read, which resolves the plan first — src/ops/list_plan_executions.rs:180-187:
```
        let Some(plan) = store.plans.get(&input.plan_arn) else {
            return Err(ListPlanExecutionsErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::plan_not_found_message(&input.plan_arn),
                },
            )
            .into());
        };
```

The handler under review, which does not — src/ops/get_plan_execution.rs:204-212:
```
        let key = (input.plan_arn.clone(), input.execution_id.clone());
        let Some(execution) = store.executions.get(&key) else {
            return Err(GetPlanExecutionErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::execution_not_found_message(&input.execution_id),
                },
            )
            .into());
        };
```
(and it does read the plan map twelve lines later, at get_plan_execution.rs:244-247, purely to fill the `plan` member — `store.plans.get(&input.plan_arn).map(...)` — so a missing plan is silently reported as `plan: null`).

The mutating siblings' shared gate — state.rs:1978-1980 (`apply_execution_update`), mirrored at state.rs:2085-2087 (`cancel_execution`), state.rs:2160-2162 (`apply_step_update`) and state.rs:1872-1874 (`apply_approval`):
```
        if !self.plans.contains_key(&key.0) {
            return ExecutionUpdateOutcome::NoSuchPlan;
        }
```

Test coverage: tests/all/execution_progression.rs:854-872 pins the plan sentence for GetPlan, DeletePlan, StartPlanExecution, ListRoute53HealthChecks and both InRegion reads, but lists neither GetPlanExecution nor ListPlanExecutionEvents.

## Steps to Reproduce

1. CreatePlan with two Regions and one approval step; note the returned plan ARN.
2. StartPlanExecution against it and note the executionId.
3. Call GetPlanExecution with `planArn` = an ARN no plan was ever created under (e.g. arn:aws:arc-region-switch::<account>:plan/absent:aaaaaa) and `executionId` = the id from step 2.
4. Expected (the crate's own rule for an operation that looks a plan up by ARN): ResourceNotFoundException with "Plan not found for ARN: <arn>", as ListPlanExecutions answers for the same ARN.
5. Actual: ResourceNotFoundException with "Execution not found for execution: <id>".
6. Repeat with ListPlanExecutionEvents for the same two values — same divergence.
