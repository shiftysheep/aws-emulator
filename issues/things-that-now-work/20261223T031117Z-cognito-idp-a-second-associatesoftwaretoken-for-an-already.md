Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge|_totp#11|Timeout|time.sleep(30 - time.time() % 30 + 0.5) # fixed-wait: one use per 30 s TOTP step
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: e51973f6393744cc45ce40b82ee8d92ed8fa9d99

# cognito-idp: a second AssociateSoftwareToken for an already-enrolled user never completes — the unverified-secret SOFTWARE_TOKEN_MFA sign-in flow hangs with no response (60 s harness cap)

> _Note: this issue was identified against the code base at commit `e51973f6393744cc45ce40b82ee8d92ed8fa9d99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateSoftwareToken

## Description
Cause 1 of 1: the flow that associates a SECOND (never verified) authenticator secret for a user already enrolled in and preferring SOFTWARE_TOKEN_MFA, and then answers a fresh sign-in's SOFTWARE_TOKEN_MFA challenge, never produces a response at all.

AWS: AssociateSoftwareToken called with an AccessToken for a user who already has a verified TOTP factor answers in seconds with a NEW SecretCode (Smithy: AssociateSoftwareToken.SecretCode @length min 16, pattern ^[A-Za-z0-9]+$; its modeled errors are ConcurrentModificationException/ForbiddenException/InvalidParameterException/NotAuthorizedException/OperationNotEnabledException/ResourceNotFoundException/SoftwareTokenMFANotFoundException — all synchronous client errors, so the call always terminates). That pending secret does NOT displace the enrolled one until VerifySoftwareToken succeeds for it: AdminRespondToAuthChallenge(ChallengeName=SOFTWARE_TOKEN_MFA) answered with a code derived from the pending secret is refused 400 CodeMismatchException with message "Invalid code received for user" (fixed text; AdminRespondToAuthChallenge models CodeMismatchException httpError 400), AdminGetUser still reports UserMFASettingList ["SOFTWARE_TOKEN_MFA"] and PreferredMfaSetting "SOFTWARE_TOKEN_MFA", and a code from the still-enrolled secret completes the challenge with an AuthenticationResult whose AccessToken GetUser resolves to that same username.

Emulator: recorded behavior only — no response of any kind is produced for this flow; the check is cut off at the harness cap with 'Check timed out after 60.0s'. Because nothing came back, no HTTP status, error code or message can be quoted: the emulator simply never answers, so neither the expected CodeMismatchException refusal nor the successful challenge completion is reached. Hypothesis: the same non-answering wait/lock already reported for the TOTP-replacement flow in open issue 20261216T215422Z-cognito-idp-four-sign-in-token-flows-never.md (Cause 1, trace cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified) — that issue does NOT carry this check or the second-association-without-verification path, so it is filed here.

Why: a client enrolling a replacement authenticator app hangs forever instead of receiving a secret, a CodeMismatchException refusal for the unverified code, or tokens for the enrolled one. A hang is the worst failure mode for a caller: there is no status to branch on and nothing to retry, and the SDK only unblocks on its own socket/attempt timeout.

Fix: the AssociateSoftwareToken handler's path for a user who already holds a verified TOTP factor, and the SOFTWARE_TOKEN_MFA branch of the AdminRespondToAuthChallenge handler that must compare the answer against the ENROLLED secret (not the pending association) — whatever wait or lock in that path prevents a response from being emitted.

Traces: cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge.

## Evidence
Expected (AWS): AssociateSoftwareToken returns a new SecretCode != the enrolled secret; AdminRespondToAuthChallenge(ChallengeName='SOFTWARE_TOKEN_MFA', SOFTWARE_TOKEN_MFA_CODE=<code from the pending secret>) is refused 400 CodeMismatchException "Invalid code received for user"; AdminGetUser still reports UserMFASettingList ['SOFTWARE_TOKEN_MFA'] / PreferredMfaSetting 'SOFTWARE_TOKEN_MFA'; the enrolled secret's code returns an AuthenticationResult and GetUser on its AccessToken names the same user.
Actual (emulator): no response at all — the suite reports 'Error: Check timed out after 60.0s' for cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge, with no status, error code or body produced. The sibling TOTP-replacement check (cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified) fails the same way and is carried by open issue 20261216T215422Z-cognito-idp-four-sign-in-token-flows-never.md, which does not cover this second-association case.

## Steps to Reproduce
1. CreateUserPool; SetUserPoolMfaConfig(MfaConfiguration='OPTIONAL', SoftwareTokenMfaConfiguration={Enabled:true}); CreateUserPoolClient with ALLOW_ADMIN_USER_PASSWORD_AUTH.
2. AdminCreateUser + AdminSetUserPassword(Permanent=true); sign in with AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to get an AccessToken.
3. AssociateSoftwareToken(AccessToken) -> secret A; VerifySoftwareToken with an RFC 6238 code from A (Status SUCCESS); SetUserMFAPreference(SoftwareTokenMfaSettings={Enabled:true,PreferredMfa:true}).
4. Call AssociateSoftwareToken(AccessToken) again -> expect a different secret B, never verified.
5. AdminInitiateAuth again (challenge SOFTWARE_TOKEN_MFA) and AdminRespondToAuthChallenge with a code derived from B -> expect 400 CodeMismatchException 'Invalid code received for user'; then AdminGetUser -> expect the enrolled factor unchanged; then answer a fresh challenge with a code from A -> expect AuthenticationResult tokens.
Observed: the flow never answers; the check is cut off at the 60 s harness cap.
