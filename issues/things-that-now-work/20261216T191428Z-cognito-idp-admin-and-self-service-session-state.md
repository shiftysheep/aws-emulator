Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-admin-session-list-and-revoke
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-admin-session-list-and-revoke cognito-idp-admin-refresh-accepted-once-device-tracking-is-off cognito-idp-admin-refresh-refused-until-issued-device-confirmed cognito-idp-user-import-job-run-and-stop cognito-idp-admin-device-challenge-answer-refused-while-tracking-off cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|GetUser|4xx->2xx|$.__type
Issue-Key: cognito-idp|GetUser|4xx->2xx|$.message
Issue-Key: cognito-idp|GetUser|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|GetUser|4xx->2xx|status
Issue-Key: cognito-idp|AdminInitiateAuth|4xx->2xx|$.__type
Issue-Key: cognito-idp|AdminInitiateAuth|4xx->2xx|$.message
Issue-Key: cognito-idp|AdminInitiateAuth|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|AdminInitiateAuth|4xx->2xx|status
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|$.__type
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|$.message
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|status
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|2xx->2xx|$.ChallengeParameters.USERNAME
Issue-Key: cognito-idp|AdminListDevices|2xx->2xx|$.Devices[*].DeviceAttributes[Name="dev:device_sdk"].Value
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: admin and self-service session state is not enforced or reported

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUser

## Description
Six causes. Revoked and invalid credentials keep working, a deleted user keeps resolving, challenge and device responses omit fields, and one recovery operation never answers at all.

Cause 1 of 6: GetUser honours an access token whose session has been revoked.
AWS: Smithy GetUser models NotAuthorizedException. After AdminRevokeUserSession, the access token issued for that session is refused: HTTP 400, __type 'NotAuthorizedException', header 'NotAuthorizedException:' and the fixed message 'Access Token has been revoked' (no variable parts).
Emulator: answers HTTP 200 with the user profile; no __type, no message, no error header.
Why: revocation is the security control an application relies on to end a compromised session — a token that still reads the user after revocation means sign-out and session-revocation have no effect.
Fix: the cognito-idp token/session state and GetUser's handler — consult the revocation record for the token's session id before serving the read.
Traces: cognito-idp-admin-session-list-and-revoke#task#10.

Cause 2 of 6: AdminInitiateAuth accepts a refresh token that AWS refuses.
AWS: Smithy AdminInitiateAuth models NotAuthorizedException. A REFRESH_TOKEN_AUTH attempt with a refresh token that is no longer valid for the pool/device state is refused with HTTP 400, __type 'NotAuthorizedException', header 'NotAuthorizedException:' and the fixed message 'Invalid Refresh Token.'.
Emulator: answers HTTP 200 and mints a new token set.
Why: refresh tokens invalidated by a device-tracking or confirmation change keep working, so a session that should have ended can be extended indefinitely.
Fix: AdminInitiateAuth's REFRESH_TOKEN_AUTH branch — validate the refresh token against the pool's device-tracking/confirmation state.
Traces: cognito-idp-admin-refresh-accepted-once-device-tracking-is-off#task#6, cognito-idp-admin-refresh-refused-until-issued-device-confirmed#task#6.

Cause 3 of 6: AdminGetUser resolves a user that no longer exists after the import job.
AWS: Smithy AdminGetUser models UserNotFoundException. A lookup of a username that is not in the pool is refused with HTTP 400, __type 'UserNotFoundException', header 'UserNotFoundException:' and the fixed message 'User does not exist.'.
Emulator: answers HTTP 200 with a user payload.
Why: a caller that probes for existence before creating concludes the user is present and skips creation, so the user is never provisioned.
Fix: AdminGetUser's handler/state — the user-import path must not leave a resolvable entry for a user the import did not create.
Traces: cognito-idp-user-import-job-run-and-stop#task#18.

Cause 4 of 6: AdminRespondToAuthChallenge omits ChallengeParameters.USERNAME.
AWS: recorded behavior only — when the response carries a further challenge, ChallengeParameters contains a USERNAME entry whose value is the username the challenge is for (the recorded value is one run's generated username, not a requirement).
Emulator: ChallengeParameters has no USERNAME key.
Why: SDK challenge loops read USERNAME out of ChallengeParameters to build the next AdminRespondToAuthChallenge call; without it the client cannot continue the challenge sequence.
Fix: AdminRespondToAuthChallenge's serializer — populate ChallengeParameters.USERNAME for the continued challenge.
Traces: cognito-idp-admin-device-challenge-answer-refused-while-tracking-off#task#8, #task#15.

Cause 5 of 6: AdminListDevices reports a placeholder dev:device_sdk attribute.
AWS: recorded behavior only — the device's dev:device_sdk attribute carries the SDK/user-agent string the device was registered with; the recording asserts a shaped value for it rather than a literal.
Emulator: returns the literal 'aws-sdk-unknown-unknown', which is not an SDK identification at all.
Why: device inventories and risk rules keyed on the registering SDK see every device as the same unknown client.
Fix: the device-registration state — record the registering client's SDK/user-agent on the device and return it in AdminListDevices.
Traces: cognito-idp-admin-refresh-refused-until-issued-device-confirmed#task#10.

Cause 6 of 6: InitiatePointInTimeRecovery never answers.
AWS: Smithy binds InitiatePointInTimeRecovery on cognito-idp; AWS returns a response (success or a modelled client error) promptly. Recorded behavior only for the exact payload.
Emulator: returns no response at all — the step consumed the fixture's whole 600 s budget with no status (status: expected , got None).
Why: a hang is worse than an error — the caller's request never completes, so no retry, timeout or error path is exercised and the rest of the recovery scenario is unreachable.
Fix: InitiatePointInTimeRecovery's handler in cognito-idp — it must terminate and answer.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1:
- GetUser (cognito-idp-admin-session-list-and-revoke#task#10): expected 400, got 200; $.__type missing (expected 'NotAuthorizedException'); $.message missing (expected 'Access Token has been revoked').
- AdminInitiateAuth (cognito-idp-admin-refresh-accepted-once-device-tracking-is-off#task#6, 2 affected steps): expected 400, got 200; $.message missing (expected 'Invalid Refresh Token.').
- AdminGetUser (cognito-idp-user-import-job-run-and-stop#task#18): expected 400, got 200; $.__type missing (expected 'UserNotFoundException'); $.message missing (expected 'User does not exist.').
- AdminRespondToAuthChallenge (cognito-idp-admin-device-challenge-answer-refused-while-tracking-off#task#8, 2 affected steps): $.ChallengeParameters.USERNAME missing (expected the challenge's username, got None).
- AdminListDevices (cognito-idp-admin-refresh-refused-until-issued-device-confirmed#task#10): $.Devices[0].DeviceAttributes[Name="dev:device_sdk"].Value value_mismatch (expected a shaped SDK string, got 'aws-sdk-unknown-unknown').
- InitiatePointInTimeRecovery (cognito-idp-point-in-time-recovery-cancel-then-restore#task#4): status expected (a response), got None — "fixture budget 600s spent".
Smithy: GetUser, AdminInitiateAuth model NotAuthorizedException; AdminGetUser models UserNotFoundException.

## Steps to Reproduce
1. Replay cognito-idp-admin-session-list-and-revoke step task#10: after AdminRevokeUserSession, GetUser with the revoked session's access token must answer 400 NotAuthorizedException/'Access Token has been revoked'.
2. Replay cognito-idp-admin-refresh-accepted-once-device-tracking-is-off step task#6 (and cognito-idp-admin-refresh-refused-until-issued-device-confirmed#task#6): AdminInitiateAuth REFRESH_TOKEN_AUTH must answer 400 'Invalid Refresh Token.'.
3. Replay cognito-idp-user-import-job-run-and-stop step task#18: AdminGetUser must answer 400 UserNotFoundException.
4. Replay cognito-idp-admin-device-challenge-answer-refused-while-tracking-off steps task#8/task#15 and inspect ChallengeParameters for USERNAME.
5. Replay cognito-idp-admin-refresh-refused-until-issued-device-confirmed step task#10 and inspect dev:device_sdk.
6. Replay cognito-idp-point-in-time-recovery-cancel-then-restore step task#4 — InitiatePointInTimeRecovery hangs until the 600 s fixture budget expires.
