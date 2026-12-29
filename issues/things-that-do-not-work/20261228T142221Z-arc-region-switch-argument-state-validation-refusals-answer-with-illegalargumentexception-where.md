Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-region-switch.create-plan-invalid-region-count-rejected arc-region-switch.list-plan-executions-unissued-next-token-rejected arc-region-switch.skip-not-started-step-rejected
Issue-Shape-Id: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Key: arc-region-switch.create-plan-invalid-region-count-rejected|run#6|AssertionError|assert code == "ValidationException", (
Issue-Key: arc-region-switch.list-plan-executions-unissued-next-token-rejected|run#12|AssertionError|assert got == ("ValidationException", f"Failed to decrypt or deserialize the token: {_FORGED}"), (
Issue-Key: arc-region-switch.skip-not-started-step-rejected|run#16|AssertionError|assert got == ("ValidationException", "Wait for the step to start before skipping"), (
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Trace-Services: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: f36764ec068c7ad9fc84c0b4b99f0337b2f9e324

# Argument/state validation refusals answer with IllegalArgumentException where AWS answers ValidationException (CreatePlan, ListPlanExecutions, UpdatePlanExecutionStep)

> _Note: this issue was identified against the code base at commit `f36764ec068c7ad9fc84c0b4b99f0337b2f9e324`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePlan

## Description
Three behavioral checks fail in the arc-region-switch crate for one shared reason: every refusal of an invalid request argument or an invalid request-against-state combination is serialized as the service-modeled `IllegalArgumentException` (HTTP 400), while real AWS refuses these same requests with the error code `ValidationException` (HTTP 400). The refusal MESSAGES the emulator renders already match AWS word for word; only the error CODE/shape diverges. `ValidationException` is NOT present in this service's Smithy model (smithy_query shape=ValidationException -> "shape 'ValidationException' not found"; the model declares IllegalArgumentException, IllegalStateException, ConflictException, AccessDeniedException, ResourceNotFoundException, InternalServerException), so the wire code AWS actually returns for these refusals is recorded behavior only and the fix has to emit an error whose `__type`/Error.Code is `ValidationException` even though no modeled shape carries it. Three distinct call sites, each needing its own refusal reclassified:

Cause 1 of 3 — CreatePlan, duplicated Region in `regions`.
AWS: recorded behavior only. CreatePlan requires two DISTINCT Regions; `regions` is @length(min 2, max 2) in the model and says nothing about distinctness, so the distinctness rule is service-side. AWS refuses the duplicate pair with code `ValidationException`, HTTP 400, message "There are duplicate regions defined in the plan. Please remove the duplicated regions. " (fixed text, including the trailing space; no variable parts — the offending Region is not named).
Emulator: returns code `IllegalArgumentException` with that same message. services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/create_plan.rs builds `CreatePlanErrorModeled::IllegalArgumentException` from `crate::state::region_pair_violation`, and the handler's own doc comment states the choice deliberately.
Why: a client that catches `ValidationException` (botocore `ClientError` code match, or a typed SDK's ValidationException variant) does not catch this refusal at all and falls through to generic error handling or a retry loop, and the positive-control path (two distinct Regions) is never reached.
Fix: the CreatePlan handler's validation refusal path (and the shared `region_pair_violation`/`uncovered_plan_region_violation` readings behind it) must emit a `ValidationException`-coded 400 rather than the modeled IllegalArgumentException.
Traces: arc-region-switch.create-plan-invalid-region-count-rejected.

Cause 2 of 3 — ListPlanExecutions, a nextToken the service never issued.
AWS: recorded behavior only (the model's ListPlanExecutions declares only AccessDeniedException 403 and ResourceNotFoundException 404, and `nextToken` is an unconstrained String). A token the service never issued is refused with code `ValidationException`, HTTP 400, message "Failed to decrypt or deserialize the token: <nextToken>" — "Failed to decrypt or deserialize the token: " is fixed text and the trailing value is the rejected `nextToken` copied from the request.
Emulator: returns code `IllegalArgumentException` with exactly that message, so the rendered sentence is right and only the code is wrong.
Why: pagination loops that distinguish a malformed/expired page token (ValidationException -> restart the walk) from other 400s cannot classify the refusal, and generic retry wrappers treat the unrecognised code as retryable.
Fix: the ListPlanExecutions token-decode refusal in the operation's handler/pagination validation.
Traces: arc-region-switch.list-plan-executions-unissued-next-token-rejected.

Cause 3 of 3 — UpdatePlanExecutionStep, skipping a step that has not started.
AWS: recorded behavior only (the model's UpdatePlanExecutionStep declares only AccessDeniedException 403 and ResourceNotFoundException 404). Asking to skip a step the execution has not reached (status notStarted, while the execution sits in pausedByFailedStep) is refused with code `ValidationException`, HTTP 400, message "Wait for the step to start before skipping" (entirely fixed text; the step name is not interpolated).
Emulator: returns code `IllegalArgumentException` with that same message.
Why: an orchestration client that skips a failed gate and distinguishes "not yet skippable" (ValidationException) from an access or state fault mis-handles the refusal; the rest of the check — the refused skip leaving the execution untouched, then skipping the failed gate so the second gate starts — never runs.
Fix: the UpdatePlanExecutionStep step-state precondition check in that operation's handler.
Traces: arc-region-switch.skip-not-started-step-rejected.

No open issue covers this: the six open arc-region-switch issues concern ListPlans token semantics, ListPlanExecutionEvents event fields, StartPlanExecution workflow selection, GetPlanEvaluationStatus lastEvaluationTime, ListServiceQuotaWarnings pagination helpers and the plan-not-found sentence — none of them touches the error CODE used for validation refusals.

## Evidence
Check arc-region-switch.create-plan-invalid-region-count-rejected:
  expected: ClientError code == "ValidationException", message == "There are duplicate regions defined in the plan. Please remove the duplicated regions. "
  actual:   AssertionError: CreatePlan with a duplicated Region ('us-west-2' twice) should be rejected with ValidationException, got 'IllegalArgumentException'

Check arc-region-switch.list-plan-executions-unissued-next-token-rejected:
  expected: ("ValidationException", "Failed to decrypt or deserialize the token: forged-page-token-never-issued")
  actual:   ('IllegalArgumentException', 'Failed to decrypt or deserialize the token: forged-page-token-never-issued')

Check arc-region-switch.skip-not-started-step-rejected:
  expected: ("ValidationException", "Wait for the step to start before skipping")
  actual:   ('IllegalArgumentException', 'Wait for the step to start before skipping')

In all three the HTTP status (400) and the message text match AWS; only the error code/shape diverges. Source: services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/create_plan.rs lines 90-101 (extra_errors widening IllegalArgumentException in for "every refusal of an invalid argument this handler makes") and lines 195-200 (the duplicate-Region refusal). Model: smithy_query(query="shape", shape="ValidationException") on com-amazonaws-arcregionswitch-arcregionswitch.json reports the shape is absent, while IllegalArgumentException exists as a client error with httpError 400.

## Steps to Reproduce
1. Boot the emulator and point botocore at the arc-region-switch endpoint.
2. Cause 1: arc.create_plan(name=<valid 1..32 name>, regions=[R, R] (the SAME Region twice), recoveryApproach="activePassive", primaryRegion=R, executionRole=<arn:aws:iam::<acct>:role/...>, workflows=[{"workflowTargetAction": "activate"}]). Read ClientError.response["Error"]["Code"]: it is "IllegalArgumentException"; AWS returns "ValidationException" with the same message.
3. Cause 2: create a plan with two DISTINCT Regions, start and cancel two executions against it, call arc.list_plan_executions(planArn=<arn>, maxResults=1, nextToken="forged-page-token-never-issued"). The code is "IllegalArgumentException"; AWS returns "ValidationException" with message "Failed to decrypt or deserialize the token: forged-page-token-never-issued".
4. Cause 3: create an activePassive plan whose activate workflow has two ManualApproval steps (first with timeoutMinutes=1), start it, wait for the first gate to time out so the execution reads pausedByFailedStep with the second step notStarted, then call arc.update_plan_execution_step(planArn=..., executionId=..., stepName=<second step>, actionToTake="skip", comment="skip ahead"). The code is "IllegalArgumentException"; AWS returns "ValidationException" with message "Wait for the step to start before skipping".
5. Re-replay: arc-region-switch.create-plan-invalid-region-count-rejected, arc-region-switch.list-plan-executions-unissued-next-token-rejected, arc-region-switch.skip-not-started-step-rejected.
