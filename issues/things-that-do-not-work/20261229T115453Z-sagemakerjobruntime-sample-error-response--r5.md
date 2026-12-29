Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 29ad015cb536801f97a1d914bf3451e5a3e255e2

# The sampling pair's own invented request-value refusal (per-turn payload size) is answered inside the store writer, behind the refusals about what the request names

_Filed: 2026-12-29T11:54:53Z_
_Operation: Sample | Class: error-response_

> _Note: this issue was identified against the code base at commit `29ad015cb536801f97a1d914bf3451e5a3e255e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule for where a refusal it makes up ITSELF — about a request value no modelled constraint says anything about — is answered: after the `JobArn` scope decision and BEFORE the store is locked, "because they are about the request alone and so cannot depend on anything it names". It also states a CENSUS of how many such checks exist: "One operation makes such a check — `UpdateReward` on the size of the score list".

Both statements are wrong about the sampling pair. `Sample` and `SampleWithResponseStream` make a second such check — the per-turn payload-size bound on `Body`, whose target `InferenceRequestBody` declares no `@length` at all, so the bound is entirely this service's own invention, and the crate itself classifies it as "a property of the request the caller sent" rather than a quota. But it is not taken from that one position: it lives inside `append_turn`, i.e. after the store lock is taken and AFTER three refusals that depend on what the request names (the store's trajectory-count admission, the trajectory's sealed status, and the per-trajectory turn count).

So the invented request-value refusal is pre-empted by refusals about stored state, which is the exact inversion the crate's rule exists to prevent:

* an oversized payload sent to a trajectory `CompleteRollout` has already sealed is answered the sealed sentence ("... no further turns can be appended to a completed trajectory.") instead of the body-size sentence, so the caller is told about the trajectory's state and never that its body is what cannot be captured;
* an oversized payload on a pair the store holds nothing under, once the store holds `MAX_TRAJECTORIES`, is answered 402 `ServiceQuotaExceededException` (`TrajectoryQuota`) instead of the 400 `ValidationException` the body-size refusal carries — a different modelled error and a different status for a request that is refusable on its own value alone.

`UpdateReward`'s equivalent invented check (`EMPTY_REWARDS_MESSAGE`) is answered through `own_request_checks`, before the pair is looked up at all, which is what makes the two paths disagree. `SampleWithResponseStream` reaches the same shared path and has the same defect; it is filed once here, on the first operation whose handler calls it.

## Evidence

The census and the rule, in this crate's own ordering module — services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/service/refusal_order.rs:34-41:
```
//! The same order decides the other side of the rule: a refusal this service makes up
//! ITSELF, about values no modelled constraint says anything about, is answered only AFTER
//! the scope decision, because a request the model admits owes no refusal about its own
//! values and the scope of the `JobArn` it carries is then the answer. One operation makes
//! such a check — `UpdateReward` on the size of the score list — and it is taken from the
//! one position the shared rollout resolution takes an operation's own checks from
//! (`crate::state::serve_rollout_trajectory`), so no operation can pre-empt the scope
//! sentence with a requirement of its own invention.
```

The same "one position" stated in the shared rollout resolution — src/state.rs:1247-1255:
```
    // The calling operation's OWN request checks — the ones this service makes about the
    // request's values that the model does not state — are taken from HERE, which is the
    // one position they can be taken from: after the scope of the ARN, because a request
    // the model admits owes no refusal about its own values and the scope of the ARN it
    // carries is then the answer, and before the store is locked, because they are about
    // the request alone and so cannot depend on anything it names.
    if let Some(message) = own_request_checks() {
        return Err(RolloutRefusal::invalid(message));
    }
```
and honoured by `UpdateReward` — src/ops/update_reward.rs:282-285:
```
            || input
                .rewards
                .is_empty()
                .then(|| EMPTY_REWARDS_MESSAGE.to_string()),
```

The second such check, taken from a different position — src/state.rs:588-612, inside `append_turn`, which runs under the store guard taken by `serve_sampling_turn` (src/state.rs:1475-1477 `state.lock().append_turn(request, respond)`):
```
        self.admits_trajectory(&key)
            .map_err(|_bound| AppendRefusal::TrajectoryQuota)?;
        if let Some(existing) = self.trajectories.get(&key) {
            if existing.status != TrajectoryStatus::InProgress {
                return Err(AppendRefusal::Sealed {
                    status: existing.status,
                    completion_status: existing.completion_status,
                }
                .into());
            }
            if existing.turns.len() >= MAX_TURNS_PER_TRAJECTORY {
                return Err(AppendRefusal::TurnQuota.into());
            }
        }
        ...
        let request_bytes = request.request_body.len();
        if request_bytes > MAX_TURN_BODY_BYTES {
            return Err(AppendRefusal::BodyTooLarge {
                bytes: request_bytes,
            }
            .into());
        }
```

That it IS a check about the request's own value, by the crate's own classification — src/state.rs:856-859:
```
    /// `BodyTooLarge` is deliberately NOT one: it is a property of the request the
    /// caller sent, so it is refused as invalid rather than as a quota.
```
and that the model states no such requirement — `smithy_query(query="shape",shape="InferenceRequestBody")`: `{"type": "blob", "sensitive": true, "doc": "Sensitive binary payload containing customer inference data."}` — no `@length` at all, exactly the "values no modelled constraint says anything about" the census is about.

The class difference the inversion produces — src/state.rs:861-866 (`TrajectoryQuota` is a quota, answered as the 402 `ServiceQuotaExceededException`, where `BodyTooLarge` is answered as the 400 `ValidationException`):
```
    pub const fn is_quota(self) -> bool {
        matches!(
            self,
            Self::TurnQuota | Self::TrajectoryQuota | Self::RetainedBytesQuota { .. }
        )
    }
```

Test coverage: the two conditions are each pinned ALONE and never together, so no existing test pins the order between them — tests/all/sampling_refusal_is_rendered_once.rs:142-179 has a "a trajectory sealed as ready" row (`Setup::Sealed`, chat payload) and a separate "a payload larger than one captured turn may retain" row (`Setup::JobOnly`, `vec![b'x'; state::MAX_TURN_BODY_BYTES + 1]`), and tests/all/refused_sampling_leaves_no_trajectory.rs:199-205 sends the oversized payload only to a freshly created job. tests/all/sampling_path_is_shared.rs:236-241 pins that both sampling operations answer the same body-size sentence, which a fix must keep.

## Steps to Reproduce

1. Create a job in the shared directory (the SageMaker control plane's `JobDirectory`) and `POST /sample` with `X-Amzn-SageMaker-Job-Arn` naming it, `X-Amzn-SageMaker-Trajectory-Id: traj-1` and a small OpenAI-style body — the turn is captured.
2. `POST /complete-rollout` with `{"TrajectoryId":"traj-1","Status":"ready"}` to seal the trajectory.
3. `POST /sample` again on the same pair with a body of `state::MAX_TURN_BODY_BYTES + 1` bytes.
4. Observe the 400 carries the sealed sentence (`AppendRefusal::Sealed`, src/state.rs:822-835) and says nothing about the payload size, although the payload size is a refusal about the request's own value that src/service/refusal_order.rs:34-41 and src/state.rs:1247-1252 say is answered before anything the request names is looked up.
5. For the class difference, seed the store with `state::MAX_TRAJECTORIES` trajectories (as tests/all/sampling_refusal_is_rendered_once.rs does with `Setup::AtTrajectoryBound`) and send the same oversized `POST /sample` on a new pair: the answer is 402 `ServiceQuotaExceededException` (`TrajectoryQuota`, src/state.rs:588-589) instead of the 400 `ValidationException` the body-size refusal carries.
