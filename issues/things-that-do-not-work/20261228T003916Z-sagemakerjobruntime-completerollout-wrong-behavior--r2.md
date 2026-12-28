Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 8fd93a0940558574b5e745ba7be5a8412c35d800

# CompleteRollout records ClientToken but never honours it, so a retried identical seal is refused 400 instead of replaying

_Filed: 2026-12-28T00:39:16Z_
_Operation: CompleteRollout | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8fd93a0940558574b5e745ba7be5a8412c35d800`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CompleteRollout` is modelled `@idempotent` and binds `ClientToken` with `@idempotencyToken`, documented as the identifier "you provide to ensure the idempotency of the request". The handler persists that identifier onto the trajectory (`trajectory.complete_rollout_token = input.client_token.clone()`), but nothing in the crate ever READS it: the only consumers of the field in `src/` are the write itself and `Trajectory::new`'s initialiser. The admission decision is taken purely from the stored lifecycle status, so a caller that retries the byte-identical request — same `JobArn`, same `TrajectoryId`, same `Status`, same `ClientToken` — is answered `400 ValidationException` with the transition sentence rather than the `200` the first call got. The identifier therefore ensures nothing, which is the opposite of what the member it is bound to is documented to do, and the stored `complete_rollout_token` field is write-only dead state. A client that times out on the network and retries under the token the SDK generated for exactly that purpose is told its rollout cannot be sealed.

## Evidence

Model (smithy_query query="operation" operation="CompleteRollout"): `"ClientToken": {"target": "String", "idempotencyToken": true}` and `"idempotent": true`. Member doc (smithy_query query="doc" shape="CompleteRolloutRequest" member="ClientToken"): "A unique, case-sensitive identifier that you provide to ensure the idempotency of the request."

Handler stores it and never consults it — `src/ops/complete_rollout.rs:345`:
```
                crate::state::admit_lifecycle_transition(current, target, || {
                    crate::state::seal_refusal_message(&input.trajectory_id, target, current)
                })
                .map_err(|refused| validation(refused.into_message()))?;

                trajectory.status = target;
                trajectory.completion_status = Some(requested);
                trajectory.complete_rollout_token = input.client_token.clone();   // :352
```
The admission predicate reads only the status — `src/state.rs:174`:
```
    pub const fn admits(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::InProgress, Self::Ready | Self::Failed) | (Self::Ready, Self::RewardReceived)
        )
    }
```
and the crate states the divergence in its own words — `src/state.rs:169`:
```
    /// A repeated call asks for no transition the lifecycle has left to take, so it is
    /// refused here like any other — the `@idempotencyToken` each of the two operations
    /// binds is recorded with the transition it was made under and does not exempt a later
    /// call from this predicate.
```
The stored field is documented as merely recorded — `src/state.rs:372`:
```
    /// The `ClientToken` of the `CompleteRollout` call that sealed it, recorded with the
    /// seal as the identifier that mark was made under.
    pub complete_rollout_token: Option<String>,
```
`grep -n 'complete_rollout_token' services/.../src` returns only `src/state.rs:374,396`, `src/state.rs:2332` (a test) and `src/ops/complete_rollout.rs:352` — no read path.

Test coverage that pins the current behaviour: `tests/all/trajectory_lifecycle.rs:2223` row `case: "a ready seal repeated under its own identifier"` with `recorded_token: Some(RECORDED_TOKEN)`, `asks_for: Some("ready")`, `token: Some(RECORDED_TOKEN)` asserted at `tests/all/trajectory_lifecycle.rs:2391` as `(400, "ValidationException", seal_refusal_sentence(...))`. Its stated reason (`tests/all/trajectory_lifecycle.rs:2339`) quotes the same ClientToken sentence and then reasons past it: "a later call repeating it is still a request to take a transition already taken, so it is refused exactly as a later seal under any other identifier is."

## Steps to Reproduce

1. POST /sample with headers `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:us-east-1:000000000000:job/<category>/run-1` and `X-Amzn-SageMaker-Trajectory-Id: traj-1` and a JSON payload — 200, one turn captured.
2. POST /complete-rollout with the same job-ARN header and body `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` — 200, `complete_rollout_token` recorded as `tok-1`.
3. Replay the byte-identical request from step 2 (same `ClientToken: tok-1`, same `Status: ready`), as an SDK retry would.
4. Observe `400 ValidationException` with "Cannot transition trajectory traj-1 to ready from current status: ready" — the recorded `ClientToken` is never compared against the one submitted (`src/ops/complete_rollout.rs:345-352`).
