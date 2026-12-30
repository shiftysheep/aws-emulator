Issue-Source: trace-sweep-divergence
Issue-Trace: sagemakerjobruntime-ready-after-failed-mark-refused
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemakerjobruntime-ready-after-failed-mark-refused
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# sagemakerjobruntime CompleteRollout: re-marking an already-failed trajectory ready is refused with an emulator-authored platform-termination sentence instead of AWS's already-failed sentence naming the failure category

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Cause 1 of 1 — CompleteRollout asked to seal a trajectory `ready` when that trajectory is already in the terminal `failed` status. Fixture `sagemakerjobruntime-ready-after-failed-mark-refused`, step `task#2` (same cluster: `task#3`, `task#4`).

AWS: recorded behavior only for the WORDING — the model (`smithy_query(query="operation",operation="CompleteRollout")` and `smithy_query(query="shape",shape="CompletionStatus,ValidationException")` on `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json`) binds `CompleteRollout` to POST `/complete-rollout` (success 200) with input `JobArn` (header `X-Amzn-SageMaker-Job-Arn`), `TrajectoryId`, `Status` (`CompletionStatus`: `ready` — "Trajectory completed successfully; sealed and eligible for reward submission" — and `failed` — "Trajectory failed; terminal state, no further processing") and `ClientToken`; it declares `ValidationException` (400, single required `Message` member) among the errors but says NOTHING about the sentence such a refusal carries, and the model has no failure-category member anywhere on the service's four operations. The recording settles it: the step is answered HTTP 400 with body `{"Message":"Trajectory <TrajectoryId> has already failed (failure category <failure category>)."}`. The FIXED text of that message is `Trajectory `, ` has already failed (failure category `, and the closing `).`; its VARIABLE parts are (a) the trajectory id taken from the request's own `TrajectoryId` and (b) the failure category AWS recorded for that trajectory when the rollout was marked failed. The recorded run shows trajectory id `sim2real-probe-sjr-rt-b02cad57` and failure category `agent_error`; those are that run's values filling the template, not part of the requirement. Hypothesis: the failure category is service-side classification state attached to the failed mark (the model exposes no input member for it), so the emulator has to hold a category on the trajectory when it records a `failed` seal in order to be able to quote it.

Emulator: HTTP 400 with the right status and error class, but a different sentence entirely — replay reports `$.Message: value_mismatch (expected 'Trajectory <id> has already failed (failure category <category>).', got 'Trajectory <id> was terminated by the platform. Contact AWS support with this trajectory id if the issue persists.')`. The emulator substitutes its own two-sentence platform-termination wording for this exact transition and drops the failure category, which it never records at all: `crate::state::seal_refusal_message` branches `if current == TrajectoryStatus::Failed && target == TrajectoryStatus::Ready { platform_termination_message(trajectory_id) }`, and `platform_termination_message` formats the `was terminated by the platform. Contact AWS support with this trajectory id if the issue persists.` text from the trajectory id alone. `Trajectory` holds `status`, `completion_status`, `complete_rollout_token`, turns and rewards — no failure classification — so even the correct fixed text could not be completed today.

Why: the error message is a requirement, and this one carries information no other field does. A client that reports or branches on the refusal of a double-seal (an orchestrator reconciling a rollout it believes failed, a test asserting the refusal, an operator reading the worker log) is told the PLATFORM terminated the rollout and invited to open an AWS support case, when AWS reports that the rollout itself already failed and names the category it failed under (e.g. an agent-side error, which is the caller's own fault to fix). Any consumer parsing the category out of the message gets nothing, and the support-contact instruction sends a user down a path AWS never asks for.

Fix: the operation's handler / its state. In `seal_refusal_message`, the `failed -> ready` branch must produce AWS's already-failed sentence rather than the invented platform-termination one, and the trajectory record written by a `failed` seal must carry the failure category that sentence interpolates, so the message can name it. The generic `Cannot transition trajectory ... from current status: ...` wording used by every other inadmissible transition is unaffected.

Traces: sagemakerjobruntime-ready-after-failed-mark-refused#task#2, #task#3, #task#4.

Already-filed OPEN issues that do NOT cover this: `20261226T023934Z-sagemakerjobruntime-rollout-lifecycle-refusals-answer-409-conflictexception-instead.md` is about the STATUS/error class (409 ConflictException vs 400 ValidationException) of lifecycle refusals and explicitly notes the body already matched — here the status and class are already correct and only `$.Message` diverges; `20261228T003916Z-sagemakerjobruntime-completerollout-wrong-behavior--r2.md` is about `ClientToken` idempotency never being honoured, a different defect on the same handler.

## Evidence
Replay summary: trace_set_id `simparity-wire-aws-v1`, emulator_up true, 11 fixtures, 47 steps, 44 passed, 3 mismatched, 0 blocked, score 93.6%.

Divergence cluster (verdict `mismatch`, key `service=sagemakerjobruntime|CompleteRollout|status=400->400|keys=$.Message`), fixture `sagemakerjobruntime-ready-after-failed-mark-refused`, step `task#2`, also affecting `task#3` and `task#4` (affected_count 3), stub_path empty, owned_by empty:
- expected_status 400, actual_status 400 — status and error class agree.
- detail: `$.Message: value_mismatch (expected 'Trajectory sim2real-probe-sjr-rt-b02cad57 has already failed (failure category agent_error).', got 'Trajectory sim2real-probe-sjr-rt-b02cad57 was terminated by the platform. Contact AWS support with this trajectory id if the issue persists.')`

Expected shape of the message: fixed text `Trajectory ` + <TrajectoryId from the request> + ` has already failed (failure category ` + <failure category recorded for that trajectory> + `).`

Model: `CompleteRollout` POST `/complete-rollout`, success 200, errors include `ValidationException` (400) whose only member is the required `Message` (`FailureReason`, length 0..1024); `CompletionStatus` = {`ready`, `failed`}; no member on any of the four operations names a failure category, so the category is service-side state.

Emulator code for the behavior:
- `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:226-236` — `seal_refusal_message`: `if current == TrajectoryStatus::Failed && target == TrajectoryStatus::Ready { platform_termination_message(trajectory_id) } else { transition_message(...) }`
- `.../src/state.rs:211-216` — `platform_termination_message` formats `"Trajectory {trajectory_id} was terminated by the platform. Contact AWS support with this trajectory id if the issue persists."`
- `.../src/ops/complete_rollout.rs:345-348` — `admit_lifecycle_transition(current, target, || seal_refusal_message(&input.trajectory_id, target, current)).map_err(|refused| validation(refused.into_message()))?`
- `.../src/state.rs:355-404` — `struct Trajectory` carries `status`, `completion_status`, `complete_rollout_token`, turns and rewards, and no failure category to quote.

## Steps to Reproduce
1. Replay fixture `sagemakerjobruntime-ready-after-failed-mark-refused` against the emulator; the divergences are steps `task#2`, `task#3` and `task#4`.
2. By hand: POST `/complete-rollout` with header `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:<region>:<account>:job/<category>/<name>` and body `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok1>"}` to mark the rollout failed (200).
3. POST `/complete-rollout` again for the same job/trajectory pair asking for the other terminal status: `{"TrajectoryId":"<id>","Status":"ready","ClientToken":"<tok2>"}`.
   - Observed: 400 with `{"Message":"Trajectory <id> was terminated by the platform. Contact AWS support with this trajectory id if the issue persists."}`.
   - Expected (recorded): 400 with `{"Message":"Trajectory <id> has already failed (failure category <category>)."}`, the id taken from the request and the category from the failure classification recorded with the failed mark.
4. The HTTP status (400) and the error class (ValidationException) already match; only the message body diverges.
