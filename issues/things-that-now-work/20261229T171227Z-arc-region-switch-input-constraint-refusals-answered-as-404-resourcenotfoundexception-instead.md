Issue-Source: trace-sweep-divergence
Issue-Trace: arc-region-switch-delete-plan-arn-off-pattern-rejected
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: arc-region-switch-delete-plan-arn-off-pattern-rejected arc-region-switch-list-plan-executions-max-results-range arc-region-switch-list-route53-health-checks-max-results-range
Issue-Shape-Id: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Key: arc-region-switch|GetPlan|4xx->4xx|status
Issue-Key: arc-region-switch|ListPlanExecutions|4xx->4xx|status
Issue-Key: arc-region-switch|ListRoute53HealthChecks|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Trace-Services: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 2d1bc5d3261afba34c74853db7f69bff2aa08daf

# Input-constraint refusals answered as 404 ResourceNotFoundException instead of 400

> _Note: this issue was identified against the code base at commit `2d1bc5d3261afba34c74853db7f69bff2aa08daf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlan

## Description
Three replayed steps, in three read operations, are answered HTTP 404 where AWS answers HTTP 400. All three share one fault: these handlers resolve the plan out of the store BEFORE (or instead of) refusing a request that violates a modelled input constraint, so a request AWS rejects as invalid is reported by the emulator as a missing resource. AWS validates the request's constrained members first; a request that fails validation never reaches the resource lookup, so it is never answered 404.

Cause 1 of 3 — GetPlan.
AWS: Smithy GetPlan.arn -> PlanArn, @required, @pattern ^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})$; GetPlan models ONLY ResourceNotFoundException (404). The recording answers this step with HTTP 400, i.e. the service's input-validation refusal ("1 validation error detected: Value '<arn>' at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — fixed text with the rejected value, the member path `arn` and the model pattern as its variable parts), not the modelled 404. Hypothesis: the step's `arn` fails the PlanArn pattern; the recording itself states only that AWS's status for this request is 400 and the emulator's is 404.
Emulator: HTTP 404 ResourceNotFoundException. services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/get_plan.rs `handle` performs no input-constraint check at all: it settles the store and goes straight to `store.plans.get(&input.arn)`, answering `ResourceNotFoundException { message: crate::state::plan_not_found_message(&input.arn) }` (lines 139-149) for anything not keyed in the store — so an ARN the service should refuse as malformed is reported as a plan that does not exist.
Why: a client cannot tell "you sent me a bad ARN" (400, never retry, fix the argument) from "that plan is gone" (404, a legitimate steady-state answer). Code that treats 404 as "plan absent, create it" or as a terminal-but-expected outcome silently swallows a malformed-request bug, and SDK retry/error classification diverges.
Fix: GetPlan's input validation — the operation's constrained members must be validated and refused with the 400 validation error before the handler touches the plan store.
Traces: arc-region-switch-delete-plan-arn-off-pattern-rejected#task#7.

Cause 2 of 3 — ListPlanExecutions.
AWS: Smithy ListPlanExecutions.maxResults -> ListExecutionsMaxResults @range(min 1, max 100) with @default 100, planArn -> PlanArn @required @pattern; the operation models only AccessDeniedException (403) and ResourceNotFoundException (404). The recorded response for the step probing the maxResults range bound is HTTP 400 — the validation refusal ("1 validation error detected: Value '<n>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" / "...greater than or equal to 1"; the bound words are fixed text, the value comes from the request) — so AWS refuses the out-of-range page size regardless of whether the named plan exists.
Emulator: HTTP 404. services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_plan_executions.rs validates nothing about `maxResults` (its comment asserts a deserialized input is always in range) and reaches `store.plans.get(&input.plan_arn)` (lines 190-197), returning ResourceNotFoundException for a plan ARN not in the store — so the out-of-range request is answered as a missing plan instead of an invalid argument.
Why: a paginating client that passes a bad page size against a plan it does not have (or has deleted) is told the plan is gone rather than that its page size is illegal, so it drops the walk instead of correcting the parameter.
Fix: ListPlanExecutions' input validation ordering — refuse @range/@pattern violations with the 400 validation error before the plan lookup.
Traces: arc-region-switch-list-plan-executions-max-results-range#task#8.

Cause 3 of 3 — ListRoute53HealthChecks.
AWS: Smithy ListRoute53HealthChecks.maxResults -> MaxResults @range(min 1, max 100), arn -> PlanArn @required @pattern, nextToken -> NextToken @length(1..2048); the operation models AccessDeniedException 403, IllegalArgumentException 400, InternalServerException 500 and ResourceNotFoundException 404. The recorded response for the maxResults range step is HTTP 400.
Emulator: HTTP 404. services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_route53_health_checks.rs likewise computes the page size without validating it (lines 185-187) and then answers ResourceNotFoundException from `store.plans.get(&input.arn)` (lines 196-203).
Why: identical to Cause 2 — an invalid page size against an unknown plan reads as a resource problem rather than a request problem, and this operation even models its own 400, so a client that handles IllegalArgumentException/validation for it never sees the refusal.
Fix: ListRoute53HealthChecks' input validation ordering, same as Cause 2.
Traces: arc-region-switch-list-route53-health-checks-max-results-range#task#8.

No open issue covers this: the open arc-region-switch issues concern ListPlanExecutionEvents event fields, StartPlanExecution workflow selection, GetPlanEvaluationStatus lastEvaluationTime, the error CODE used for service-side validation refusals, and GetPlanExecution paging — none of them is about a refusal being answered with the wrong HTTP status class, nor about validation running after the resource lookup.

## Evidence
Replay of simparity-wire-aws-v1, 3 mismatch clusters, all "status: expected 400, got 404":

1) arc-region-switch-delete-plan-arn-off-pattern-rejected#task#7, GetPlan: expected_status 400, actual_status 404.
2) arc-region-switch-list-plan-executions-max-results-range#task#8, ListPlanExecutions: expected_status 400, actual_status 404.
3) arc-region-switch-list-route53-health-checks-max-results-range#task#8, ListRoute53HealthChecks: expected_status 400, actual_status 404.

Source of the 404s (checkout services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/):
  get_plan.rs:139-149 — settle, then `store.plans.get(&input.arn)` -> ResourceNotFoundException(plan_not_found_message); no constraint check precedes it.
  list_plan_executions.rs:180-197 — comment "a deserialized input always carries a page size inside that range", `page_size(Some(input.max_results))`, then `store.plans.get(&input.plan_arn)` -> ResourceNotFoundException.
  list_route53_health_checks.rs:185-203 — `page_size(input.max_results)` with no range check, then `store.plans.get(&input.arn)` -> ResourceNotFoundException.

Model (smithy_query on services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json): GetPlan.arn/ListPlanExecutions.planArn/ListRoute53HealthChecks.arn all target PlanArn (@required, plan-ARN @pattern); ListExecutionsMaxResults @range 1..100 default 100; MaxResults @range 1..100.

## Steps to Reproduce
1. Boot the emulator and point an AWS client at the arc-region-switch endpoint.
2. Cause 1: call GetPlan with an `arn` that violates the PlanArn pattern. The emulator answers 404 ResourceNotFoundException; AWS answers 400 with the validation refusal.
3. Cause 2: call ListPlanExecutions with `maxResults` outside 1..100 and a `planArn` the store does not hold. The emulator answers 404; AWS answers 400 for the out-of-range `maxResults`.
4. Cause 3: call ListRoute53HealthChecks with `maxResults` outside 1..100 and an `arn` the store does not hold. The emulator answers 404; AWS answers 400.
5. Re-replay: arc-region-switch-delete-plan-arn-off-pattern-rejected#task#7, arc-region-switch-list-plan-executions-max-results-range#task#8, arc-region-switch-list-route53-health-checks-max-results-range#task#8.
