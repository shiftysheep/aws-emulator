Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-region-switch.skip-not-started-step-rejected
Issue-Shape-Id: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Key: arc-region-switch.skip-not-started-step-rejected|run#16|AssertionError|assert got == ("ValidationException", "Wait for the step to start before skipping"), (
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Trace-Services: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 2be6886feb14418e9f3600a0ebb79d42fda1b489

# UpdatePlanExecutionStep refuses a skip of a not-yet-started step with IllegalStateException instead of ValidationException

> _Note: this issue was identified against the code base at commit `2be6886feb14418e9f3600a0ebb79d42fda1b489`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePlanExecutionStep

## Description
Cause 1 of 1: the error CODE used to refuse `actionToTake=skip` against a step the execution has not reached is wrong; the message is right.

AWS: with a plan execution paused by a failed step (`executionState: pausedByFailedStep`), asking UpdatePlanExecutionStep to skip a LATER step whose `stepStates[].status` is still `notStarted` is refused as a request-level validation failure: error code `ValidationException` with the message `Wait for the step to start before skipping`. That message is entirely fixed text — it interpolates no step name, execution id or plan ARN. Smithy: UpdatePlanExecutionStep's modelled error set is `AccessDeniedException` (403) and `ResourceNotFoundException` (404) only; `ValidationException` and `IllegalStateException` both reach the wire as framework/common errors for this service (awsJson1_0 / rpcv2Cbor, no `httpError` override, so HTTP 400 for both). The model therefore does not state which one classifies this refusal; recorded behavior shows AWS classifies it as `ValidationException` — the caller asked for an action that is not valid for the step it named, not an action blocked by the execution's lifecycle state. Check `arc-region-switch.skip-not-started-step-rejected` asserts exactly `("ValidationException", "Wait for the step to start before skipping")`.

Emulator: answers `IllegalStateException` with that same message. `StepUpdateOutcome::StepNotStarted` is mapped onto `IllegalStateException` deliberately — the comment above the arm reasons that a step the clock has not reached is "the step's OWN state disallowing the update" and so should be "refused through the same modelled shape as the two state refusals beside it". That reasoning puts it in the same bucket as `ExecutionEnded` and `StepEnded`, which AWS does answer as `IllegalStateException`, but AWS keeps the not-started case in the validation bucket.

Why: a client that distinguishes error codes gets the wrong classification. `IllegalStateException` reads to a caller (and to the retry/branching logic built on it, e.g. the suite's own `_delete_plan_when_idle` loop, which retries precisely on `IllegalStateException`) as "transient — the resource is in a state that will change, retry later", whereas `ValidationException` means "this request is malformed for this target; do not retry it unchanged". An operator tool driving a Region switch will therefore sit in a retry loop over a request that can never succeed as written, and any `except ClientError` handler keyed on `ValidationException` for input-shaped refusals will miss this one entirely.

Fix: the outcome-to-error mapping in the operation's handler — `services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/update_plan_execution_step.rs`, the `StepUpdateOutcome::StepNotStarted` arm. The refusal must keep the same HTTP status and the same fixed message and change only the error code to `ValidationException`; the `ExecutionEnded` and `StepEnded` arms beside it stay `IllegalStateException`. The comment asserting that the three refusals share a shape should be corrected, since it is the thing that produced the wrong code.

Traces: behavioral check `arc-region-switch.skip-not-started-step-rejected`.

Not covered by any open issue: 20261220T155032Z-arc-region-switch-updateplanexecutionstep-wrong-behavior--r2.md concerns a skip aimed at an already-failed EARLIER step destroying a later step's approval window, a different root cause in `apply_step_update`'s `Skip` arm, not the error classification of the not-started outcome.

## Evidence
Check `arc-region-switch.skip-not-started-step-rejected` (mismatch):

```
AssertionError: skipping a step the execution has not reached answered
('IllegalStateException', 'Wait for the step to start before skipping')
```
assertion: `assert got == ("ValidationException", "Wait for the step to start before skipping")`

Expected (AWS): error code `ValidationException`, message `Wait for the step to start before skipping` (all fixed text; no variable parts).
Actual (emulator): error code `IllegalStateException`, message `Wait for the step to start before skipping` (message correct, code wrong).

Everything else in the check passed: the one-minute `timeoutMinutes` really did have to run out before the first gate failed, the execution read `pausedByFailedStep` with `{FirstGate: failed, SecondGate: notStarted}`, the refused skip left the execution unchanged, and skipping the failed gate afterwards moved it to `skipped` and brought `SecondGate` to `pendingApproval`. Only the refusal's code diverges.

Source of the wrong code — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/update_plan_execution_step.rs:221-230:
```
            // A step the clock has not reached is the step's OWN state disallowing the
            // update ... so it is refused through the same modelled shape as the two state
            // refusals beside it, carrying the service's own sentence for it.
            crate::state::StepUpdateOutcome::StepNotStarted => Err(
                UpdatePlanExecutionStepErrorModeled::IllegalStateException(IllegalStateException {
                    message: STEP_NOT_STARTED_REFUSAL.to_string(),
                })
                .into(),
            ),
```
and the message constant it carries, update_plan_execution_step.rs:246-250:
```
/// What a request asking to skip a step the clock has not reached is refused with.
/// Fixed text: it is the sentence the service emits, and it interpolates nothing ...
const STEP_NOT_STARTED_REFUSAL: &str = "Wait for the step to start before skipping";
```

Smithy (com-amazonaws-arcregionswitch-arcregionswitch.json): `UpdatePlanExecutionStep` errors = [AccessDeniedException (403), ResourceNotFoundException (404)]; neither `ValidationException` nor `IllegalStateException` is bound to the operation, so the model does not pick between them and the recorded behavior does.

## Steps to Reproduce
1. Create an IAM role trusted by `arc-region-switch.amazonaws.com`.
2. CreatePlan with two Regions, `recoveryApproach=activePassive`, primaryRegion the non-target Region, and one `activate` workflow with two ManualApproval steps: `FirstGate` (`timeoutMinutes: 1`) then `SecondGate` (`timeoutMinutes: 60`).
3. StartPlanExecution(planArn, targetRegion=<the covered Region>, action="activate"); capture executionId.
4. Poll GetPlanExecution until `executionState` leaves pending/inProgress/pendingManualApproval — after FirstGate's one-minute window it reads `pausedByFailedStep` with `stepStates` `{FirstGate: failed, SecondGate: notStarted}`.
5. Call UpdatePlanExecutionStep(planArn, executionId, stepName="SecondGate", actionToTake="skip", comment="skip ahead").
6. Expected: HTTP 400 with `Error.Code = ValidationException` and `Error.Message = "Wait for the step to start before skipping"`. Actual: the same message under `Error.Code = IllegalStateException`.
