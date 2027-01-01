Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-respond-to-auth-challenge-rejects-bad-responses-without-spending-the-session cognito-idp.mfa-setup-session-redeemed-on-a-sibling-app-client-rejected cognito-idp.select-mfa-type-session-answered-through-a-sibling-app-client-rejected cognito-idp.mfa-setup-answer-before-totp-verification-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-respond-to-auth-challenge-rejects-bad-responses-without-spending-the-session|expect_error#13|AssertionError|raise AssertionError(f"expected {code} but the call succeeded: keys {sorted(result)!r}")
Issue-Key: cognito-idp.mfa-setup-session-redeemed-on-a-sibling-app-client-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {sorted(answer)!r}")
Issue-Key: cognito-idp.select-mfa-type-session-answered-through-a-sibling-app-client-rejected|_refused#27|AssertionError|raise AssertionError(f"expected a refusal, but the call answered with keys {sorted(answer)!r}")
Issue-Key: cognito-idp.mfa-setup-answer-before-totp-verification-rejected|_refused#24|AssertionError|raise AssertionError(f"expected a refusal, the call returned keys {sorted(got)!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 694f5b24bc5446b0195cc53f6d1cd45058c7ec27

# cognito-idp: a challenge Session is accepted through a sibling app client and for another username, and a spent MFA_SETUP session still mints a TOTP secret (2 causes)

> _Note: this issue was identified against the code base at commit `694f5b24bc5446b0195cc53f6d1cd45058c7ec27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RespondToAuthChallenge

## Description
Two distinct root causes in the cognito-idp challenge-session surface, both grounded in failing behavioral checks of this run. They are numbered; both must be closed before this issue is submitted.

Context a fixer needs: the RESOLVED issue 20261229T150238Z-cognito-idp-10-net-new-causes-replica-regions.md asked (its Cause 3) for a DEVICE_SRP exchange to COMPLETE through a sibling app client of the same pool and for a SOFTWARE_TOKEN_MFA answer through another app client to be CodeMismatchException rather than the blanket NotAuthorizedException the emulator used to return everywhere. Cause 1 below is the over-correction of that change: the session is now bound to nothing at all, so the two challenge types AWS DOES refuse per app client are completed instead. Its Cause 4 is cause 2 below, which is filed as fixed but fails again in this run with the same assertion. A resolved issue does not cover these failures, which is why they are filed here. The rule AWS applies is per challenge type, not uniform, and a fix must keep all four behaviours: DEVICE_SRP completes on a sibling client; SOFTWARE_TOKEN_MFA on another client of the pool is CodeMismatchException "Invalid code or auth state for the user."; MFA_SETUP and SELECT_MFA_TYPE on another client are NotAuthorizedException "Invalid session for the user."

Cause 1 of 2: a challenge Session is redeemable through an app client that did not open it, and through a USERNAME other than the one it was opened for.
AWS: Smithy models NotAuthorizedException (errorKind client, httpError 403) on RespondToAuthChallenge and AdminRespondToAuthChallenge, with Session a member of both. For the challenge types below the answer must be presented on the app client that opened the session and name the user it was opened for; any other app client of the same pool, and any other USERNAME in ChallengeResponses, is refused with error code NotAuthorizedException and the message "Invalid session for the user." — fixed text with no variable part — and nothing about the user or the session changes:
  - MFA_SETUP (RespondToAuthChallenge, after AssociateSoftwareToken + VerifySoftwareToken on the issuing client's session);
  - SELECT_MFA_TYPE (RespondToAuthChallenge with ANSWER=SOFTWARE_TOKEN_MFA);
  - NEW_PASSWORD_REQUIRED (AdminRespondToAuthChallenge, both the sibling-app-client answer and the answer naming a different USERNAME).
The session survives each refusal: the issuing client then completes the SAME Session and gets AuthenticationResult.
Emulator: each of those answers SUCCEEDS. The sibling client's MFA_SETUP answer returns ['AuthenticationResult', 'ChallengeParameters', 'ResponseMetadata']; the sibling client's SELECT_MFA_TYPE answer returns ['ChallengeName', 'ChallengeParameters', 'ResponseMetadata', 'Session'] and moves the flow on; AdminRespondToAuthChallenge replays the NEW_PASSWORD_REQUIRED session on the second app client / for the second username and returns AuthenticationResult.
Why: the session is the only thing standing between a sign-in in progress and a token. A session leaked to, or guessed by, any other app client of the pool — a public SPA client, say — is enough to finish another user's MFA setup or MFA selection and be issued that user's tokens, and the admin path mints tokens for a user the session was never opened for. A client that branches on NotAuthorizedException "Invalid session for the user." to restart sign-in never restarts.
Fix: session validation in the RespondToAuthChallenge / AdminRespondToAuthChallenge handlers — the session record must carry the app client id that opened it and the user it names, and the handler must compare both against the request for the MFA_SETUP, SELECT_MFA_TYPE and NEW_PASSWORD_REQUIRED branches, leaving the session usable afterwards.
Traces: cognito-idp.mfa-setup-session-redeemed-on-a-sibling-app-client-rejected, cognito-idp.select-mfa-type-session-answered-through-a-sibling-app-client-rejected, cognito-idp.admin-respond-to-auth-challenge-rejects-bad-responses-without-spending-the-session.

Cause 2 of 2: an MFA_SETUP session that a refused answer already consumed is accepted by AssociateSoftwareToken.
AWS: AssociateSoftwareToken takes either an AccessToken or a Session and models NotAuthorizedException (client, httpError 403). A challenge Session is single-use: once RespondToAuthChallenge has answered with it — including when that answer was REFUSED — presenting it again to AssociateSoftwareToken is refused with error code NotAuthorizedException and the message "Invalid session for the user, session can only be used once.", fixed text with no variable part.
Emulator: the same call answers HTTP 200 and returns keys ['ResponseMetadata', 'SecretCode', 'Session'] — a fresh TOTP secret and a new session. Note the preceding refusal in that check is now correct (the premature MFA_SETUP answer is refused NotAuthorizedException "Invalid session for the user."); what the emulator does not do is mark the session spent.
Why: single-use session semantics are what stop a session from being replayed, and here it is replayed on the one call that hands out an authenticator secret: a spent session can still enroll a TOTP authenticator for the user it names.
Fix: the session consumption state shared by the RespondToAuthChallenge and AssociateSoftwareToken handlers — answering a session must mark it spent whether the answer is accepted or refused, and AssociateSoftwareToken must refuse a spent one with that message.
Traces: cognito-idp.mfa-setup-answer-before-totp-verification-rejected.

## Evidence
Cause 1:
- MFA_SETUP session opened on app client A (AssociateSoftwareToken + VerifySoftwareToken) and answered with RespondToAuthChallenge(ClientId=B, ChallengeName=MFA_SETUP, Session=<A's session>): "the call was expected to be refused but returned ['AuthenticationResult', 'ChallengeParameters', 'ResponseMetadata']"; expected ('NotAuthorizedException', 'Invalid session for the user.').
- SELECT_MFA_TYPE session opened on the home client and answered with RespondToAuthChallenge(ClientId=<sibling>, ANSWER=SOFTWARE_TOKEN_MFA): "expected a refusal, but the call answered with keys ['ChallengeName', 'ChallengeParameters', 'ResponseMetadata', 'Session']"; expected ('NotAuthorizedException', 'Invalid session for the user.').
- NEW_PASSWORD_REQUIRED session opened by AdminInitiateAuth on client X for user A, then AdminRespondToAuthChallenge with client Y (and, in the other leg, with USERNAME=user B): "expected NotAuthorizedException but the call succeeded: keys ['AuthenticationResult', 'ChallengeParameters', 'ResponseMetadata']".
Cause 2: after the premature MFA_SETUP answer was correctly refused, AssociateSoftwareToken(Session=<that session>) answered HTTP 200: "expected a refusal, the call returned keys ['ResponseMetadata', 'SecretCode', 'Session']"; expected ('NotAuthorizedException', 'Invalid session for the user, session can only be used once.').

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1a: create a pool with MfaConfiguration=ON and SoftwareTokenMfaConfiguration enabled and two app clients; sign in on client A, pair and verify a TOTP authenticator on the returned MFA_SETUP session, then call RespondToAuthChallenge(ClientId=B, ChallengeName=MFA_SETUP, Session=<A's session>) — it returns tokens instead of NotAuthorizedException "Invalid session for the user."
3. Cause 1b: with MfaConfiguration=OPTIONAL and both SMS and TOTP enabled and no preference, sign in on the home client to get SELECT_MFA_TYPE and answer it through a sibling client — it advances the flow instead of refusing.
4. Cause 1c: AdminCreateUser with a temporary password, AdminInitiateAuth on client X to get NEW_PASSWORD_REQUIRED, then AdminRespondToAuthChallenge with client Y, and again with a different USERNAME — both return AuthenticationResult instead of NotAuthorizedException "Invalid session for the user."
5. Cause 2: open an MFA_SETUP session, answer it with RespondToAuthChallenge before verifying any authenticator (correctly refused), then call AssociateSoftwareToken(Session=<that same session>) — it returns a SecretCode instead of NotAuthorizedException "Invalid session for the user, session can only be used once."
