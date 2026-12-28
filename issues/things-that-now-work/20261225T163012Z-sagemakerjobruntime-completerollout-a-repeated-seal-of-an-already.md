Issue-Source: trace-sweep-divergence
Issue-Trace: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|$
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: b17fc6fe3c2041a5b7a67d0521518afc70c7595f

# sagemakerjobruntime CompleteRollout: a repeated seal of an already-terminal trajectory is answered 200 instead of refused

> _Note: this issue was identified against the code base at commit `b17fc6fe3c2041a5b7a67d0521518afc70c7595f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Cause 1 of 1: `CompleteRollout` arriving a second time for a trajectory that is already sealed with the terminal status it asks for is short-circuited as an idempotency retry and answered `200` with an empty body, instead of being refused as a transition the lifecycle does not admit. Fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#2`.

AWS: recorded behavior only — the model makes `ClientToken` an `@idempotencyToken` (`smithy_query(query="operation",operation="CompleteRollout")`: `ClientToken` -> `idempotencyToken: true`, `@idempotent` on the operation) but says nothing about a re-seal of an already-terminal trajectory being a no-op. The recording shows the service refusing that call with HTTP `400` and the `ValidationException` the operation declares (`smithy_query(query="operation",operation="CompleteRollout")` lists `{"shape": "ValidationException", "errorKind": "client", "httpError": 400}`), body `{"Message": "Cannot transition trajectory sim2real-probe-sjr-tr-5b9ab23e to failed from current status: failed"}` and the error-type header present. Message template: the fixed text is `Cannot transition trajectory `, ` to `, ` from current status: `; the variable parts are the request's own `TrajectoryId` (`sim2real-probe-sjr-tr-5b9ab23e` in this recording), the `Status` the call asks for (`failed`), and the status the stored trajectory currently holds (`failed`) — the recorded values fill that template, they are not part of it. Hypothesis: the service keys idempotency on the token only for the call that actually took the transition, so a later call repeating the token against a trajectory already in a terminal status is still a new transition request and is refused as one.

Emulator: the step is answered `200` with an EMPTY body and no `x-amzn-errortype` header — replay reports `status: expected 400, got 200`, `$: empty_body (expected {'Message': 'Cannot transition trajectory sim2real-probe-sjr-tr-5b9ab23e to failed from current status: failed'}, got {})`, `$headers.x-amzn-errortype: missing`. The handler tests `Trajectory::is_seal_retry(requested, client_token)` BEFORE the lifecycle predicate and returns an empty success when the trajectory already holds that terminal status, was sealed with that completion status, and the submitted `ClientToken` equals the recorded one — so every repeat of a seal under the same token is swallowed as a retry and the refusal the lifecycle words for it is never reached. The refusal sentence the recording expects is already implemented (`seal_refusal_message`/`transition_message` produce exactly that text); only the branch order keeps it from being answered.

Why: a client that seals a rollout and calls `CompleteRollout` again — a duplicate submit, a replayed queue entry, a second worker marking the same rollout — is told the call succeeded, so no code path keyed on the `400 ValidationException` for an already-sealed trajectory ever runs, and the client cannot tell "I sealed it" from "someone already sealed it". Error-handling and reconciliation logic written against AWS is dead in the emulator, and a test asserting the refusal passes a success instead.

Fix: the operation's handler — the retry short-circuit must not cover a seal of a trajectory already in a terminal status, so the lifecycle predicate decides it and the existing refusal (400 `ValidationException`, with the transition sentence built from the request's `TrajectoryId`, the requested status and the stored status) is what is served; the error-type header follows from serving the modelled error at all.

Note: the open issue `20261220T231056Z-sagemakerjobruntime-completerollout-error-response--r4.md` ("Answer the modelled ConflictException (409) for a seal that conflicts with the trajectory's current status") argues the status CODE for a conflicting re-seal should be 409 rather than 400; it does not cover this step, which diverges because NO refusal is served at all, and the recording shows the refusal served as 400.

Traces: sagemakerjobruntime-failed-rollout-seals-trajectory#task#2.

## Evidence
Replay divergence (verdict `mismatch`, cluster key `service=sagemakerjobruntime|CompleteRollout|status=400->200|keys=$,$headers.x-amzn-errortype,status`):

- Expected status: 400. Actual status: 200.
- Expected body: `{"Message": "Cannot transition trajectory sim2real-probe-sjr-tr-5b9ab23e to failed from current status: failed"}`. Actual body: `{}` (empty_body).
- Expected header `x-amzn-errortype`: present (shaped, not asserted). Actual: missing.

Model: `CompleteRollout` POST `/complete-rollout`, success code 200, errors include `ValidationException` (400) and `ConflictException` (409); `ClientToken` is the operation's `@idempotencyToken`.

Emulator code for the behavior: `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:347-349` returns `Ok(CompleteRolloutOutput {})` when `trajectory.is_seal_retry(...)` holds, ahead of the `!trajectory.status.admits(target)` refusal at `:351-357`; `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:397-401` defines `is_seal_retry`, and `:187-197` / `:225-235` build the refusal sentence the recording expects.

## Steps to Reproduce
1. Replay fixture `sagemakerjobruntime-failed-rollout-seals-trajectory` against the emulator; the divergence is step `task#2`.
2. Equivalently, by hand: POST `/complete-rollout` with header `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:<region>:<account>:job/<category>/<name>` and body `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok>"}` — 200, trajectory sealed `failed`.
3. POST `/complete-rollout` AGAIN with the same JobArn, the same `TrajectoryId`, `"Status":"failed"` and the same `"ClientToken":"<tok>"`.
4. Observed: 200 with an empty body and no `x-amzn-errortype` header.
5. Expected (recorded): 400 with `x-amzn-errortype` naming `ValidationException` and body `{"Message":"Cannot transition trajectory <TrajectoryId> to failed from current status: failed"}`.
