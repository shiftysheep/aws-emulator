Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|UpdateUserPool|4xx->2xx|$
Issue-Key: cognito-idp|UpdateUserPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|UpdateUserPool|4xx->2xx|status
Issue-Key: cognito-idp|DescribeUserPool|2xx->2xx|$.UserPool.UserPoolTier
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|2xx->4xx|$.TokenSession
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|2xx->4xx|$.UserPoolId
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|2xx->4xx|$.UserSessionTracking
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|2xx->4xx|status
Issue-Key: cognito-idp|GetUserPoolSessionConfiguration|2xx->2xx|$.UserSessionTracking
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 0da5ee3097a0158f8b7f642fe10b10cacb311e5a

# cognito-idp: LITE tier downgrade is accepted while session tracking is enabled (4 causes)

> _Note: this issue was identified against the code base at commit `0da5ee3097a0158f8b7f642fe10b10cacb311e5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserPool

## Description
Four distinct causes in the cognito-idp emulator, all on the feature-plan (tier) gate of UpdateUserPool and the user-pool session configuration that depends on it. They are numbered; each must be closed before this issue is submitted.

Cause 1 of 4 — UpdateUserPool moves a pool to the LITE tier even though a feature the LITE plan does not include is still enabled.
AWS: the LITE feature plan does not include user session management, so an UpdateUserPool carrying UserPoolTier=LITE on a pool whose session tracking is ENABLED is refused and the pool keeps its tier. The recorded response is HTTP 400 with body {"__type": "TierChangeNotAllowedException"} and message "The following features need to be disabled for the LITE pricing tier configured: Session Management", and an x-amzn-errortype response header naming the error shape. The message's fixed text is "The following features need to be disabled for the <TIER> pricing tier configured: <feature list>"; its variable parts are the tier name taken from the request's UserPoolTier and the names of the enabled features that block it (here the single feature "Session Management"). Smithy: UpdateUserPool models TierChangeNotAllowedException (client; the model classifies it httpError 403, while the recording for this refusal is 400 — the recorded status is the requirement here) and FeatureUnavailableInTierException; UserPoolTierType = [LITE, ESSENTIALS, PLUS]. The existing open issue 20261229T150238Z-cognito-idp-10-net-new-causes-per-user.md covers the FEATURE NAME this message substitutes for a passwordless first factor and ACR on LITE; it does not cover the session-management gate and does not carry this replay key.
Emulator: the call answers HTTP 200 with an empty body, carries no __type and no x-amzn-errortype, and commits the tier change.
Why: a client that relies on Cognito's feature-plan gating sees a downgrade AWS refuses take effect, so it believes a pool is on LITE while still depending on a feature that plan does not provide; nothing ever tells the operator which feature must be disabled first.
Fix: the tier/feature gate in the UpdateUserPool handler's validation — the enabled-feature set (session tracking among them) must be inspected before the tier is written, and the refusal raised with the modeled error shape and message.
Traces: cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled#task#3.

Cause 2 of 4 — the refused downgrade is persisted, so DescribeUserPool reports the wrong tier.
AWS: DescribeUserPool reports UserPool.UserPoolTier as the last SUCCESSFULLY applied tier; after a refused downgrade that is still the pool's previous tier (ESSENTIALS in the recording). A refused write mutates no state.
Emulator: DescribeUserPool reports UserPoolTier 'LITE' where AWS reports 'ESSENTIALS'.
Why: a client reading a pool back to confirm its plan sees a plan the service never granted, so capability decisions made from that read (which features it may call) are wrong for the pool's actual configuration.
Fix: the UpdateUserPool handler's state write must happen only on the accepted path; DescribeUserPool then projects the unchanged tier. Same family as cause 1 but a separate defect: even once the refusal exists, the write must not have already landed.
Traces: cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled#task#4.

Cause 3 of 4 — SetUserPoolSessionConfiguration is refused with HTTP 400 where AWS accepts it.
AWS: SetUserPoolSessionConfiguration answers HTTP 200 and echoes the configuration it stored: UserPoolId (the pool from the request), UserSessionTracking (the enum value from the request, DISABLED in the recording) and TokenSession.MaxPerUser (the value from the request; UserPoolTokenSessionConfigType.MaxPerUser @range 1..100, default 20). Smithy: SetUserPoolSessionConfiguration input UserPoolId/UserSessionTracking/TokenSession all @required; output UserPoolId, UserSessionTracking, TokenSession.
Emulator: the call answers HTTP 400 and the response carries none of UserPoolId, UserSessionTracking or TokenSession. Hypothesis: because cause 1 already moved the pool to LITE, the handler's tier gate now treats session configuration as unavailable on that pool and refuses the very call that disables it.
Why: disabling session tracking is exactly the remediation AWS's own refusal message asks for, so a client that follows it is locked out — it can neither configure sessions nor reach a state where the tier change is legal.
Fix: the SetUserPoolSessionConfiguration handler and the pool state it writes; the operation must accept a well-formed request for an existing pool and return the stored configuration.
Traces: cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled#task#6.

Cause 4 of 4 — GetUserPoolSessionConfiguration reports session tracking still ENABLED after it was disabled.
AWS: GetUserPoolSessionConfiguration answers 200 with UserSessionTracking equal to the value the last accepted SetUserPoolSessionConfiguration stored — DISABLED in the recording. Smithy: UserSessionTrackingType = [ENABLED, DISABLED]; GetUserPoolSessionConfiguration is @readonly.
Emulator: reports UserSessionTracking 'ENABLED'.
Why: a client cannot observe its own session-tracking write, so it cannot verify that the feature blocking a tier change has been turned off, and any logic that branches on whether sessions are tracked takes the wrong branch.
Fix: the session-configuration state behind SetUserPoolSessionConfiguration and the projection GetUserPoolSessionConfiguration reads. Note this read is wrong independently of cause 3: the value served is not the one the trajectory established.
Traces: cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled#task#9.

## Evidence
All four causes come from replaying fixture cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled of trace set simparity-wire-aws-v1.

Cause 1 — UpdateUserPool, step task#3: status expected 400, got 200; body expected {'__type': 'TierChangeNotAllowedException', 'message': 'The following features need to be disabled for the LITE pricing tier configured: Session Management'}, got {} (empty body); $headers.x-amzn-errortype expected present (shape-asserted), got None.

Cause 2 — DescribeUserPool, step task#4 (200 -> 200): $.UserPool.UserPoolTier expected 'ESSENTIALS', got 'LITE'.

Cause 3 — SetUserPoolSessionConfiguration, step task#6: status expected 200, got 400; $.UserPoolId missing (expected the pool id), $.UserSessionTracking missing (expected 'DISABLED'), $.TokenSession missing (expected {'MaxPerUser': 20}).

Cause 4 — GetUserPoolSessionConfiguration, step task#9 (200 -> 200): $.UserSessionTracking expected 'DISABLED', got 'ENABLED'.

(The pool ids and the literal pool name in the recording are per-run values and are not part of the requirement; the statuses, the error code, the message text and the enum values are.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay cognito-idp-lite-downgrade-refused-while-session-tracking-is-enabled step task#3 — an ESSENTIALS pool with user session tracking ENABLED, then UpdateUserPool with UserPoolTier=LITE. Expect HTTP 400, __type TierChangeNotAllowedException and the 'features need to be disabled for the LITE pricing tier configured: Session Management' message.
3. Cause 2: replay step task#4 (DescribeUserPool straight after the refusal) and read UserPool.UserPoolTier — it must still be ESSENTIALS.
4. Cause 3: replay step task#6 (SetUserPoolSessionConfiguration with UserSessionTracking=DISABLED and TokenSession.MaxPerUser=20) — expect HTTP 200 echoing UserPoolId, UserSessionTracking and TokenSession.
5. Cause 4: replay step task#9 (GetUserPoolSessionConfiguration) and read UserSessionTracking — it must report DISABLED.
