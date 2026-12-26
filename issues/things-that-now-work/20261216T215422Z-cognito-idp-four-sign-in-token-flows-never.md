Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.confirm-sign-up-session-signs-the-user-in-once cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified cognito-idp.web-authn-chosen-at-select-challenge-completes-with-tokens
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.confirm-sign-up-session-signs-the-user-in-once|_await_code#32|Timeout|time.sleep(2)
Issue-Key: cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected|_await_code#32|Timeout|time.sleep(2)
Issue-Key: cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint|_poll_endpoint#22|Timeout|time.sleep(2)
Issue-Key: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified|_totp#11|Timeout|time.sleep(30 - time.time() % 30 + 0.5) # fixed-wait: one use per 30 s TOTP step
Issue-Key: cognito-identity-provider|RespondToAuthChallenge|NotImplemented
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp: four sign-in/token flows never complete (60 s hang), and RespondToAuthChallenge with ChallengeName=WEB_AUTHN is a NotImplemented stub (2 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RespondToAuthChallenge

## Description
Cause 1 of 2: four flows never answer inside the harness budget.
AWS: each of these flows completes in seconds — ConfirmSignUp with the sign-up Session signs the user in once (and the same session cannot be reused by another user), the /oauth2/revoke rotation scenario answers, and a replaced TOTP secret is rejected once the new secret is verified.
Emulator: recorded behavior only — the checks produce no response at all and are cut off at the harness cap: 'Check timed out after 60.0s'. Nothing was returned, so no status or error code can be quoted; the flows simply never finish.
Why: a client driving auto-sign-in after ConfirmSignUp, token rotation through the revoke endpoint, or a TOTP replacement hangs instead of receiving a response or a refusal — the worst failure mode for a caller, since there is nothing to retry on.
Fix: the handlers behind those flows (ConfirmSignUp's auto-sign-in session path, the /oauth2/revoke + token-rotation path, and the AssociateSoftwareToken/VerifySoftwareToken replacement path) — whatever wait or lock prevents them from answering.
Traces: cognito-idp.confirm-sign-up-session-signs-the-user-in-once, cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected, cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint, cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified.

Cause 2 of 2: answering a WEB_AUTHN challenge is unimplemented.
AWS: RespondToAuthChallenge with ChallengeName=WEB_AUTHN and the assertion in ChallengeResponses completes sign-in and returns an AuthenticationResult (Smithy: RespondToAuthChallenge.ChallengeName -> ChallengeNameType enum; the operation's errors are all 4xx client errors — NotImplemented is not among them).
Emulator: ClientError (NotImplemented) 'operation RespondToAuthChallenge with ChallengeName=WEB_AUTHN is scaffolded but not implemented in this emulator'.
Why: passkey sign-in chosen at SELECT_CHALLENGE cannot complete at all, and the caller sees a non-modeled error code.
Fix: the RespondToAuthChallenge handler's WEB_AUTHN branch. The open issue 20261214T131639Z-cognito-idp-3-net-new-causes-a-consumed.md names the InitiateAuth USER_AUTH/WEB_AUTHN stub; this is the RespondToAuthChallenge side, which that issue does not carry.
Traces: cognito-idp.web-authn-chosen-at-select-challenge-completes-with-tokens.

## Evidence
Cause 1: 'Error: Check timed out after 60.0s' for confirm-sign-up-session-signs-the-user-in-once, confirm-sign-up-with-another-users-sign-up-session-rejected, deep-cognito-idp-2-token-rotation-revoke-endpoint and replaced-totp-secret-rejected-after-new-secret-verified — no response was produced. Cause 2: botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the RespondToAuthChallenge operation: operation RespondToAuthChallenge with ChallengeName=WEB_AUTHN is scaffolded but not implemented in this emulator.

## Steps to Reproduce
1. SignUp a user on a pool with auto-sign-in, ConfirmSignUp with the returned Session, and attempt the follow-on sign-in — the flow never answers within 60 s (likewise the replay of that session as another user). 2. Drive the refresh/revoke rotation scenario against /oauth2/revoke — no answer within 60 s. 3. Verify a TOTP secret, replace it, verify the replacement, and attempt the old secret — no answer within 60 s. 4. InitiateAuth USER_AUTH, pick WEB_AUTHN at SELECT_CHALLENGE and call RespondToAuthChallenge(ChallengeName='WEB_AUTHN', ...) — NotImplemented.
