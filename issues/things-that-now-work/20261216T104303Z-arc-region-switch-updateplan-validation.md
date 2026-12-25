Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 347315bcb0670cb35087360863d15af1c3e372b5

# The "every Region a request designates for a plan has to be one the plan covers" rule is never asked of a plan write's workflowTargetRegion or triggers[].targetRegion

_Filed: 2026-12-16T10:43:03Z_
_Operation: UpdatePlan | Class: validation_

> _Note: this issue was identified against the code base at commit `347315bcb0670cb35087360863d15af1c3e372b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states one rule for a Region a request designates for a plan, and holds it in one helper (`crate::state::uncovered_region_violation`): the Region has to be one of the plan's two `regions`. The helper's own doc says that rule is read "for every member that designates one" and then enumerates exactly two members — `CreatePlan`'s `primaryRegion` and `StartPlanExecution`'s `targetRegion`. Those two are indeed checked (create_plan.rs:200-206, start_plan_execution.rs:324-333).

But a plan write carries two MORE `Region`-typed members the request designates for the plan: `workflows[].workflowTargetRegion` ("The Amazon Web Services Region that the workflow targets") and `triggers[].targetRegion` ("The Amazon Web Services Region for a trigger", `@required`). `UpdatePlan` assigns both straight onto the stored record (`record.plan.workflows = input.workflows;` / `record.plan.triggers = input.triggers;`, update_plan.rs:205 and :209) without asking the helper anything, and `CreatePlan` does the same for the same two members while asking it about `primaryRegion` one block earlier.

The result is a stored plan whose workflow targets, and whose trigger fires for, a Region the plan does not cover — precisely the incoherence `CreatePlan`'s own comment refuses for `primaryRegion` ("such a plan describes no switch from the Region it calls primary"). Nothing else in the crate catches it either: `StoredPlan::evaluation_warnings` flags only a step's execution-block RESOURCES in an uncovered Region (state.rs:826-845), never the workflow's or the trigger's own `Region` member, so `GetPlanEvaluationStatus` reports `passed` for such a plan.

The gap is visible as an inconsistency inside one handler: `CreatePlan` asks the question about the one Region member the helper's enumeration names and skips it for the other two Region members of the same request.

## Evidence

The crate's rule, and the enumeration that omits the two members — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:432-440:
```
/// A plan's `regions` is the WHOLE set of Amazon Web Services Regions it covers — the
/// Region switch it describes shifts traffic between them, `ListPlansInRegion` reports it
/// only from them ([`StoredPlan::is_available_in_region`]) and the model leaves it at
/// exactly two (`RegionList`, `@length(min: 2, max: 2)`) — so every Region a request
/// designates for a plan has to be one of them. The `Region` shape's pattern says what a
/// Region LOOKS like and nothing about which Regions a plan covers, so the boundary
/// validator cannot refuse a Region the plan does not cover and this is where that rule
/// is read, for every member that designates one: `CreatePlan`'s `primaryRegion` and
/// `StartPlanExecution`'s `targetRegion`.
```

The two members the enumeration omits, from the model (`smithy_query(query="shape", shape="Workflow,Trigger")`):
```
"Workflow": { "workflowTargetRegion": {"target": "Region", "pattern": "^[a-z]{2}-[a-z-]+-\\d+$",
              "doc": "<p>The Amazon Web Services Region that the workflow targets.</p>"} }
"Trigger":  { "targetRegion": {"target": "Region", "required": true, "pattern": "^[a-z]{2}-[a-z-]+-\\d+$",
              "doc": "<p>The Amazon Web Services Region for a trigger.</p>"} }
```
Both are reachable from `UpdatePlanRequest$workflows` / `UpdatePlanRequest$triggers` and `CreatePlanRequest$workflows` / `CreatePlanRequest$triggers`.

The handler under review — src/ops/update_plan.rs:200-211 — assigns them with no region question asked:
```
        // The request carries the plan's whole mutable configuration, so it REPLACES it;
        // an omitted optional member clears that configuration. Nothing outside this set
        // is touched — the plan's ARN, name, regions, recovery approach, primary Region
        // and owner are not updatable members of this operation.
        record.plan.description = input.description;
        record.plan.workflows = input.workflows;
        record.plan.execution_role = input.execution_role;
        record.plan.recovery_time_objective_minutes = input.recovery_time_objective_minutes;
        record.plan.associated_alarms = input.associated_alarms;
        record.plan.triggers = input.triggers;
```

The sibling write that DOES ask it, for the one member the enumeration names — src/ops/create_plan.rs:192-206:
```
        // The same incoherence one member further on: `regions` is the WHOLE set of
        // Regions the plan covers, so the Region it designates as primary has to be one
        // of them. ...
        if let Some(violation) = crate::state::uncovered_region_violation(
            "primaryRegion",
            input.primary_region.as_deref(),
            &input.regions,
        ) {
            return Err(crate::scaffolded::Scaffolded::validation(violation));
        }
```
...and then stores `workflows: input.workflows` and `triggers: input.triggers` (create_plan.rs:247, :251) unchecked.

The other reading of "a Region outside the plan's pair" the crate already implements, which also misses these members — src/state.rs:826-845 (`evaluation_warnings`) flags only `regional_resources(&step.execution_block_configuration)` entries:
```
                for resource in resources.iter().filter(|r| !covered.contains(r.region.as_str()))
```

Test coverage: `tests/all/plan_primary_region.rs` and `tests/all/plan_update.rs` pin the `primaryRegion`/`regions` rules; `tests/all/plan_evaluation_status.rs:351-487` tabulates the evaluation warnings and lists no row for a workflow's own `workflowTargetRegion` or a trigger's `targetRegion`.

## Steps to Reproduce

1. CreatePlan with `regions: ["us-east-1","us-west-2"]`, `recoveryApproach: "activePassive"`, an `executionRole` ARN of this account, and one `activate` workflow — and set that workflow's `workflowTargetRegion` to `"eu-west-1"`, a Region the plan does not cover.
2. Observe HTTP 200: the plan is stored.
3. Call GetPlan with the returned ARN — the stored plan reports `workflows[0].workflowTargetRegion: "eu-west-1"`, a Region outside `regions`.
4. Call GetPlanEvaluationStatus for the same plan — observe `evaluationState: "passed"` with no warning naming the uncovered Region, although the crate flags a step RESOURCE in an uncovered Region.
5. Repeat with `triggers: [{"targetRegion": "eu-west-1", "action": "activate", "conditions": [...], "minDelayMinutesBetweenExecutions": 30}]` — same result.
6. Now call UpdatePlan on an existing plan with the same out-of-pair `workflowTargetRegion` / trigger `targetRegion` — observe HTTP 200 and the values stored, while `CreatePlan` with `primaryRegion: "eu-west-1"` on the same plan is refused 400 with `primaryRegion eu-west-1 is not one of the plan's Regions (us-east-1, us-west-2)`.
