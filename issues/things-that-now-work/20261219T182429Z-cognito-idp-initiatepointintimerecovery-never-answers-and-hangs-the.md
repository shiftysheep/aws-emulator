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
Issue-Commit: c3854fd526f8c4276ebbe709dc922a6d256cfadd

# cognito-idp: InitiatePointInTimeRecovery never answers and hangs the recovery flow

> _Note: this issue was identified against the code base at commit `c3854fd526f8c4276ebbe709dc922a6d256cfadd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiatePointInTimeRecovery

## Description
One net-new root cause (1 cause). The replay report does NOT list this divergence as owned by any open issue (owned_by is empty), so it is filed here with its own replay key. Related open issue 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md narrates the same behaviour in prose, but its replay pointer does not bind to this fixture step (its Issue-Trace/Issue-Step name the CompleteWebAuthnRegistration step and its Issue-Trace-Ids carry the bare fixture id with no '#task#4' half), so a fixer re-replaying that issue never exercises this step. This issue exists to gate the fix on the step that actually diverges.

Cause 1 of 1: InitiatePointInTimeRecovery returns no HTTP response at all, so the point-in-time recovery flow cannot be driven.
AWS: InitiatePointInTimeRecovery is a synchronous control-plane call. Smithy: InitiatePointInTimeRecovery input InitiatePointInTimeRecoveryRequest {UserPoolId (required, UserPoolIdType, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$), RestoreTimestamp (required, DateType timestamp)}; output InitiatePointInTimeRecoveryResponse.Restoration : RestorationType {RestoreId (RestoreIdType, @length 36..36, pattern ^[0-9a-f]{8}\\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\\b[0-9a-f]{12}$), RestoreStatus (RestoreStatusType), RestoreTimestamp, TriggerTimestamp, RestorePreview}. RestoreStatusType values are PREVIEW_GENERATING, PREVIEW_GENERATED, PREVIEW_CANCELLED, PREVIEW_GENERATION_FAILED, PREVIEW_EXPIRED, RESTORING, RESTORE_COMPLETED, TEMPORARY_INTERNAL_ERROR_SEE_SUPPORT_CASE, AWS_ABORTED; the model documents the initiated recovery as entering PREVIEW_GENERATING and becoming PREVIEW_GENERATED when the preview is ready, then PREVIEW_CANCELLED via CancelPointInTimeRecovery or RESTORING/RESTORE_COMPLETED via StartPointInTimeRecovery. Modelled refusals, each a legitimate alternative outcome, are ConcurrentModificationException (400), FeatureUnavailableInTierException (403), InvalidParameterException (400), LimitExceededException (400), NotAuthorizedException (403), OperationNotEnabledException (400), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500). Exactly one of a 200 carrying Restoration or one of those modelled errors is a valid outcome; no response is not an outcome the model admits.
Emulator: the request is never answered. Replay records no HTTP status at all for the step (actual_status null, 'status: expected , got None') and the fixture burned its entire 600 s budget on this single call ('$: fixture budget 600s spent'). Because no status, error code or body is ever emitted, every downstream step of the cancel-then-restore flow (DescribePointInTimeRecovery, CancelPointInTimeRecovery, StartPointInTimeRecovery, all of which also return Restoration : RestorationType) is unreachable.
Why: a client calling InitiatePointInTimeRecovery blocks until its own socket or SDK timeout rather than receiving a Restoration or a modelled refusal. It therefore cannot learn the RestoreId it needs to describe, cancel or start the recovery, and any code that polls RestoreStatus to a terminal state (PREVIEW_GENERATED, PREVIEW_CANCELLED, RESTORE_COMPLETED) never terminates. A hang is also strictly worse than a refusal for SDK retry logic: an unanswered socket is retried by default, so the caller multiplies the stall instead of surfacing an error, and an operator cannot distinguish 'feature not available on this tier' from 'emulator wedged'.
Fix: the InitiatePointInTimeRecovery handler and the restoration state it writes. The handler must complete synchronously — validating UserPoolId against the modelled pattern and length, resolving the pool, and either persisting a new restoration (RestoreId as a 36-character lowercase hyphenated uuid, RestoreStatus starting in the generating state, RestoreTimestamp echoed from the request, TriggerTimestamp set at initiation) and serialising it as Restoration, or returning one of the modelled errors. The stored restoration must then advance through RestoreStatusType so that the describe/cancel/start handlers can observe and transition it, instead of leaving the request unanswered.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

## Evidence
Cause 1 — fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4, operation InitiatePointInTimeRecovery (service cognito-idp).
Expected: HTTP 200 with a body carrying Restoration : RestorationType (RestoreId, RestoreStatus, RestoreTimestamp, TriggerTimestamp, RestorePreview), or one of the operation's modelled errors with its modelled status (ConcurrentModificationException 400, FeatureUnavailableInTierException 403, InvalidParameterException 400, LimitExceededException 400, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500).
Actual: no response whatsoever. Replay detail verbatim: "status: expected , got None" and "$: fixture budget 600s spent". actual_status = null, expected_status = 0. Divergence key: service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status. affected_count 1, affected = [cognito-idp-point-in-time-recovery-cancel-then-restore#task#4]. stub_path empty (the operation is not an unimplemented stub) and owned_by empty (no open issue carries this replay key).
There is no diverging status code, error code or error message to quote here, because the emulator emitted none — the defect is the absence of any response. The 600 s figure is the fixture's budget, not a requirement; the requirement is that the call answer synchronously.
Replay summary for this run: trace_set_id simparity-wire-aws-v1, emulator_up true, steps_total 3982, steps_passed 3771, steps_mismatched 151, steps_blocked 60, score_pct 94.7, divergence_count 44.

## Steps to Reproduce
1. Create a cognito-idp user pool on a tier where point-in-time recovery is available.
2. Call InitiatePointInTimeRecovery with UserPoolId set to that pool's id (matching ^[\\w-]+_[0-9a-zA-Z]+$) and RestoreTimestamp set to a time inside the pool's recovery window.
3. Observe the response. AWS answers immediately with Restoration{RestoreId (36-char uuid), RestoreStatus PREVIEW_GENERATING, RestoreTimestamp, TriggerTimestamp, RestorePreview}, or refuses with one of the operation's modelled errors. The emulator returns nothing and the connection stays open until the caller's own timeout.
4. Because no RestoreId is ever returned, the follow-on DescribePointInTimeRecovery / CancelPointInTimeRecovery / StartPointInTimeRecovery steps cannot be issued at all.
Replay reproduction: replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore and inspect step task#4.
