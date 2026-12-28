Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 8fd93a0940558574b5e745ba7be5a8412c35d800

# UpdateReward records ClientToken but never honours it, so a retried identical reward submission is refused 400

_Filed: 2026-12-28T00:39:16Z_
_Operation: UpdateReward | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8fd93a0940558574b5e745ba7be5a8412c35d800`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateReward` is modelled `@idempotent` and binds `ClientToken` with `@idempotencyToken`, documented as the identifier "you provide to ensure the idempotency of the request". The handler persists it (`trajectory.update_reward_token = input.client_token.clone()`) and then never reads it anywhere in the crate: admission is decided only by `TrajectoryStatus::admits`, so a retry of the byte-identical submission — same `JobArn`, `TrajectoryId`, `Rewards` and `ClientToken` — is answered `400 ValidationException` with the transition sentence instead of repeating the `200` the first call returned. The persisted `update_reward_token` is therefore write-only state that ensures nothing, and a client retrying after a dropped response is told its scores cannot be recorded even though they already were.

## Evidence

Model (smithy_query query="operation" operation="UpdateReward"): `"ClientToken": {"target": "String", "idempotencyToken": true}` and `"idempotent": true`. Member doc (smithy_query query="doc" shape="UpdateRewardRequest" member="ClientToken"): "A unique, case-sensitive identifier that you provide to ensure the idempotency of the request."

`src/ops/update_reward.rs:301`:
```
                let current = trajectory.status;
                crate::state::admit_lifecycle_transition(current, target, || {
                    crate::state::transition_message(&input.trajectory_id, target, current)
                })
                .map_err(|refused| validation(refused.into_message()))?;
...
                trajectory.rewards = Some(input.rewards.clone());
                trajectory.status = target;
                trajectory.update_reward_token = input.client_token.clone();   // :321
```
The handler's own doc admits the divergence — `src/ops/update_reward.rs:88`:
```
//! The `ClientToken` this operation binds — "a unique, case-sensitive identifier that you
//! provide to ensure the idempotency of the request" — does not exempt a later submission
//! from that: it is recorded with the scores it was submitted under, and a call repeating
//! it still asks a trajectory that has already taken the reward-received transition to take
//! it again, so it is refused with the lifecycle's sentence exactly as a submission under
//! any other identifier, or one carrying other scores, is.
```
`grep -n 'update_reward_token' services/.../src` returns only `src/state.rs:377,397` and `src/ops/update_reward.rs:321` — no read path; the only readers are tests (`tests/all/trajectory_lifecycle.rs:1413,1612,2177`).

Test coverage that pins the current behaviour: `tests/all/trajectory_lifecycle.rs:2709` `a_repeated_reward_submission_is_refused_whatever_identifier_it_carries`, cross-referenced from `tests/all/trajectory_lifecycle.rs:1424`.

## Steps to Reproduce

1. POST /sample for `traj-1` under a created job ARN — 200, one turn captured.
2. POST /complete-rollout `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` — 200.
3. POST /update-reward `{"TrajectoryId":"traj-1","Rewards":[0.5],"ClientToken":"tok-2"}` — 200, rewards stored and `update_reward_token` recorded as `tok-2`.
4. Replay the byte-identical request from step 3 (same `ClientToken: tok-2`, same `Rewards`).
5. Observe `400 ValidationException` "Cannot transition trajectory traj-1 to reward_received from current status: reward_received" — the recorded `update_reward_token` is never compared with the submitted one (`src/ops/update_reward.rs:302-321`).
