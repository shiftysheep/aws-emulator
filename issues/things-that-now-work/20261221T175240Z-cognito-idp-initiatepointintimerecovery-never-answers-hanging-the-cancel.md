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
Issue-Commit: 81b66621a50eb4b69d6402180ae7597a5cd40d36

# cognito-idp InitiatePointInTimeRecovery never answers, hanging the cancel-then-restore flow

> _Note: this issue was identified against the code base at commit `81b66621a50eb4b69d6402180ae7597a5cd40d36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiatePointInTimeRecovery

## Description
1 cause.

Cause 1 of 1: InitiatePointInTimeRecovery produces no HTTP response at all — the request is still open when the fixture's 600s budget is spent.
AWS: Smithy: InitiatePointInTimeRecovery takes UserPoolId (required, UserPoolIdType, @length 1..55, @pattern ^[\\w-]+_[0-9a-zA-Z]+$) and RestoreTimestamp (required, timestamp) and answers with Restoration -> RestorationType (RestoreId, RestoreStatus, RestoreTimestamp, TriggerTimestamp, RestorePreview); RestoreStatus is documented to begin at PREVIEW_GENERATING and move to PREVIEW_GENERATED, from which the caller applies the recovery with StartPointInTimeRecovery or discards it with CancelPointInTimeRecovery. Its modeled refusals (InvalidParameterException 400, ResourceNotFoundException 404, OperationNotEnabledException 400, FeatureUnavailableInTierException 403, LimitExceededException 400, ConcurrentModificationException 400, NotAuthorizedException 403, TooManyRequestsException 429, InternalErrorException 500) are all terminal responses: AWS always answers, either with a Restoration or with one of those errors.
Emulator: returns nothing. The replay records status: expected <terminal response>, got None, with detail '$: fixture budget 600s spent' — the connection is accepted and then never completed, so there is neither a success body nor an error body.
Why: every caller blocks until its own client timeout rather than receiving a response it can branch on, and no point-in-time-recovery flow can be driven past its first step: without a RestoreId the caller cannot describe, start or cancel the recovery. A hang is also strictly worse than a modelled refusal — a client that handles OperationNotEnabledException or FeatureUnavailableInTierException gracefully cannot handle a response that never arrives.
Fix: the InitiatePointInTimeRecovery handler in the cognito-idp crate — it must complete the request on every path, either by returning a Restoration (RestoreId, RestoreStatus PREVIEW_GENERATING/PREVIEW_GENERATED, RestoreTimestamp, TriggerTimestamp) or by returning one of the operation's modelled errors; any wait on recovery-preview state must not be unbounded.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

The replay reports owned_by empty for this cluster, so no open issue carries this fixture/step as its replay key. Several open issues describe a hang of the same operation under other fixtures — 20261216T205159Z-cognito-idp-initiatepointintimerecovery-hangs-and-listuserpoolclients-leaks-refused.md, 20261217T034759Z-cognito-idp-initiatepointintimerecovery-never-answers-the-request-hangs.md, 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md, 20261219T103405Z-cognito-idp-2-net-new-causes-updateprovisionedlimit-refuses.md, 20261219T182429Z-cognito-idp-initiatepointintimerecovery-never-answers-and-hangs-the.md, 20261220T203616Z-cognito-idp-2-net-new-causes-forgotpassword-refuses.md, 20261221T113109Z-cognito-idp-setuserpoolsessionconfiguration-enforces-no-managed-login-or.md and 20261221T153402Z-cognito-idp-initiatepointintimerecovery-never-answers-and-the-recovery.md — none of them covers the cancel-then-restore fixture step recorded here, so it is filed with its own key.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health answered 200 and the data listener accepts; 3982 steps, 142 mismatched).

cognito-idp-point-in-time-recovery-cancel-then-restore#task#4, InitiatePointInTimeRecovery:
  expected_status: a terminal response (the fixture's recorded step), actual_status: null
  detail: "status: expected , got None" / "$: fixture budget 600s spent (expected None, got None)"
  divergence_key: service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status

No response line, no error code and no error message were produced — the 600s fixture budget elapsed with the request outstanding. Every later step of the flow (describe/cancel/start of the recovery) is unreachable because no RestoreId is ever issued.

## Steps to Reproduce
1. git_clone() then replay_wire_corpus() against the built emulator.
2. Replay cognito-idp-point-in-time-recovery-cancel-then-restore and let it reach task#4: create a user pool, then call InitiatePointInTimeRecovery with that UserPoolId and a RestoreTimestamp.
3. Observe that the call never returns — no 200 with a Restoration and no modelled error — until the fixture's 600s budget is spent.
