Issue-Source: trace-sweep-divergence
Issue-Trace: storagegateway-tape-pool-resource-not-found-errors
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: storagegateway-tape-pool-resource-not-found-errors
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway|RemoveTagsFromResource|4xx->4xx|$.error.errorCode
Issue-Key: storagegateway|RemoveTagsFromResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Trace-Services: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Commit: c4902906fab6c184bef3dcc28153e11bd2a8533d

# Storage Gateway RemoveTagsFromResource refuses an unknown tape pool with unmodeled PoolNotFound

> _Note: this issue was identified against the code base at commit `c4902906fab6c184bef3dcc28153e11bd2a8533d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RemoveTagsFromResource

## Description
One cause, in the tape-pool refusal path of `RemoveTagsFromResource` (service `storagegateway`).

Cause 1 of 1: a tapepool ARN that names no existing custom tape pool is refused with an error code the service's own model does not define, and with a constant message that carries nothing from the request (fixture `storagegateway-tape-pool-resource-not-found-errors`, step `task#4`).

  AWS: Smithy: `RemoveTagsFromResource` (input `ResourceARN` @required @length 50..500, `TagKeys` @required list; output `ResourceARN`) declares exactly two errors, `InternalServerError` (HTTP 500) and `InvalidGatewayRequestException` (HTTP 400, members `message` and `error` -> `StorageGatewayError{errorCode: ErrorCode, errorDetails}`). The shipped `ErrorCode` enum (smithy_query shape `ErrorCode`) carries no tape-pool not-found member at all — it lists `GatewayNotFound`, `VolumeNotFound`, `SnapshotNotFound`, `TapeCartridgeNotFound`, … and the generic `InvalidParameters` — and `PoolNotFound` is not among its values. The recording shows AWS answering HTTP 400 `InvalidGatewayRequestException` with `error.errorCode` = `InvalidParameters` and message "<ResourceARN> is not a valid tape pool": the fixed text is " is not a valid tape pool", and the leading value is the request's own `ResourceARN` member reproduced verbatim (its region, account and pool id vary per environment and are not part of the requirement). So a tapepool ARN naming no pool is classified by AWS as a bad parameter, not as a resource-kind-specific not-found.

  Emulator: HTTP 400 with `$.error.errorCode` = `PoolNotFound` — a value absent from the model's `ErrorCode` enum — and `$.message` = "The specified pool was not found.", a constant sentence that omits the ARN entirely. Replay reports `$.error.errorCode: value_mismatch (expected 'InvalidParameters', got 'PoolNotFound')` and `$.message: value_mismatch`.

  Why: `error.errorCode` is the discriminator a Storage Gateway client branches on. A client matching the modeled `InvalidParameters` falls through to a generic/unknown-failure path on `PoolNotFound`, so a plainly-bad-ARN untagging attempt is not recognised as a parameter error and is retried or escalated instead of corrected; and because the message is a constant, a caller untagging several ARNs in a batch cannot tell which `ResourceARN` was rejected.

  Fix: the tape-pool refusal shared by this service's tagging paths — the untag handler's pool lookup must raise the `InvalidParameters` refusal with the ARN-interpolated message instead of the pool-specific not-found helper, while the gateway and file-share branches keep their own kind's codes. Note the open issue `20261211T215245Z-storagegateway-storage-gateway-listtagsforresource-misreports-tape-pool-tags-and.md` reports the SAME wrong refusal on `ListTagsForResource` and carries that operation's replay keys only; it does NOT cover this step, so `RemoveTagsFromResource` must be closed and re-replayed on its own key.

  Traces: `storagegateway-tape-pool-resource-not-found-errors#task#4`.

## Evidence
Replay of trace set `simparity-wire-aws-v1` against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 185 steps, 98 passed, 5 divergence clusters).

Fixture `storagegateway-tape-pool-resource-not-found-errors`, step `task#4`, operation `RemoveTagsFromResource`, verdict mismatch, expected status 400, actual status 400:
  `$.error.errorCode: value_mismatch (expected 'InvalidParameters', got 'PoolNotFound')`
  `$.message: value_mismatch (expected 'arn:aws:storagegateway:us-west-2:000000000000:tapepool/pool-FFFFFFFFFFFFFFFFF is not a valid tape pool', got 'The specified pool was not found.')`

Requirement vs per-run values: the required status is 400, the required `error.errorCode` is `InvalidParameters`, and the required message is "<ResourceARN> is not a valid tape pool" — the fixed text " is not a valid tape pool" plus the request's `ResourceARN` value. The region, account id and pool id shown above are the recorded run's values filling that template, not literals to hard-code.

Model evidence: smithy_query operation `RemoveTagsFromResource` and shape `ErrorCode` on services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json — `ErrorCode` has 64 members and none is `PoolNotFound`. Code citation: services/service-com-amazonaws-storagegateway-storagegateway-20130630/src/state/tape_pools.rs lines 119-133 (`ERROR_CODE_POOL_NOT_FOUND` / `tape_pool_not_found()`, built from the generic `resource_not_found(<code>, <noun>)` helper).

## Steps to Reproduce
1. Boot the storagegateway emulator built from this checkout.
2. Replay fixture `storagegateway-tape-pool-resource-not-found-errors` to step `task#4`: call `RemoveTagsFromResource` with a syntactically valid `arn:aws:storagegateway:<region>:<account>:tapepool/<pool-id>` ARN that names no existing custom tape pool, and any `TagKeys` list.
3. Observe HTTP 400 with `error.errorCode` = `PoolNotFound` and message "The specified pool was not found.", instead of `error.errorCode` = `InvalidParameters` with message "<the ResourceARN you passed> is not a valid tape pool".
