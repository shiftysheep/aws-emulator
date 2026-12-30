Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-get-user-auth-factors-in-replica-region-rejected cognito-idp.delete-user-in-secondary-replica-region-rejected cognito-idp.get-device-in-inactive-replica-region-rejected-until-activated cognito-idp.get-tokens-from-refresh-token-in-inactive-replica-rejected cognito-idp.get-user-auth-factors-in-inactive-replica-region-rejected-until-activated cognito-idp.get-user-on-inactive-replica-rejected-until-active cognito-idp.global-sign-out-in-inactive-replica-region-rejected-until-activated cognito-idp.list-webauthn-credentials-in-inactive-replica-region-rejected cognito-idp.set-user-settings-in-replica-region-rejected cognito-idp.user-pool-replica-lifecycle cognito-idp.user-pool-replica-update-lifecycle cognito-idp.device-srp-answer-through-another-pools-app-client-rejected cognito-idp.device-srp-exchange-completes-through-a-sibling-app-client cognito-idp.software-token-mfa-session-answered-through-a-sibling-app-client-rejected cognito-idp.respond-to-auth-challenge-answered-with-the-spent-initiate-session-rejected cognito-idp.mfa-setup-answer-before-totp-verification-rejected cognito-idp.admin-password-challenge-name-on-a-select-challenge-session-rejected cognito-idp.admin-select-challenge-password-srp-answer-without-srp-a-rejected cognito-idp.unsigned-admin-initiate-auth-rejected cognito-idp.tracked-sessions-of-a-disabled-user-stay-revoked-after-reenable-rejected cognito-idp.new-password-answer-overwrites-a-set-required-attribute cognito-idp.new-password-answer-writing-an-attribute-the-client-cannot-write-rejected cognito-idp.change-password-without-previous-sets-a-passwordless-users-first-password
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-get-user-auth-factors-in-replica-region-rejected|_error_of#31|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: cognito-idp.delete-user-in-secondary-replica-region-rejected|_refused#29|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cognito-idp.get-device-in-inactive-replica-region-rejected-until-activated|_refusal#30|AssertionError|raise AssertionError(f"expected the call to be refused; it answered keys {sorted(answer)!r}")
Issue-Key: cognito-idp.get-tokens-from-refresh-token-in-inactive-replica-rejected|_refusal#36|AssertionError|raise AssertionError(f"the call was expected to be refused but returned keys {sorted(answer)!r}")
Issue-Key: cognito-idp.get-user-auth-factors-in-inactive-replica-region-rejected-until-activated|_refusal#25|AssertionError|raise AssertionError(f"expected the call to be refused; it answered keys {sorted(answer)!r}")
Issue-Key: cognito-idp.get-user-on-inactive-replica-rejected-until-active|_refused#25|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: cognito-idp.global-sign-out-in-inactive-replica-region-rejected-until-activated|_refused#33|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: cognito-idp.list-webauthn-credentials-in-inactive-replica-region-rejected|_error_of#34|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: cognito-idp.set-user-settings-in-replica-region-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: cognito-idp.user-pool-replica-lifecycle|run#16|AssertionError|assert status == "INACTIVE", (
Issue-Key: cognito-idp.user-pool-replica-update-lifecycle|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s, last value={value!r}")
Issue-Key: cognito-idp.device-srp-answer-through-another-pools-app-client-rejected|run#35|AssertionError|assert got == _REFUSED, (
Issue-Key: cognito-identity-provider|RespondToAuthChallenge|NotAuthorizedException
Issue-Key: cognito-idp.software-token-mfa-session-answered-through-a-sibling-app-client-rejected|run#33|AssertionError|assert crossed == ("CodeMismatchException", "Invalid code or auth state for the user."), (
Issue-Key: cognito-idp.respond-to-auth-challenge-answered-with-the-spent-initiate-session-rejected|run#20|AssertionError|assert stale == ("NotAuthorizedException", "Invalid session provided for the user."), (
Issue-Key: cognito-idp.mfa-setup-answer-before-totp-verification-rejected|_refused#24|AssertionError|raise AssertionError(f"expected a refusal, the call returned keys {sorted(got)!r}")
Issue-Key: cognito-idp.admin-password-challenge-name-on-a-select-challenge-session-rejected|run#12|AssertionError|assert named_password == ("InvalidParameterException", "Challenge type not supported."), (
Issue-Key: cognito-idp.admin-select-challenge-password-srp-answer-without-srp-a-rejected|run#12|AssertionError|assert got == expected, f"PASSWORD_SRP without SRP_A answered {got!r}, expected {expected!r}"
Issue-Key: cognito-idp.unsigned-admin-initiate-auth-rejected|run#18|AssertionError|assert got == (400, "MissingAuthenticationTokenException", "Missing Authentication Token"), (
Issue-Key: cognito-idp.tracked-sessions-of-a-disabled-user-stay-revoked-after-reenable-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, but the call answered with keys {sorted(out)!r}")
Issue-Key: cognito-idp.new-password-answer-overwrites-a-set-required-attribute|run#19|AssertionError|assert issued.get("name") == RENAMED_TO, f"the issued ID token carries name {issued.get('name')!r}"
Issue-Key: cognito-idp.new-password-answer-writing-an-attribute-the-client-cannot-write-rejected|_refused#13|AssertionError|raise AssertionError(f"expected a refusal, but the call answered with keys {sorted(answer)!r}")
Issue-Key: cognito-idp.change-password-without-previous-sets-a-passwordless-users-first-password|run#37|AssertionError|assert before == ("InvalidParameterException", "Invalid input given"), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# cognito-idp: 10 net-new causes — replica Regions serve calls they must refuse, the replica status machine never settles, and challenge-session/NEW_PASSWORD handling diverges

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminGetUserAuthFactors

## Description
Ten distinct root causes in the cognito-idp emulator, all grounded in failing behavioral checks of this suite. They are numbered; each must be closed before this issue is submitted. Related but NOT covering issues: 20261208T134020Z-cognito-idp-an-active-replica-region-accepts-deleteuserattributes.md and 20261219T213048Z-cognito-idp-2-net-new-causes-revoketoken-is.md each carry one single replica operation (DeleteUserAttributes, RevokeToken, token-based device calls); the operations below are not in them.

Cause 1 of 10 — a secondary replica Region serves user-facing operations instead of refusing them.
AWS: Smithy models OperationNotEnabledException (client, httpError 400) on AdminGetUserAuthFactors, GetUser, GetUserAuthFactors, GlobalSignOut, GetDevice, ListWebAuthnCredentials, GetTokensFromRefreshToken, SetUserSettings and DeleteUser; its doc says "This exception is thrown when an operation is not available in the current region or for the current user pool configuration. This can occur when attempting to perform operations that are not supported in secondary replica regions." A user pool replicated into a second Region with CreateUserPoolReplica mirrors the user directory there, but these operations are refused in that Region with HTTP 400 OperationNotEnabledException and the fixed message "This operation is not enabled in this region for this User Pool" (no variable parts), whether the replica is INACTIVE or ACTIVE; the primary Region keeps answering them. DeleteUserPool of a pool that still has replicas is refused with the fixed message "Cannot delete user pool that has secondary replicas. Please delete all replicas before deleting the user pool."
Emulator: every one of those calls, issued against the replica Region's endpoint for the replicated pool, answers HTTP 200 with a normal payload — AdminGetUserAuthFactors returns ConfiguredUserAuthFactors, GetUser returns the user and its attributes, GetDevice returns Device, GetTokensFromRefreshToken returns AuthenticationResult, ListWebAuthnCredentials returns Credentials, GlobalSignOut/SetUserSettings/DeleteUser return empty success bodies.
Why: a client that relies on the Region scoping of a replicated pool reads and mutates directory state through a Region AWS refuses, so a replica looks writable and signs users out/deletes them where AWS would not; tests that assert the refusal see a success.
Fix: the region-scoping gate ahead of these operations' handlers in the cognito-idp ops layer (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/), driven by the pool's replica state, must emit OperationNotEnabledException for a request served in a Region that is only a replica of the pool.
Traces: cognito-idp.admin-get-user-auth-factors-in-replica-region-rejected, cognito-idp.delete-user-in-secondary-replica-region-rejected, cognito-idp.get-device-in-inactive-replica-region-rejected-until-activated, cognito-idp.get-tokens-from-refresh-token-in-inactive-replica-rejected, cognito-idp.get-user-auth-factors-in-inactive-replica-region-rejected-until-activated, cognito-idp.get-user-on-inactive-replica-rejected-until-active, cognito-idp.global-sign-out-in-inactive-replica-region-rejected-until-activated, cognito-idp.list-webauthn-credentials-in-inactive-replica-region-rejected, cognito-idp.set-user-settings-in-replica-region-rejected.

Cause 2 of 10 — the user-pool replica status machine never settles.
AWS: a replica created with CreateUserPoolReplica is reported by ListUserPoolReplicas as CREATING, then settles INACTIVE; UpdateUserPoolReplica(Status=ACTIVE|INACTIVE) moves it and the independent list read reflects it; DeleteUserPoolReplica leaves it DELETING for a while and then drops it from the listing entirely, after which UpdateUserPoolReplica on it is ResourceNotFoundException with the fixed message "Replica not found in the requested region".
Emulator: a freshly created replica of a PLUS-tier pool with a customer-managed multi-Region CMK is first listed and then disappears from ListUserPoolReplicas without ever reporting INACTIVE (the status read goes to absent), and in the other check a replica that reached ACTIVE and was deactivated and deleted stays listed as DELETING and is never removed.
Why: a client polling ListUserPoolReplicas for a usable replica either never sees one (it vanishes) or never sees a delete complete, so replica provisioning and teardown cannot be driven to completion.
Fix: the replica state machine behind CreateUserPoolReplica/UpdateUserPoolReplica/DeleteUserPoolReplica and the state ListUserPoolReplicas reads (same ops directory) — a created replica must persist and settle INACTIVE, a deleted one must leave the listing.
Traces: cognito-idp.user-pool-replica-lifecycle, cognito-idp.user-pool-replica-update-lifecycle.

Cause 3 of 10 — a challenge session is bound to the app client that opened it and every other client is refused with one generic session error.
AWS: the Session a sign-in returns identifies the user and the pool, not one app client. Answering a DEVICE_SRP exchange through a sibling app client of the SAME pool completes and issues tokens; answering it through an app client of ANOTHER pool is UserNotFoundException with the fixed message "User does not exist." (RespondToAuthChallenge models both UserNotFoundException and CodeMismatchException); answering a SOFTWARE_TOKEN_MFA challenge through any other app client of the pool is CodeMismatchException with the fixed message "Invalid code or auth state for the user."
Emulator: all three answer NotAuthorizedException "Invalid session for the user." — the sibling-client device exchange is refused instead of completing, the other pool's client gets the session error instead of UserNotFoundException, and the sibling-client TOTP answer gets it instead of CodeMismatchException.
Why: a client that holds one session across its app clients (a common pattern for device auth) cannot complete sign-in, and the refusals carry the wrong error class and message, so error-driven retry logic branches wrongly.
Fix: session validation in the RespondToAuthChallenge/AdminRespondToAuthChallenge handlers — resolve the session by user and pool, and classify a mismatch per case instead of returning one blanket session error.
Traces: cognito-idp.device-srp-answer-through-another-pools-app-client-rejected, cognito-idp.device-srp-exchange-completes-through-a-sibling-app-client, cognito-idp.software-token-mfa-session-answered-through-a-sibling-app-client-rejected.

Cause 4 of 10 — a spent session is refused with the wrong message, and AssociateSoftwareToken accepts one.
AWS: answering RespondToAuthChallenge with a session a previous step already consumed is NotAuthorizedException with the fixed message "Invalid session provided for the user."; re-using a refused/spent challenge session on AssociateSoftwareToken(Session=...) is NotAuthorizedException with the fixed message "Invalid session for the user, session can only be used once." (AssociateSoftwareToken models NotAuthorizedException).
Emulator: the spent InitiateAuth session answers NotAuthorizedException "Invalid session for the user, session can only be used once." where AWS says "Invalid session provided for the user.", and AssociateSoftwareToken with the spent MFA_SETUP session succeeds, returning a fresh SecretCode and Session instead of refusing.
Why: a client cannot tell a stale-chain answer from a replayed single-use session, and a spent session still mints TOTP secrets, so single-use session semantics are not enforced where they gate enrolment.
Fix: session lifetime/consumption state shared by RespondToAuthChallenge and AssociateSoftwareToken, and the message those handlers emit.
Traces: cognito-idp.respond-to-auth-challenge-answered-with-the-spent-initiate-session-rejected, cognito-idp.mfa-setup-answer-before-totp-verification-rejected.

Cause 5 of 10 — AdminInitiateAuth with AuthFlow=USER_AUTH is a scaffold stub, so choice-based admin sign-in cannot be exercised.
AWS: AdminInitiateAuth accepts AuthFlow=USER_AUTH and answers ChallengeName SELECT_CHALLENGE with the user's available factors; answering it with ChallengeName=PASSWORD_SRP but no SRP_A is InvalidParameterException "Missing required parameter SRP_A", and a PASSWORD-named answer to a SELECT_CHALLENGE session is refused on its own terms.
Emulator: both calls answer NotImplemented "operation AdminInitiateAuth with AuthFlow=USER_AUTH is scaffolded but not implemented in this emulator".
Why: no admin-side choice-based authentication is possible, and the negative classes above can never be reached. (The open issue 20261025T014422Z-apigateway-cognito-idp-lambda-the-defineauthchallenge-trigger-chain.md names AuthFlow=CUSTOM_AUTH, not USER_AUTH.)
Fix: the USER_AUTH branch of the AdminInitiateAuth handler and its SELECT_CHALLENGE answer validation.
Traces: cognito-idp.admin-password-challenge-name-on-a-select-challenge-session-rejected, cognito-idp.admin-select-challenge-password-srp-answer-without-srp-a-rejected.

Cause 6 of 10 — an unsigned AdminInitiateAuth is refused with HTTP 403 instead of HTTP 400.
AWS: a request to an admin cognito-idp operation carrying no SigV4 signature is answered with HTTP 400, error code MissingAuthenticationTokenException and the fixed message "Missing Authentication Token"; the same pool's public InitiateAuth stays answerable unsigned.
Emulator: the same unsigned AdminInitiateAuth answers code MissingAuthenticationTokenException with message "Missing Authentication Token" but at HTTP 403.
Why: a client branching on the HTTP status (retry/refresh-credentials vs. fail-fast) takes the wrong branch for an unsigned admin call.
Fix: the status mapped for MissingAuthenticationTokenException in the request-authentication layer of the cognito-idp service.
Traces: cognito-idp.unsigned-admin-initiate-auth-rejected.

Cause 7 of 10 — AdminListUserSessions serves a disabled user's sessions.
AWS: with user-session tracking enabled, AdminListUserSessions for a user that AdminDisableUser has disabled is NotAuthorizedException with the fixed message "User is disabled." (the operation models NotAuthorizedException).
Emulator: the call answers HTTP 200 with a Sessions list.
Why: an administrator reading sessions of a disabled user gets data AWS withholds, and session-revocation flows that key off the refusal never trigger.
Fix: the disabled-user gate in the AdminListUserSessions handler.
Traces: cognito-idp.tracked-sessions-of-a-disabled-user-stay-revoked-after-reenable-rejected.

Cause 8 of 10 — a NEW_PASSWORD_REQUIRED answer's userAttributes.* values are ignored.
AWS: RespondToAuthChallenge for NEW_PASSWORD_REQUIRED carrying "userAttributes.<name>": "<value>" for a required, mutable, writable attribute stores that value; the ID token issued by that answer and by later sign-ins carries the new value.
Emulator: the answer completes but the issued ID token (and the stored user) still carries the value set at AdminCreateUser time, so the attribute written in the challenge response is dropped.
Why: the first-sign-in flow that collects required attributes silently loses them; clients believe the profile was updated.
Fix: the attribute-write path of the NEW_PASSWORD_REQUIRED branch in the RespondToAuthChallenge handler and the claim assembly that follows.
Traces: cognito-idp.new-password-answer-overwrites-a-set-required-attribute.

Cause 9 of 10 — a NEW_PASSWORD_REQUIRED answer writing an attribute outside the app client's WriteAttributes is accepted.
AWS: that answer is refused with InvalidParameterException and the message "Input attributes include non-writable attributes for the client <clientId>." — fixed text with the requesting app client's id as its only variable part — and nothing is stored (the user stays FORCE_CHANGE_PASSWORD).
Emulator: the answer succeeds, returning AuthenticationResult and ChallengeParameters.
Why: an app client's WriteAttributes restriction is not enforced on the challenge path, so a client can set attributes it is not permitted to write.
Fix: the writable-attribute check in the NEW_PASSWORD_REQUIRED branch of RespondToAuthChallenge.
Traces: cognito-idp.new-password-answer-writing-an-attribute-the-client-cannot-write-rejected.

Cause 10 of 10 — a password sign-in for a user that has no password yet is refused as bad credentials.
AWS: for a user created by a passwordless sign-up that has never had a password set, InitiateAuth USER_PASSWORD_AUTH is refused with InvalidParameterException and the fixed message "Invalid input given"; once a password exists, ChangePassword without PreviousPassword is InvalidParameterException "Missing required parameter OldPassword" and a wrong password is NotAuthorizedException "Incorrect username or password."
Emulator: the sign-in before any password exists answers NotAuthorizedException "Incorrect username or password.", conflating "no password set" with "wrong password".
Why: a client cannot distinguish a user that must still choose a first password (and should be routed to the passwordless/OTP flow) from a credential typo.
Fix: the no-password-set branch of the USER_PASSWORD_AUTH handler's credential check.
Traces: cognito-idp.change-password-without-previous-sets-a-passwordless-users-first-password

## Evidence
Cause 1: e.g. AdminGetUserAuthFactors in the replica Region returned HTTP 200 {'Username': 'sim2real-factors-user-…', 'ConfiguredUserAuthFactors': ['PASSWORD']}; expected ('OperationNotEnabledException', 'This operation is not enabled in this region for this User Pool'). GetUser returned 200 with Username/UserAttributes; GetDevice returned keys ['Device','ResponseMetadata']; GetTokensFromRefreshToken returned ['AuthenticationResult','ResponseMetadata']; ListWebAuthnCredentials returned {'Credentials': []}; GlobalSignOut/SetUserSettings/DeleteUser returned empty 200 bodies.
Cause 2: "expected a freshly created replica to settle INACTIVE, got None" (replica absent from ListUserPoolReplicas) and, after DeleteUserPoolReplica, the status read stayed 'DELETING'.
Cause 3: sibling-client DEVICE_SRP exchange raised NotAuthorizedException 'Invalid session for the user.' instead of issuing tokens; another pool's client gave ('NotAuthorizedException','Invalid session for the user.') vs expected ('UserNotFoundException','User does not exist.'); sibling-client TOTP answer gave ('NotAuthorizedException','Invalid session for the user.') vs expected ('CodeMismatchException','Invalid code or auth state for the user.').
Cause 4: spent InitiateAuth session answered ('NotAuthorizedException','Invalid session for the user, session can only be used once.') vs expected ('NotAuthorizedException','Invalid session provided for the user.'); AssociateSoftwareToken(Session=<spent>) returned keys ['ResponseMetadata','SecretCode','Session'] instead of refusing.
Cause 5: botocore ClientError (NotImplemented) "operation AdminInitiateAuth with AuthFlow=USER_AUTH is scaffolded but not implemented in this emulator"; the SRP_A case expected ('InvalidParameterException','Missing required parameter SRP_A').
Cause 6: unsigned AdminInitiateAuth answered (403, 'MissingAuthenticationTokenException', 'Missing Authentication Token'); expected (400, 'MissingAuthenticationTokenException', 'Missing Authentication Token').
Cause 7: AdminListUserSessions for the disabled user answered keys ['ResponseMetadata','Sessions']; expected ('NotAuthorizedException','User is disabled.').
Cause 8: the ID token issued by the NEW_PASSWORD_REQUIRED answer carried name 'Avery Example' (the value set at create) instead of the value sent as userAttributes.name.
Cause 9: the answer setting family_name, outside WriteAttributes=['given_name'], returned keys ['AuthenticationResult','ChallengeParameters','ResponseMetadata']; expected ('InvalidParameterException','Input attributes include non-writable attributes for the client <clientId>.').
Cause 10: the pre-password sign-in answered ('NotAuthorizedException','Incorrect username or password.'); expected ('InvalidParameterException','Invalid input given').

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: create an ESSENTIALS/PLUS pool with a customer-managed multi-Region CMK, CreateUserPoolReplica into a second Region, wait for the user to mirror, then call AdminGetUserAuthFactors / GetUser / GetUserAuthFactors / GetDevice / GetTokensFromRefreshToken / ListWebAuthnCredentials / GlobalSignOut / SetUserSettings / DeleteUser against the replica Region endpoint — each answers 200 instead of OperationNotEnabledException.
3. Cause 2: CreateUserPoolReplica, then poll ListUserPoolReplicas: the replica never reports INACTIVE; after DeleteUserPoolReplica it stays DELETING.
4. Cause 3: open a DEVICE_SRP / SOFTWARE_TOKEN_MFA challenge on one app client and answer it through a sibling client of the same pool and through a client of another pool.
5. Cause 4: answer RespondToAuthChallenge with the already-consumed InitiateAuth session; call AssociateSoftwareToken with a spent MFA_SETUP session.
6. Cause 5: AdminInitiateAuth with AuthFlow=USER_AUTH.
7. Cause 6: send AdminInitiateAuth with signature_version=UNSIGNED.
8. Cause 7: enable user-session tracking, AdminDisableUser, then AdminListUserSessions.
9. Causes 8/9: AdminCreateUser with a temporary password, then answer NEW_PASSWORD_REQUIRED with userAttributes.<writable> and with userAttributes.<non-writable>.
10. Cause 10: sign a user up without a password (passwordless pool) and call InitiateAuth USER_PASSWORD_AUTH before any password exists.
