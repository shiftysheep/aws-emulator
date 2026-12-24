Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.refreshed-id-token-verifies-under-the-same-jwks-and-keeps-the-session-claims
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.refreshed-id-token-verifies-under-the-same-jwks-and-keeps-the-session-claims|run#21|AssertionError|assert all(kept.values()), f"the refreshed ID token must keep the session claims, kept={kept!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: bcd3bf8473ce2ed8d7ecb2368b0c46f36fbeb9c1

# cognito-idp: a REFRESH_TOKEN_AUTH ID token re-stamps auth_time to the refresh moment instead of carrying the original sign-in's authentication time

> _Note: this issue was identified against the code base at commit `bcd3bf8473ce2ed8d7ecb2368b0c46f36fbeb9c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Cause 1 of 1: the ID token minted by `InitiateAuth` with `AuthFlow=REFRESH_TOKEN_AUTH` (and its `REFRESH_TOKEN` alias) does not preserve the `auth_time` claim of the sign-in the presented refresh token belongs to.

AWS: recorded behavior only — the token claim set is not in this service's Smithy model (`InitiateAuth` models only `AuthenticationResult.{AccessToken,IdToken,RefreshToken,ExpiresIn,TokenType,NewDeviceMetadata}`; the claims live inside the JWT). The claim `auth_time` is OIDC Core's "time when the end-user authentication occurred", and Amazon Cognito documents the refresh flow as "receive new ID and access tokens when you pass a REFRESH_TOKEN parameter with a valid refresh token as the value" (`InitiateAuth$AuthFlow`): a refresh is NOT a new authentication event, so the refreshed ID token keeps the session identity claims of the authentication the refresh token was issued for — `sub`, `aud`, `cognito:username`, `auth_time` and `origin_jti` are unchanged — while only the per-token claims change (`jti` is new, `iat`/`exp` move forward one hour). The recording shows the sign-in ID token and the refreshed ID token carrying the SAME `auth_time`.

Emulator: the refreshed ID token keeps `sub`, `aud`, `cognito:username` and `origin_jti` but carries a DIFFERENT `auth_time` from the sign-in token's — the replay reports `kept={'sub': True, 'aud': True, 'cognito:username': True, 'auth_time': False, 'origin_jti': True}`. The claim is re-stamped with the refresh's own clock (the tokens are otherwise well-formed: RS256 under the same `kid`, verifying against the issuer's JWKS, one-hour lifetime, no new refresh token), so the value reported as the authentication time advances on every refresh.

Why: a relying party uses `auth_time` to decide how long ago the user actually authenticated — step-up authentication, `max_age` enforcement, re-prompting for a password or MFA after a freshness window, and session-age auditing all read it. Because the emulator advances it on each refresh, a session refreshed every hour always looks freshly authenticated: a client that enforces a maximum authentication age never re-challenges the user, and an audit trail records the refresh moment as the sign-in moment. Code that correlates the ID token back to its originating sign-in by (`origin_jti`, `auth_time`) also stops matching.

Fix: the refreshed-token minting in the service's state — `refresh_tokens` on the service state (called from the `REFRESH_TOKEN_AUTH`/`REFRESH_TOKEN` branch of the `InitiateAuth` handler, `refresh_sign_in`), which must copy `auth_time` from the authentication recorded against the presented refresh token rather than compute it from `now`. The same claim builder is shared by the administrative and token-exchange refresh paths, so it belongs in the state's token minting, not in the operation handler.

Traces: failing check `cognito-idp.refreshed-id-token-verifies-under-the-same-jwks-and-keeps-the-session-claims`; handler path `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/initiate_auth.rs` lines 2126-2136 (`refresh_tokens` call) and the `REFRESH_TOKEN_AUTH | REFRESH_TOKEN` dispatch at line 603.

## Evidence
Expected (AWS): the ID token returned by `InitiateAuth(AuthFlow=REFRESH_TOKEN_AUTH)` carries the same `auth_time` value as the ID token from the USER_PASSWORD_AUTH sign-in whose refresh token was presented (together with the same `sub`, `aud`, `cognito:username`, `origin_jti`), and a new `jti`/`iat`/`exp`.

Actual (emulator): all the other session claims match, `auth_time` does not. Replay assertion:

    AssertionError: the refreshed ID token must keep the session claims,
    kept={'sub': True, 'aud': True, 'cognito:username': True, 'auth_time': False, 'origin_jti': True}

(the per-run claim values — the pool id, client id, username, and the epoch seconds themselves — are environment values, not part of the requirement; the requirement is equality between the sign-in token's `auth_time` and the refreshed token's.)

## Steps to Reproduce
1. CreateUserPool, then CreateUserPoolClient with ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], GenerateSecret=false.
2. AdminCreateUser (MessageAction=SUPPRESS) and AdminSetUserPassword with Permanent=true.
3. InitiateAuth AuthFlow=USER_PASSWORD_AUTH with USERNAME/PASSWORD; base64url-decode the payload of the returned IdToken and note `auth_time`.
4. InitiateAuth AuthFlow=REFRESH_TOKEN_AUTH with AuthParameters={REFRESH_TOKEN: <the refresh token from step 3>}; decode the returned IdToken's payload.
5. Compare the two payloads: `sub`, `aud`, `cognito:username`, `origin_jti` and `auth_time` must all be identical. The emulator's refreshed token differs in `auth_time`.
