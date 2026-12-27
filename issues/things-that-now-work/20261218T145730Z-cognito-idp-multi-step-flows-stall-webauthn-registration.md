Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-passkey-registration-list-and-removal
Issue-Step: task#16
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-passkey-registration-list-and-removal cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CompleteWebAuthnRegistration|2xx->4xx|$
Issue-Key: cognito-idp|CompleteWebAuthnRegistration|2xx->4xx|status
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 94bdcd078805ad4f5b26fd070f85363fde16c49b

# cognito-idp: multi-step flows stall — WebAuthn registration challenge is lost and point-in-time recovery never answers

> _Note: this issue was identified against the code base at commit `94bdcd078805ad4f5b26fd070f85363fde16c49b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteWebAuthnRegistration

## Description
Two net-new root causes (2 causes) in which a cognito-idp flow that AWS carries to completion stalls in the emulator: the server-side state a later step depends on is not there when that step runs. Neither cause is listed as owned by an open issue. (Related open issue 20261216T215422Z-cognito-idp-sign-in-and-pool-configuration-rules.md covers OTHER WebAuthn faults — the ES256/RS256 algorithm gate and the relying-party-mismatch message — not the loss of a live registration challenge; it does not cover either cause below.)

Cause 1 of 2: CompleteWebAuthnRegistration refuses a credential for a challenge StartWebAuthnRegistration has just issued.
AWS: StartWebAuthnRegistration returns CredentialCreationOptions carrying a challenge bound to the caller's access token, and the matching CompleteWebAuthnRegistration call registers the passkey and answers HTTP 200 with an empty body (Smithy: CompleteWebAuthnRegistration input AccessToken (required, @sensitive, pattern ^[A-Za-z0-9-_=.]+$) + Credential (required, document); output shape CompleteWebAuthnRegistrationResponse has no members). WebAuthnChallengeNotFoundException (Smithy: httpError 400) is documented as 'thrown when the challenge from StartWebAuthn registration has expired' — i.e. it is reserved for a challenge that is stale or was never issued, not for one still outstanding. In this flow the same user registers more than one passkey, so a second Start/Complete pair in the same session must succeed exactly as the first did.
Emulator: the step answers HTTP 400 with body {"__type": "WebAuthnChallengeNotFoundException", "message": "The challenge does not exist or has expired"} where a 200 with an empty JSON object is required. The error code and the whole message text are fixed strings here — there is no variable part — so the response is wrong in status, code and message. The earlier Start/Complete pair in the same fixture passes, so the challenge is being dropped (or keyed so the second lookup misses) rather than genuinely expiring.
Why: a client cannot register a passkey through the modelled two-call handshake past the first one: every follow-on registration fails with an error AWS only raises for an expired challenge, so passkey enrolment, re-enrolment and the list/remove paths that depend on a second credential are unreachable. The 400 also pushes SDK retry/error handling down a 'start over' path that will fail again.
Fix: the CompleteWebAuthnRegistration handler's challenge lookup and the WebAuthn challenge store written by StartWebAuthnRegistration — a challenge must stay resolvable for the access token that created it until it is consumed or genuinely expires, and must not be invalidated by an earlier completed registration.
Traces: cognito-idp-passkey-registration-list-and-removal#task#16.

Cause 2 of 2: InitiatePointInTimeRecovery never produces a response, so the recovery flow cannot be driven at all.
AWS: InitiatePointInTimeRecovery is a synchronous control-plane call — it takes UserPoolId (required, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$) and RestoreTimestamp (required, timestamp) and answers immediately with Restoration {RestoreId (36-char uuid), RestoreStatus, RestoreTimestamp, TriggerTimestamp, RestorePreview} (Smithy: InitiatePointInTimeRecovery -> InitiatePointInTimeRecoveryResponse.Restoration : RestorationType; errors ConcurrentModificationException, FeatureUnavailableInTierException 403, InvalidParameterException 400, LimitExceededException, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, TooManyRequestsException 429). The recovery then advances through the modelled RestoreStatusType states (PREVIEW_GENERATING -> PREVIEW_GENERATED, then RESTORING -> RESTORE_COMPLETED on StartPointInTimeRecovery, or PREVIEW_CANCELLED on CancelPointInTimeRecovery), so a caller can poll it to a terminal state. Either a Restoration or one of the modelled errors is a valid outcome; no response at all is not.
Emulator: the step never completes — the fixture consumed its entire 600 s budget on it and no HTTP status was ever returned (replay reports 'status: expected , got None' / 'fixture budget 600s spent'). The emulator neither answers the call nor settles the recovery into a status the flow can observe, so every later step of the cancel-then-restore flow is unreachable.
Why: a client calling InitiatePointInTimeRecovery blocks until its own socket or SDK timeout instead of receiving a Restoration (or a modelled refusal such as FeatureUnavailableInTierException for a tier that lacks the feature). Nothing can be cancelled or started, and no code path that waits on RestoreStatus can ever terminate.
Fix: the InitiatePointInTimeRecovery handler and the restoration state it writes — the call must answer synchronously with a Restoration (or a modelled error), and the stored restoration must advance through RestoreStatusType rather than leaving the request unanswered.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

## Evidence
Cause 1 — fixture cognito-idp-passkey-registration-list-and-removal, step task#16, CompleteWebAuthnRegistration: expected HTTP 200 with body {}; got HTTP 400 with {'__type': 'WebAuthnChallengeNotFoundException', 'message': 'The challenge does not exist or has expired'}. Replay detail: "status: expected 200, got 400 | $: value_mismatch (expected {}, got {'__type': 'WebAuthnChallengeNotFoundException', 'message': 'The challenge does not exist or has expired'})". Divergence key service=cognito-idp|CompleteWebAuthnRegistration|status=200->400|keys=$,status.

Cause 2 — fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4, InitiatePointInTimeRecovery: expected a response carrying Restoration; got none. Replay detail: "status: expected , got None | $: fixture budget 600s spent". Divergence key service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status. Replay summary for the run: steps_total 3982, steps_passed 3770, steps_mismatched 152, score_pct 94.7, emulator_up true.

## Steps to Reproduce
Cause 1: create a user pool with WebAuthn enabled and a confirmed user; sign in to obtain an access token; call StartWebAuthnRegistration and CompleteWebAuthnRegistration with the returned challenge (this first pair succeeds); then call StartWebAuthnRegistration again for the same access token and submit the matching credential to CompleteWebAuthnRegistration — AWS answers 200 with an empty body, the emulator answers 400 WebAuthnChallengeNotFoundException 'The challenge does not exist or has expired'. Replay fixture cognito-idp-passkey-registration-list-and-removal, step task#16.

Cause 2: create a user pool on a tier where point-in-time recovery is available, then call InitiatePointInTimeRecovery(UserPoolId=<pool>, RestoreTimestamp=<a time in the pool's retention window>) — AWS returns Restoration{RestoreId, RestoreStatus: PREVIEW_GENERATING, RestoreTimestamp, TriggerTimestamp, RestorePreview} immediately (or a modelled error), while the emulator returns nothing and the call hangs until the caller's timeout; the follow-on CancelPointInTimeRecovery / StartPointInTimeRecovery steps are then unreachable. Replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4.
