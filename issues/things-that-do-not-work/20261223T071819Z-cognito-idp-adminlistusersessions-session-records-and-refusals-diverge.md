Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-admin-list-user-sessions-foreign-pagination-token-rejected
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-admin-list-user-sessions-foreign-pagination-token-rejected cognito-idp-admin-session-list-and-revoke
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|AdminListUserSessions|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminListUserSessions|2xx->2xx|$.Sessions[*].DeviceType
Issue-Key: cognito-idp|AdminListUserSessions|2xx->2xx|$.Sessions[*].LastIPAddress
Issue-Key: cognito-idp|AdminListUserSessions|2xx->2xx|$.Sessions[*].LastLocation
Issue-Key: cognito-idp|AdminListUserSessions|2xx->2xx|$.Sessions[*]
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 2625bfd54ae5a64e909060ab67cfca3529eaf147

# cognito-idp: AdminListUserSessions session records and refusals diverge from AWS

> _Note: this issue was identified against the code base at commit `2625bfd54ae5a64e909060ab67cfca3529eaf147`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminListUserSessions

## Description
Three causes, all in cognito-idp's AdminListUserSessions surface: the operation's NextToken refusal is worded by the emulator instead of by AWS, the session records it serves omit the three activity-derived members AWS always populates, and a session that has been revoked keeps being listed as active.

NOTE ON RELATED OPEN ISSUES: 20261216T191428Z-cognito-idp-admin-and-self-service-session-state.md covers only the GetUser-after-revoke step (task#10) of the same fixture and says nothing about what AdminListUserSessions reports; 20261223T031117Z-cognito-idp-revokeusersession-stub.md covers the self-service RevokeUserSession scaffold stub, a different operation from AdminRevokeUserSession, which answers here. Neither covers the three causes below.

Cause 1 of 3: the invalid-NextToken refusal uses an emulator-authored sentence instead of AWS's.
AWS: Smithy: AdminListUserSessions.NextToken targets PaginationKey (@length 1..131072, @pattern ^[\S]+$) and the operation models InvalidParameterException (client, httpError 400). When a NextToken that was not issued by a prior AdminListUserSessions response on this pool/user is presented, AWS refuses with HTTP 400, __type 'InvalidParameterException' and the fixed message 'NextToken was invalid. Only include a token that was returned in a prior response.' — the whole message is fixed text; it carries no variable part taken from the request or from state.
Emulator: answers HTTP 400 with the correct __type but the message 'Invalid pagination token given.', which is a different sentence entirely.
Why: the error message is a requirement of the API, not decoration. Clients, SDK retry/paging helpers and operator tooling that branch on or log the refusal text see an unrecognised sentence, so a foreign or expired paging token is not diagnosed as such; it reads as an unclassified parameter error.
Fix: AdminListUserSessions' pagination-token validation in the cognito-idp operation handler — it must emit AWS's fixed message for an unissued NextToken, not a local wording.
Traces: cognito-idp-admin-list-user-sessions-foreign-pagination-token-rejected#task#10 (also #task#12).

Cause 2 of 3: every session record omits DeviceType, LastIPAddress and LastLocation.
AWS: Smithy: SessionDescriptionType.DeviceType (SessionDeviceType, @length 0..1024) is documented as 'A description of the device associated with the most recent activity on the session, derived from the parsed user agent ... Amazon Cognito overwrites this value on each sign-in, refresh, and rotation. The value can be unknown.'; LastIPAddress (SessionIpAddressType, @length 0..128, sensitive) is 'The IP address associated with the most recent activity on the session'; LastLocation (SessionLocationType with City and Country) is 'The geographic location of the most recent activity on the session, derived from the IP address', with Country 'returned in English ... and can be unknown if geo-IP resolution fails'. So AWS always serves these three members for an active session — the model's own fallbacks are the string 'unknown', never absence. The recording asserts them as shaped values, not literals, so the requirement is that the members are present and populated from the session's most recent activity, never the specific host or city one run produced.
Emulator: the serialized session object contains SessionId, SessionType, ClientId, CreateDate, LastActiveDate and IsCurrentSession only; DeviceType, LastIPAddress and LastLocation are absent from the JSON.
Why: AdminListUserSessions exists so an administrator can see WHERE and FROM WHAT a user's sessions are active; those three members are the entire device/location signal. Without them, a console or security-review client cannot show or filter sessions by device or origin, and anomaly tooling keyed on a session's last IP or country has no input at all.
Fix: cognito-idp's session state and AdminListUserSessions' serializer — record the request's parsed user agent, source IP and derived location onto the session on each sign-in/refresh/rotation, and emit the three members (falling back to 'unknown' as the model documents) rather than omitting them.
Traces: cognito-idp-admin-session-list-and-revoke#task#7.

Cause 3 of 3: a revoked session is still listed as an active session.
AWS: Smithy: AdminRevokeUserSession takes UserPoolId, Username and a required SessionId (@length 28, @pattern ^(tkn|sso)[a-z0-9]{25}$) and returns an empty output; AdminListUserSessions is documented to return SessionDescriptionType records that 'Describe an active user session'. Once AdminRevokeUserSession has accepted a SessionId, that session is no longer active, so AWS stops returning it from AdminListUserSessions and the list for a user whose only session was revoked comes back with no Sessions entries.
Emulator: AdminRevokeUserSession answers successfully, but the following AdminListUserSessions still returns the revoked TOKEN session (SessionType 'TOKEN', the same tkn-prefixed SessionId and ClientId the revoke named, IsCurrentSession false) where AWS returns none. The specific id/client/timestamps in the recording are one run's generated values; the requirement is that the revoked session is gone from the list.
Why: revocation is the control an operator uses to end a compromised or stale session, and the listing is how they confirm it took effect. A session that keeps appearing after a successful revoke tells the operator the session is still live — so they either re-revoke in a loop or conclude revocation is broken — and any automation that reconciles 'sessions that should be gone' against this listing never converges. This is the same underlying state defect that makes the revoked access token keep working in the related issue, observed on the admin read path.
Fix: cognito-idp's session state — AdminRevokeUserSession must mark/remove the session record (and, for RevokeAssociatedSessions, the sessions associated with it) so that AdminListUserSessions filters it out; the list handler must serve only sessions that are still active.
Traces: cognito-idp-admin-session-list-and-revoke#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 3982 steps, 3863 passed):

- Cause 1 — AdminListUserSessions, fixture cognito-idp-admin-list-user-sessions-foreign-pagination-token-rejected step task#10 (cluster also covers task#12, 2 affected steps). Expected status 400, actual 400. $.message value_mismatch: expected 'NextToken was invalid. Only include a token that was returned in a prior response.', got 'Invalid pagination token given.'. divergence_key service=cognito-idp|AdminListUserSessions|status=400->400|keys=$.message. owned_by: none.

- Cause 2 — AdminListUserSessions, fixture cognito-idp-admin-session-list-and-revoke step task#7. Expected status 200, actual 200. $.Sessions[0].DeviceType: missing (expected a shaped value, got None); $.Sessions[0].LastIPAddress: missing (expected a shaped value, got None); $.Sessions[0].LastLocation: missing (expected {'City': <shaped>, 'Country': <shaped>}, got None). divergence_key service=cognito-idp|AdminListUserSessions|status=200->200|keys=$.Sessions[0].DeviceType,$.Sessions[0].LastIPAddress,$.Sessions[0].LastLocation. owned_by: none.

- Cause 3 — AdminListUserSessions, fixture cognito-idp-admin-session-list-and-revoke step task#9, the listing taken after AdminRevokeUserSession. Expected status 200, actual 200. $.Sessions[0]: extra — expected None, got a session record {'SessionId': 'tkn...', 'SessionType': 'TOKEN', 'ClientId': '...', 'CreateDate': ..., 'LastActiveDate': ..., 'IsCurrentSession': False} (ids/timestamps are per-run values). divergence_key service=cognito-idp|AdminListUserSessions|status=200->200|keys=$.Sessions[0]. owned_by: none.

Smithy citations used: AdminListUserSessions input NextToken -> PaginationKey @length 1..131072 @pattern ^[\S]+$, errors include InvalidParameterException (400); output Sessions -> SessionsListType @length 0..125 of SessionDescriptionType; SessionDescriptionType members DeviceType / LastIPAddress / LastLocation with the docs quoted above; SessionLocationType {City, Country}; AdminRevokeUserSession requires SessionId @length 28 @pattern ^(tkn|sso)[a-z0-9]{25}$ and returns empty output.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture cognito-idp-admin-list-user-sessions-foreign-pagination-token-rejected, step task#10 (and task#12) — call AdminListUserSessions with a NextToken that was not issued by a prior AdminListUserSessions response for that pool/user, and assert the 400 body's message is exactly 'NextToken was invalid. Only include a token that was returned in a prior response.'
3. Cause 2: replay fixture cognito-idp-admin-session-list-and-revoke, step task#7 — after the user has an active token session, call AdminListUserSessions and assert each Sessions[] entry carries DeviceType, LastIPAddress and LastLocation {City, Country} populated from the session's most recent activity (or the documented 'unknown' fallback), not absent.
4. Cause 3: replay fixture cognito-idp-admin-session-list-and-revoke, step task#9 — call AdminRevokeUserSession for the listed SessionId, then call AdminListUserSessions again and assert the revoked session is no longer returned (Sessions empty when it was the user's only session).
