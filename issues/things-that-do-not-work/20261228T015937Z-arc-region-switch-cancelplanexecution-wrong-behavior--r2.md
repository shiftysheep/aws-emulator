Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 2e7bebf2c9354a1f64787e68acf500181906d288

# The authorization suite's census says it covers every operation that models AccessDeniedException, but four such operations are absent from its table

_Filed: 2026-12-28T01:59:37Z_
_Operation: CancelPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2e7bebf2c9354a1f64787e68acf500181906d288`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/authorization.rs` states the rule that every operation whose model declares `AccessDeniedException` asks the IAM gate first, and `tests/all/start_plan_execution_authorization.rs` is the suite that asserts it, declaring its RULE as "the gate covers every operation that models the refusal".

The model declares `AccessDeniedException` for fourteen operations (ApprovePlanExecutionStep, CancelPlanExecution, GetPlanEvaluationStatus, GetPlanExecution, GetPlanInRegion, ListPlanExecutionEvents, ListPlanExecutions, ListPlansInRegion, ListRoute53HealthChecks, ListRoute53HealthChecksInRegion, ListServiceQuotaWarnings, StartPlanExecution, UpdatePlanExecution, UpdatePlanExecutionStep) and all fourteen handlers do call the gate. The suite's `GUARDED` table carries only ten rows: `CancelPlanExecution`, `UpdatePlanExecutionStep`, `ListPlansInRegion` and `ListServiceQuotaWarnings` are missing, so the claim the suite makes about itself is wider than what it exercises. The two listings are also the only operations judged against `ANY_RESOURCE` rather than the plan their input addresses — the half of the RULE sentence ("each judged against ... the plan its own input addresses") that no row in the table covers.

Nothing in the handlers is wrong today; the defect is that the census asserting the rule does not span it, so a regression that dropped the gate from one of those four handlers — including the two whose resource clause differs — would not be caught by the suite that claims to cover them.

## Evidence

The claim — services/service-com-amazonaws-arcregionswitch-arcregionswitch/tests/all/start_plan_execution_authorization.rs:333-337:
```
/// RULE: the gate covers every operation that models the refusal, each judged against its
/// OWN action name and the plan its own input addresses; and the account's own published
/// credential — which holds no IAM policies — is not bounded by it.
#[tokio::test]
async fn every_operation_that_models_the_refusal_takes_the_decision() {
```

The table it iterates carries ten rows only — start_plan_execution_authorization.rs:279-331: `ApprovePlanExecutionStep`, `GetPlanEvaluationStatus`, `GetPlanExecution`, `GetPlanInRegion`, `ListPlanExecutionEvents`, `ListPlanExecutions`, `ListRoute53HealthChecks`, `ListRoute53HealthChecksInRegion`, `StartPlanExecution`, `UpdatePlanExecution`.

The rule it is asserting — src/service/authorization.rs:9-12:
```
//! plan — and the call changes nothing. `AccessDeniedException` (HTTP 403) is the modelled
//! answer: every operation whose model declares that error asks this gate first, and an
//! operation whose model declares no such error has no refusal of this kind to give and
//! does not ask.
```

The four operations that take the decision but are absent from the table:
- src/ops/cancel_plan_execution.rs:138 `crate::service::authorization::authorize(&*self.engine, ctx, Self::NAME, &input.plan_arn)`
- src/ops/update_plan_execution_step.rs:153 (same call)
- src/ops/list_plans_in_region.rs:147-153 (judged against `ANY_RESOURCE`)
- src/ops/list_service_quota_warnings.rs:172-178 (judged against `ANY_RESOURCE`)
and the model declares `AccessDeniedException` for each of them — OPERATIONS.md:37 (`CancelPlanExecution`), :79 (`ListPlansInRegion`), :100 (`ListServiceQuotaWarnings`), :118 (`UpdatePlanExecutionStep`).

The in-crate unit test beside it covers the same ten names (src/service/authorization.rs:326-337) and the resource clause for `ListServiceQuotaWarnings` only through `not_authorized`'s message test (authorization.rs:371-376), not through the gate.

## Steps to Reproduce

1. Read the RULE at tests/all/start_plan_execution_authorization.rs:333-335 — "the gate covers every operation that models the refusal".
2. Count the rows of the `GUARDED` table it iterates (start_plan_execution_authorization.rs:279-331): ten.
3. List the operations whose model declares `AccessDeniedException` from OPERATIONS.md: fourteen.
4. Observe that CancelPlanExecution, UpdatePlanExecutionStep, ListPlansInRegion and ListServiceQuotaWarnings all call `authorize` in their handlers yet appear in no row, so the suite asserts a rule over a set it does not span.
