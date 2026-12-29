Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# CreatePlan answers the uncovered-Region rule with ValidationException while StartPlanExecution answers IllegalArgumentException for the same rule

_Filed: 2026-12-17T01:11:24Z_
_Operation: CreatePlan | Class: error-response_

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate reads ONE rule — "every Region a request designates for a plan has to be one of the plan's Regions" — through one helper, `crate::state::uncovered_region_violation`. `StartPlanExecution` returns that violation as the service's modelled `IllegalArgumentException` (HTTP 400, `__type: IllegalArgumentException`), while `CreatePlan` returns the very same helper's violation through `crate::scaffolded::Scaffolded::validation`, i.e. the synthetic `smithy.framework#ValidationException` (HTTP 400, `__type: ValidationException`). So one logical refusal carries two different wire error codes depending on which operation a client called.

The split is also internal to `CreatePlan` itself: the SAME handler already widens the modelled `IllegalArgumentException` into its error channel through `extra_errors` and uses it for its tag refusals, but routes its two Region refusals (`region_pair_violation` for a duplicated pair, `uncovered_region_violation` for `primaryRegion`) through the synthetic shape instead. A client branching on `__type` therefore sees two codes for one class of invalid argument inside one operation — exactly the hazard the crate's own scaffold channel warns about and tells handlers to avoid when the service models a client-input error.

## Evidence

Same helper, two codes:
- services/.../src/ops/start_plan_execution.rs:337-345 — `if let Some(violation) = crate::state::uncovered_region_violation(\n    "targetRegion", Some(input.target_region.as_str()), &plan_regions,\n) { return Err(StartPlanExecutionErrorModeled::IllegalArgumentException(IllegalArgumentException { message: violation }).into()); }`
- services/.../src/ops/create_plan.rs:200-206 — `if let Some(violation) = crate::state::uncovered_region_violation(\n    "primaryRegion", input.primary_region.as_deref(), &input.regions,\n) { return Err(crate::scaffolded::Scaffolded::validation(violation)); }`
- services/.../src/state.rs:438-440 states it is one rule for both members: "so the boundary validator cannot refuse a Region the plan does not cover and this is where that rule is read, for every member that designates one: `CreatePlan`'s `primaryRegion` and `StartPlanExecution`'s `targetRegion`."

Same operation, two codes:
- services/.../src/ops/create_plan.rs:93-96 widens the modelled shape in — `extra_errors = ["IllegalArgumentException", "IllegalStateException", "InternalServerException"]` — and :215-222 uses it: `return Err(CreatePlanErrorModeled::IllegalArgumentException(IllegalArgumentException { message: rejection }).into());`
- services/.../src/ops/create_plan.rs:188-190 (duplicate Regions) returns `Err(crate::scaffolded::Scaffolded::validation(violation))`.
- services/.../src/scaffolded.rs:215-217 states the crate's own rule for this choice: "If this service's model declares its own `ValidationException` (or another client-input error) use THAT", and :193-197 notes the wire consequence: "a client matching on the error code there sees two codes for one logical failure."

Test coverage pinning both sides (status only is justified in the test docs, never the code):
- tests/all/plan_primary_region.rs:126-130 asserts `"ValidationException"` for CreatePlan's uncovered `primaryRegion`.
- tests/all/plan_lifecycle.rs:765-774 asserts `(400, "IllegalArgumentException")` for StartPlanExecution's "a target Region outside the plan's two Regions".
- tests/all/resource_tags.rs:716-723 asserts `"IllegalArgumentException"` for CreatePlan's over-long tag key.

## Steps to Reproduce

1. POST / with `X-Amz-Target: ArcRegionSwitch.CreatePlan` and `{"name":"retail","regions":["us-east-1","us-west-2"],"primaryRegion":"eu-west-1","recoveryApproach":"activePassive","executionRole":"arn:aws:iam::000000000000:role/Switcher","workflows":[]}` — observe HTTP 400 with `__type` `ValidationException`.
2. Create a valid plan over `["us-east-1","us-west-2"]`, then call `StartPlanExecution` with `targetRegion: "eu-west-1"` — observe HTTP 400 with `__type` `IllegalArgumentException` for the same helper's violation.
3. Call `CreatePlan` with a 129-character tag key — observe HTTP 400 with `__type` `IllegalArgumentException`, a different code from step 1 for another invalid argument of the same operation.
