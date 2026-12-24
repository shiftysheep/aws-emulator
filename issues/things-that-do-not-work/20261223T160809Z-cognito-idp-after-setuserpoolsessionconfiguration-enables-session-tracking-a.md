Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled|run#21|AssertionError|assert re.fullmatch(r"tkn[a-z0-9]{25}", sid), f"a tracked sign-in carries sid {sid!r}"
Issue-Key: cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected|run#22|AssertionError|assert SID.match(sid), f"after enabling tracking the sid claim is {len(sid)} chars, not tkn + 25"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 08f308e33b11bc464e9df3a7a64684641af5b73d

# cognito-idp: after SetUserPoolSessionConfiguration enables session tracking, a new sign-in's tokens still carry no sid claim

> _Note: this issue was identified against the code base at commit `08f308e33b11bc464e9df3a7a64684641af5b73d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
One root cause, grounded in the 2 failing behavioral checks of the `user-sessions` group listed in trace_ids.

Cause 1 of 1: turning user session tracking ON for an existing pool with SetUserPoolSessionConfiguration has no effect on token minting — a sign-in performed AFTER the switch still returns an access token whose JWT payload has no `sid` claim, so the newly tracked token session has no identifier a client can observe.

AWS: Smithy (cognito-idp) SetUserPoolSessionConfiguration takes UserPoolId (@required), UserSessionTracking (@required, UserSessionTrackingType enum ENABLED|DISABLED) and TokenSession (@required, UserPoolTokenSessionConfigType) and is the control that switches a pool between untracked and tracked. Once UserSessionTracking is ENABLED, each subsequent authentication opens a token session and stamps its identifier into the issued tokens as the JWT `sid` claim. The identifier's form is fixed by the model: SessionIdType — string, @length min 28 / max 28, @pattern `^(tkn|sso)[a-z0-9]{25}$`; SessionDescriptionType.SessionId documents it as "a 28-character string of lowercase letters and digits, prefixed with `tkn` for a token session or `sso` for an SSO session". That id is what ListUserSessions (output Sessions: SessionsListType, @length 0..125, of SessionDescriptionType) reports back, with SessionType `TOKEN`, the signing-in ClientId, and IsCurrentSession true for the entry matching the AccessToken supplied in the request. The claim name `sid` itself is recorded behavior only: both recordings base64url-decode the unverified payload of the AccessToken returned by InitiateAuth and read `sid`. Both checks also confirm the untracked half of the contract, which the emulator already satisfies: a new ESSENTIALS pool reports GetUserPoolSessionConfiguration UserSessionTracking `DISABLED` with TokenSession.MaxPerUser 20, tokens minted then carry NO `sid`, and both ListUserSessions and AdminListUserSessions are refused 400 `OperationNotEnabledException` with message `Session Tracking is not enabled for this pool` (fixed text, no variable parts).

Emulator: SetUserPoolSessionConfiguration(UserSessionTracking="ENABLED", TokenSession={MaxPerUser: 20}) is accepted, but the InitiateAuth (USER_PASSWORD_AUTH) that follows it returns an AccessToken whose payload still contains no `sid` member. The checks report `a tracked sign-in carries sid ''` and `after enabling tracking the sid claim is 0 chars, not tkn + 25` — i.e. the claim is absent and defaults to empty, never a 28-character `tkn`-prefixed id. Both checks fail at that assertion, before any post-enable ListUserSessions call is made.

Why: a client that enables session tracking on an existing pool can never learn the id of the session it just opened. It cannot correlate its sign-in with the rows ListUserSessions/AdminListUserSessions return, cannot tell which listed row is its own (IsCurrentSession), and cannot name a session to RevokeUserSession/AdminRevokeUserSession, whose SessionId is @required and @pattern-constrained to SessionIdType. Enabling tracking therefore appears to succeed while the entire session surface stays unusable, which is worse than the honest `OperationNotEnabledException` the pool gave before the switch.

Fix: the cognito-idp token-minting path for InitiateAuth/AdminInitiateAuth (and the challenge-completing RespondToAuthChallenge/AdminRespondToAuthChallenge responses) must read the pool's CURRENT session configuration at sign-in time, allocate a token session in state when UserSessionTracking is ENABLED, and stamp its id into the `sid` claim of the access and ID tokens — ids generated to satisfy SessionIdType (`tkn` + 25 lowercase alphanumerics, 28 chars), unique per sign-in, stable across a refresh of that session. The SetUserPoolSessionConfiguration handler must persist the ENABLED state where that minting path consults it, so the switch takes effect for subsequent sign-ins on an already-created pool.

Related (does not cover this): the open issue 20261221T041734Z-cognito-idp-tokens-minted-for-a-tracked-sign.md reports the missing `sid` claim on pools whose tracking is already on; neither of the two checks here was reported as owned by it, and both additionally exercise the DISABLED→ENABLED transition through SetUserPoolSessionConfiguration. The unimplemented-stub issues filed for RevokeUserSession and ListClientMetadataURLs cover those operations, not this claim.

Traces: the 2 failing checks listed in trace_ids.

## Evidence
Replay of suite simparity-behavioral-aws-v1, service heading `### cognito-idp`:
- [mismatch] cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled — AssertionError at check line 98: `a tracked sign-in carries sid ''` (regex `tkn[a-z0-9]{25}` did not match).
- [mismatch] cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected — AssertionError at check line 100: `after enabling tracking the sid claim is 0 chars, not tkn + 25` (regex `^tkn[a-z0-9]{25}$`).

Sequence both checks run and where they diverge:
1. CreateUserPool (UserPoolTier ESSENTIALS) → GetUserPoolSessionConfiguration returns UserSessionTracking `DISABLED`, TokenSession.MaxPerUser 20. PASSES.
2. AdminCreateUser + AdminSetUserPassword(Permanent=true) → InitiateAuth USER_PASSWORD_AUTH. Access token carries no `sid`, GetUser resolves it. PASSES (correct while untracked).
3. ListUserSessions(AccessToken=...) and AdminListUserSessions(UserPoolId, Username) are both refused with Code `OperationNotEnabledException`, Message `Session Tracking is not enabled for this pool`. PASSES.
4. SetUserPoolSessionConfiguration(UserPoolId, UserSessionTracking="ENABLED", TokenSession={"MaxPerUser": 20}) — accepted.
5. InitiateAuth again. EXPECTED: the access token payload carries `sid` = a 28-character id matching `^(tkn|sso)[a-z0-9]{25}$` (`tkn` prefix for a token session), which ListUserSessions then returns with SessionType `TOKEN`, ClientId = the signing-in app client and IsCurrentSession true. ACTUAL: the payload has no `sid` member at all (decodes to '' / 0 chars). DIVERGES here; the post-enable listing is never reached.

Smithy (cognito-idp): SessionIdType @length 28/28 @pattern ^(tkn|sso)[a-z0-9]{25}$; SetUserPoolSessionConfiguration input UserPoolId/UserSessionTracking/TokenSession all @required (errors ConcurrentModificationException 400, FeatureUnavailableInTierException 403, InvalidParameterException 400, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, TooManyRequestsException 429); ListUserSessions output Sessions: SessionsListType @length 0..125 of SessionDescriptionType {SessionId, SessionType, ClientId, CreateDate, LastActiveDate, IsCurrentSession, ...}, errors include OperationNotEnabledException 400.

## Steps to Reproduce
1. CreateUserPool with UserPoolTier=ESSENTIALS and an app client with ExplicitAuthFlows ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH.
2. GetUserPoolSessionConfiguration — confirm the pool starts UserSessionTracking=DISABLED, TokenSession.MaxPerUser=20.
3. AdminCreateUser(MessageAction=SUPPRESS) + AdminSetUserPassword(Permanent=true); InitiateAuth USER_PASSWORD_AUTH; confirm the access token carries no `sid` and that ListUserSessions/AdminListUserSessions are refused 400 OperationNotEnabledException `Session Tracking is not enabled for this pool`.
4. SetUserPoolSessionConfiguration(UserPoolId=<pool>, UserSessionTracking="ENABLED", TokenSession={"MaxPerUser": 20}).
5. InitiateAuth USER_PASSWORD_AUTH again and base64url-decode the payload segment of the returned AccessToken (no signature verification needed). AWS: a `sid` claim matching ^(tkn|sso)[a-z0-9]{25}$ (28 chars, `tkn` prefix). Emulator: no `sid` member.
6. ListUserSessions(AccessToken=<the new token>) and check the entry with SessionId == that sid has SessionType "TOKEN", ClientId == the app client and IsCurrentSession true.
7. Re-replay both checks in trace_ids.
