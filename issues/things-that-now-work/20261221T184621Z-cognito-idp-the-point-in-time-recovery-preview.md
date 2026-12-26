Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 67c4fe2824434a35eb4368abbe42b6221e2c33bf

# cognito-idp: the point-in-time recovery preview is never issued, so InitiatePointInTimeRecovery leaves the request open

> _Note: this issue was identified against the code base at commit `67c4fe2824434a35eb4368abbe42b6221e2c33bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiatePointInTimeRecovery

## Description
1 cause.

Cause 1 of 1: InitiatePointInTimeRecovery produces no HTTP response at all for a valid request — the request is still outstanding when the fixture's 600s budget is spent (fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4).

AWS: Smithy (com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService): InitiatePointInTimeRecovery takes UserPoolId (required, UserPoolIdType, @length 1..55, @pattern ^[\\w-]+_[0-9a-zA-Z]+$) and RestoreTimestamp (required, DateType timestamp), and answers 200 with Restoration -> RestorationType { RestoreId (@length 36..36, @pattern ^[0-9a-f]{8}\\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\\b[0-9a-f]{12}$), RestoreStatus (RestoreStatusType: PREVIEW_GENERATING, PREVIEW_GENERATED, PREVIEW_CANCELLED, PREVIEW_GENERATION_FAILED, PREVIEW_EXPIRED, RESTORING, RESTORE_COMPLETED, TEMPORARY_INTERNAL_ERROR_SEE_SUPPORT_CASE, AWS_ABORTED), RestoreTimestamp, TriggerTimestamp, RestorePreview }. RestoreStatus is documented to begin at PREVIEW_GENERATING and become PREVIEW_GENERATED once the preview is ready, and RestoreId is documented as 'the ID of the recovery. Use this ID in requests to describe, start, or cancel the recovery.' Every modelled refusal is likewise a terminal response: InvalidParameterException 400, ResourceNotFoundException 404, OperationNotEnabledException 400, LimitExceededException 400, ConcurrentModificationException 400, FeatureUnavailableInTierException 403, NotAuthorizedException 403, TooManyRequestsException 429, InternalErrorException 500. AWS always answers — with a Restoration or with one of those errors — it never holds the connection open.

Emulator: answers nothing. The replay records actual_status null with detail 'status: expected , got None' and '$: fixture budget 600s spent' — the connection is accepted and the exchange never completes, so there is no success body, no HTTP status, no error code (__type) and no error message. The divergence key is service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status.

Why: a client blocks until its own socket/SDK timeout instead of receiving a response it can branch on, and the whole point-in-time-recovery flow is undriveable: because no RestoreId is ever handed back, DescribePointInTimeRecovery, StartPointInTimeRecovery and CancelPointInTimeRecovery can never be called for that recovery, and the cancel-then-restore sequence stalls at its first step. A hang is strictly worse than a modelled refusal — a caller that handles OperationNotEnabledException or FeatureUnavailableInTierException cleanly cannot handle a response that never arrives.

Fix: the InitiatePointInTimeRecovery handler in the cognito-idp crate (and any recovery-preview state it waits on). The handler must complete the exchange on every path: either return 200 with a Restoration carrying a freshly minted RestoreId, a RestoreStatus of PREVIEW_GENERATING/PREVIEW_GENERATED, the requested RestoreTimestamp and a TriggerTimestamp, recording the recovery in state so the describe/start/cancel operations can resolve it; or return one of the operation's modelled errors with its modelled status, __type and message. No wait on preview generation may be unbounded.

Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

Already-filed note: the replay reports owned_by empty for this cluster, so no open issue is recorded as carrying this fixture/step as its replay key. Several open issues describe a hang of the same operation (20261216T205159Z-cognito-idp-initiatepointintimerecovery-hangs-and-listuserpoolclients-leaks-refused.md, 20261217T034759Z-cognito-idp-initiatepointintimerecovery-never-answers-the-request-hangs.md, 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md, 20261219T103405Z-cognito-idp-2-net-new-causes-updateprovisionedlimit-refuses.md, 20261219T182429Z-cognito-idp-initiatepointintimerecovery-never-answers-and-hangs-the.md, 20261220T203616Z-cognito-idp-2-net-new-causes-forgotpassword-refuses.md, 20261221T113109Z-cognito-idp-setuserpoolsessionconfiguration-enforces-no-managed-login-or.md, 20261221T153402Z-cognito-idp-initiatepointintimerecovery-never-answers-and-the-recovery.md and 20261221T175240Z-cognito-idp-initiatepointintimerecovery-never-answers-hanging-the-cancel.md); none is reported by the replay as owning this cluster's replay key, so it is filed with its own key and they are named here. The operation is clearly still unfixed at this commit: it still never answers.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up: true — /__admin/health answered 200 and the :44191 data listener accepts). 3982 steps total, 3813 passed, 142 mismatched, 27 blocked, 47 divergence clusters, score 95.8%.

Cluster (index 27), cognito-idp-point-in-time-recovery-cancel-then-restore#task#4, operation InitiatePointInTimeRecovery:
  expected: a terminal response as recorded by the fixture (a 200 with Restoration, or a modelled error)
  actual_status: null
  detail: "status: expected , got None" / "$: fixture budget 600s spent (expected None, got None)"
  divergence_key: service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status
  affected: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4 (affected_count 1)
  stub_path: "" (the operation is not an unimplemented stub), owned_by: [] 

Expected vs actual, as requirements:
  Expected: an HTTP response. On success 200 with $.Restoration.RestoreId (36-char UUID form), $.Restoration.RestoreStatus in the modelled enum (PREVIEW_GENERATING then PREVIEW_GENERATED), $.Restoration.RestoreTimestamp echoing the request value and $.Restoration.TriggerTimestamp. On refusal, the modelled status with $.__type and $.message for that error class (e.g. ResourceNotFoundException 404 for an absent user pool, InvalidParameterException 400 for a UserPoolId violating ^[\\w-]+_[0-9a-zA-Z]+$ — fixed text per error class, with the pool id / member name taken from the request).
  Actual: no status line at all, no $.__type, no $.message, no body — the request stayed open until the 600s fixture budget elapsed.

(The generated RestoreId, the pool id and the timestamps differ per run and are not requirements; the requirement is that a response arrives, with the shape and status above.)

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() so the emulator is built and booted from this checkout.
2. Let fixture cognito-idp-point-in-time-recovery-cancel-then-restore run to step task#4: create a user pool, then POST the CognitoIdentityProviderService.InitiatePointInTimeRecovery target with that UserPoolId and a RestoreTimestamp in the past.
3. Observe that the call never completes — no 200 with a Restoration and no modelled error — until the fixture's 600s budget is spent; the cluster is reported as status=0->None with detail '$: fixture budget 600s spent'.
4. Expected: the request returns a terminal response, and the RestoreId it returns can then be used by DescribePointInTimeRecovery / CancelPointInTimeRecovery / StartPointInTimeRecovery in the rest of the fixture.
