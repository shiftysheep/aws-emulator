Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemakerjobruntime.concurrent-failed-rollout-marks-once
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime.concurrent-failed-rollout-marks-once|run#15|AssertionError|assert not wrong, (
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 244caeca3c3b1c9ba41ea427ac540aa685d22295

# sagemakerjobruntime: a non-admitted rollout lifecycle transition is refused as 409 ConflictException instead of the 400 ValidationException AWS answers

> _Note: this issue was identified against the code base at commit `244caeca3c3b1c9ba41ea427ac540aa685d22295`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Cause 1 of 1: when several CompleteRollout requests race to mark the same trajectory `failed`, the emulator correctly accepts exactly one and refuses the rest, but it reports every losing request through the modelled ConflictException (HTTP 409) rather than through the modelled ValidationException (HTTP 400) that AWS answers for a lifecycle transition the trajectory's current status does not admit. The refusal SENTENCE is already right; only the error class and status code diverge. Failing check: sagemakerjobruntime.concurrent-failed-rollout-marks-once.

AWS: recorded behavior only for the CHOICE of error class. The model (smithy_query(query="operation", operation="CompleteRollout,UpdateReward"), model services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json) declares BOTH {"shape":"ValidationException","errorKind":"client","httpError":400} and {"shape":"ConflictException","errorKind":"client","httpError":409} on CompleteRollout (POST /complete-rollout, success 200) and on UpdateReward (POST /update-reward, success 200), and says nothing about which one a non-admitted lifecycle transition takes. The recorded behavior settles it: such a refusal is HTTP 400 with the error class ValidationException. Its message is the lifecycle-transition sentence, whose FIXED text is `Cannot transition trajectory `, ` to `, ` from current status: ` and whose VARIABLE parts are taken from the request and the emulator's state — the request's own TrajectoryId, the status the call asks the trajectory to move to, and the status the stored trajectory currently holds. No TrajectoryId or status value from a single run is part of the requirement; they only fill that template.

Emulator: each losing concurrent mark is refused as ('ConflictException', 'Cannot transition trajectory <TrajectoryId> to failed from current status: failed') — i.e. HTTP 409 with x-amzn-errortype: ConflictException — where AWS answers HTTP 400 with x-amzn-errortype naming ValidationException and the identical message. The check asserts the error Code of every losing mark and reports all four refusals carrying ConflictException.

Why: a client that branches on the modelled error class takes the wrong branch. An SDK modelled-error match on ValidationException does not fire; a retry policy that treats ConflictException as a contendable conflict worth retrying and ValidationException as a terminal client fault will retry a seal that can never succeed, so a worker that double-marks a rollout spins instead of failing fast. Reconciliation logic distinguishing "I sealed it" from "it was already sealed" by error class cannot work at all.

Fix: the operation's handler — the error constructor the non-admitted-transition refusal is reported through must be the modelled 400 ValidationException rather than the `conflict(...)` wrapper; the sentence produced by the shared admission helper is already correct and must be preserved verbatim. The same wrapper is applied in UpdateReward's handler for the reward_received transition, so both sites must change together (the check also asserts ValidationException for the post-race UpdateReward refusal, which it never reaches because the CompleteRollout assertion fails first).

Related already-filed issues that do NOT cover this check: the open issue 20261226T023934Z-sagemakerjobruntime-rollout-lifecycle-refusals-answer-409-conflictexception-instead.md describes the same mis-classification from the WIRE corpus (fixture sagemakerjobruntime-failed-rollout-seals-trajectory, steps task#3/task#4/task#5) but carries only those wire replay keys and does not carry this behavioral check's replay key; the open issue 20261225T163012Z-sagemakerjobruntime-completerollout-a-repeated-seal-of-an-already.md owns a different divergence (a re-seal under the same ClientToken answered 200 with no refusal at all). Fixing this issue's cause also closes the wire issue's; it is filed here so the behavioral check is re-replayed.

Traces: behavioral check sagemakerjobruntime.concurrent-failed-rollout-marks-once. Emulator code for the behavior: services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:367-370 (`admit_lifecycle_transition(current, target, || seal_refusal_message(...)).map_err(|refused| conflict(refused.into_message()))?`); the matching wrapper in src/ops/update_reward.rs; src/state.rs builds the (correct) sentence via admit_lifecycle_transition / seal_refusal_message / transition_message.

## Evidence
Behavioral suite: 14/15 passed; the single failure is sagemakerjobruntime.concurrent-failed-rollout-marks-once (verdict: mismatch).

Assertion from the replay:
  AssertionError: losing failed marks were refused as [('ConflictException', 'Cannot transition trajectory sim2real-behav-rollout-0d14dd11fb82 to failed from current status: failed'), ('ConflictException', ...), ('ConflictException', ...), ('ConflictException', ...)], expected ValidationException for a transition to failed from current status failed

So of five simultaneous CompleteRollout(Status="failed") calls on one unknown trajectory:
- exactly 1 was accepted (correct),
- the other 4 were refused with Code=ConflictException (HTTP 409); expected Code=ValidationException (HTTP 400).
- The Message of each refusal already matches the required template exactly: fixed text `Cannot transition trajectory `, ` to `, ` from current status: `; variable parts = the request's TrajectoryId, the requested status (`failed`), the stored current status (`failed`). Only the status code and the error class diverge.

The check's earlier assertions passed: before any mark, UpdateReward is correctly refused ResourceNotFoundException with a `Trajectory ... not found for account <account>` message.

Model: both CompleteRollout and UpdateReward declare ValidationException (400) and ConflictException (409); AWS selects the 400 ValidationException for a transition the trajectory's current status does not admit.

## Steps to Reproduce
1. Replay the behavioral check sagemakerjobruntime.concurrent-failed-rollout-marks-once against the emulator; it fails on the error Code of the losing concurrent marks.
2. By hand: pick a job ARN `arn:aws:sagemaker:<region>:<account>:job/AgentRFT/<name>` and a fresh TrajectoryId.
3. POST /complete-rollout with header `X-Amzn-SageMaker-Job-Arn: <that ARN>` and body `{"TrajectoryId":"<id>","Status":"failed"}` — 200, trajectory sealed `failed`.
4. POST /complete-rollout again for the same pair with a DIFFERENT (or absent) ClientToken so the idempotency short-circuit does not apply: `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok2>"}`.
   - Observed: HTTP 409, `x-amzn-errortype: ConflictException`, body `{"Message":"Cannot transition trajectory <id> to failed from current status: failed"}`.
   - Expected: HTTP 400, `x-amzn-errortype` naming ValidationException, with that SAME message.
5. Then POST /update-reward with the same JobArn header and `{"TrajectoryId":"<id>","Rewards":[0.5]}`.
   - Observed: HTTP 409 ConflictException.
   - Expected: HTTP 400 ValidationException with `Cannot transition trajectory <id> to reward_received from current status: failed`.
6. In both cases the response body already matches; only the HTTP status and the error class are wrong.
