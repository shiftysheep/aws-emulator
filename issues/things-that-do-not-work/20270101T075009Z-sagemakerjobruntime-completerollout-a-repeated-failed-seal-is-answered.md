Issue-Source: trace-sweep-divergence
Issue-Trace: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|$
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 21994ca985ce3fda36f9e6b97b5a6a96bfd34a1f

# sagemakerjobruntime CompleteRollout: a repeated `failed` seal is answered 200 instead of the recorded 400 ValidationException transition refusal

> _Note: this issue was identified against the code base at commit `21994ca985ce3fda36f9e6b97b5a6a96bfd34a1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Cause 1 of 1 — CompleteRollout asked to seal a trajectory `failed` when that trajectory is ALREADY in the terminal `failed` status is admitted and answered a success, where the recording refuses it. Fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#2` (the cluster's only member).

AWS: the model (`smithy_query(query="operation", operation="CompleteRollout")` and `smithy_query(query="shape", shape="CompletionStatus,ValidationException")` on `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json`) binds CompleteRollout to POST `/complete-rollout`, `@idempotent`, success 200 with the EMPTY `CompleteRolloutResponse`, input `JobArn` (header `X-Amzn-SageMaker-Job-Arn`), required `TrajectoryId`, `Status` (`CompletionStatus` = `ready` | `failed`, `failed` documented as "Trajectory failed; terminal state, no further processing") and an `@idempotencyToken` `ClientToken`; declared errors include `ValidationException` (400, single required `Message`). The model states NO admission rule for re-entering a status already held, so for the rule itself this is recorded behavior only: the recorded response to the second `failed` seal of the same (JobArn, TrajectoryId) pair is HTTP 400 with an `x-amzn-errortype` header naming the error class and body `{"Message":"Cannot transition trajectory <TrajectoryId> to failed from current status: failed"}`. The FIXED text of that message is `Cannot transition trajectory `, ` to `, ` from current status: `; its VARIABLE parts are the trajectory id taken from the request's own `TrajectoryId`, the wire value of the status the call asks for (`failed`) and the wire value of the status the stored trajectory is in (`failed`). The recorded run shows id `sim2real-probe-sjr-tr-4046a321`; that is that run's value filling the template, not part of the requirement.

Emulator: HTTP 200 with an EMPTY body and NO `x-amzn-errortype` header — replay reports `status: expected 400, got 200`, `$: empty_body (expected {'Message': 'Cannot transition trajectory <id> to failed from current status: failed'}, got {})`, `$headers.x-amzn-errortype: missing`. The handler treats the repeat as an idempotent replay: `services/.../src/ops/complete_rollout.rs:357-373` computes `retries_the_recorded_seal` from `crate::state::repeats_recorded_identifier(trajectory.complete_rollout_token, input.client_token) && trajectory.completion_status == Some(requested)` and hands it to `crate::state::admit_lifecycle_call`, which (`src/state.rs:315-328`) returns `LifecycleCall::Replay` for any call the lifecycle does not admit as long as that flag is set; the handler then returns `CompleteRolloutOutput {}` with the 200 success and writes nothing. So the inadmissible `failed -> failed` transition (`TrajectoryStatus::admits`, `src/state.rs:180-185`, matches only `(InProgress, Ready|Failed)` and `(Ready, RewardReceived)`) is swallowed instead of refused, and the refusal sentence `seal_refusal_message`/`transition_message` (`src/state.rs:194-242`) would already produce is never reached.

Why: a client is told its seal succeeded when AWS rejects it. An orchestrator or trainer that re-asserts a terminal mark (a reconciliation loop, a worker restarting a rollout it believes it failed) gets a 200 and concludes the call it just made took effect, where AWS answers 400 `ValidationException` and names the transition it refused and the status the trajectory is actually in. Error-handling branches keyed on that 400/`ValidationException` never fire, the missing `x-amzn-errortype` header means an SDK cannot classify the response at all, and a caller loses the only signal that distinguishes a seal that was applied from one the lifecycle rejected.

Fix: the operation's handler / the shared lifecycle admission in state — the `ClientToken`-matched `LifecycleCall::Replay` arm reached from `admit_lifecycle_call` must not admit a second `failed` seal of an already-`failed` trajectory; such a call must be refused through the operation's `ValidationException` (400) carrying the transition sentence built from the request's trajectory id, the requested status and the stored status.

Note on already-filed OPEN issues, neither of which covers this and one of which CONTRADICTS it, so a fixer must reconcile them rather than close this blind: `20261230T005913Z-sagemakerjobruntime-2-net-new-causes-a-repeated-failed.md` (a BEHAVIORAL-corpus issue, commit 5bef733) asserts the opposite — that a repeated `failed` mark must be ACCEPTED 200 under the same token and a new token alike — and the `Replay` path described above is what that issue's fix installed; this WIRE fixture records the repeated `failed` seal being refused 400 with the transition sentence, so the two recordings disagree and the emulator cannot satisfy both with a single unconditional rule. `20261229T170028Z-sagemakerjobruntime-completerollout-re-marking-an-already-failed-trajectory.md` is about the WORDING of the `failed -> ready` refusal (status and class already correct there); `20261226T023934Z-sagemakerjobruntime-rollout-lifecycle-refusals-answer-409-conflictexception-instead.md` is about 409 vs 400 on refusals that ARE emitted; `20261228T003916Z-sagemakerjobruntime-updatereward-wrong-behavior.md` is UpdateReward's ClientToken handling.

Traces: sagemakerjobruntime-failed-rollout-seals-trajectory#task#2.

## Evidence
Replay summary: trace_set_id `simparity-wire-aws-v1`, emulator_up true, 11 fixtures replayed, 47 steps, 43 passed, 4 mismatched, 0 blocked, 0 errored, score 91.5%.

Divergence cluster (verdict `mismatch`, key `service=sagemakerjobruntime|CompleteRollout|status=400->200|keys=$,$headers.x-amzn-errortype,status`), fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#2`, affected `["sagemakerjobruntime-failed-rollout-seals-trajectory#task#2"]` (affected_count 1), stub_path empty, owned_by empty:
- expected_status 400, actual_status 200
- `$: empty_body (expected {'Message': 'Cannot transition trajectory sim2real-probe-sjr-tr-4046a321 to failed from current status: failed'}, got {})`
- `$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)`

Expected shape of the message: fixed text `Cannot transition trajectory ` + <TrajectoryId from the request> + ` to ` + <requested CompletionStatus wire value> + ` from current status: ` + <stored trajectory status wire value>. The recorded id `sim2real-probe-sjr-tr-4046a321` is that run's value.

Model: CompleteRollout POST `/complete-rollout`, `@idempotent`, success 200 with empty output; errors include ValidationException (400, required `Message` targeting `FailureReason`, length 0..1024) and ConflictException (409); `CompletionStatus` = {`ready`, `failed`}.

Emulator code for the behavior:
- `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:357-373` — computes `retries_the_recorded_seal` and returns `Ok(CompleteRolloutOutput {})` when `admit_lifecycle_call` yields `LifecycleCall::Replay`.
- `.../src/state.rs:315-328` — `admit_lifecycle_call`: `if current.admits(target) { Apply } else if retries_the_recorded_call { Replay } else { Err(refusal) }`.
- `.../src/state.rs:291-293` — `repeats_recorded_identifier`: true when both tokens are present and equal.
- `.../src/state.rs:180-185` — `TrajectoryStatus::admits` does NOT admit `failed -> failed`.
- `.../src/state.rs:194-204`, `232-242` — `transition_message` / `seal_refusal_message`, the refusal sentence that is never reached for this call.

## Steps to Reproduce
1. Replay fixture `sagemakerjobruntime-failed-rollout-seals-trajectory` against the emulator; the divergence is step `task#2`.
2. By hand: POST `/complete-rollout` with header `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:<region>:<account>:job/<category>/<job-name>` and body `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok>"}` — 200 with an empty body (correct: this is the mark that seals the trajectory `failed`).
3. Repeat the same `failed` seal for the same job/trajectory pair, carrying the SAME `ClientToken` `<tok>`.
   - Observed: 200 with an empty body and no `x-amzn-errortype` header.
   - Expected (recorded): 400 with `x-amzn-errortype` naming the error class and body `{"Message":"Cannot transition trajectory <id> to failed from current status: failed"}`, the id taken from the request and both statuses from the requested `Status` and the stored trajectory status.
4. Confirm the trajectory is otherwise unchanged (a following `UpdateReward` on it is still refused with the `to reward_received from current status: failed` sentence), so the only divergence is that the repeated seal is admitted rather than refused.
