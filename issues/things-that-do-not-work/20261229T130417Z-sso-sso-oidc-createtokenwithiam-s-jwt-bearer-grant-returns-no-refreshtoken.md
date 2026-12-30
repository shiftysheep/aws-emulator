Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso__sso-oidc.portal-refuses-application-access-token sso__sso-oidc.portal-logout-refuses-application-token-session-survives
Issue-Key: sso__sso-oidc.portal-refuses-application-access-token|run#37|AssertionError|assert isinstance(issued.get(field), str) and len(issued[field]) >= 32, (
Issue-Key: sso__sso-oidc.portal-logout-refuses-application-token-session-survives|run#37|AssertionError|assert isinstance(issued.get(field), str) and len(issued[field]) >= 32, (
Issue-Finder-Service: com.amazonaws.sso#SWBPortalService
Issue-Trace-Services: com.amazonaws.sso#SWBPortalService com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# CreateTokenWithIAM's JWT-bearer grant returns no refreshToken, so an application with a refresh_token grant can never renew its access token

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTokenWithIAM

## Description
Cause 1 of 1: the JWT-bearer grant (grantType=urn:ietf:params:oauth:grant-type:jwt-bearer) of CreateTokenWithIAM never mints a refresh token, so the response omits `refreshToken` even for an IAM Identity Center application whose `refresh_token` grant has been configured with PutApplicationGrant. Failing checks: sso__sso-oidc.portal-refuses-application-access-token, sso__sso-oidc.portal-logout-refuses-application-token-session-survives.

AWS: Smithy (services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json) — CreateTokenWithIAM output member `refreshToken` (target RefreshToken, @sensitive): "A token that, if present, can be used to refresh a previously issued access token that might have expired." The operation's own documentation states it "Creates and returns access and refresh tokens for authorized client applications that are authenticated using any IAM entity", and `grantType` is modelled as serving Authorization Code, Refresh Token, JWT Bearer and Token Exchange. The behavioral check records that for a custom application that has had `PutApplicationGrant(GrantType="refresh_token", Grant={"RefreshToken": {}})` applied, a JWT-bearer exchange returns an opaque `refreshToken` distinct from `accessToken`, and that a following `CreateTokenWithIAM(clientId=<applicationArn>, grantType="refresh_token", refreshToken=<that value>)` answers 200 with `tokenType` "Bearer", a NEW `accessToken` and an `idToken` whose `sub` is still the same identity-store user. Recorded behavior only for the exact token bytes (opaque, >= 32 chars).

Emulator: the JWT-bearer branch returns `refreshToken: null`. The check's assertion reports `CreateTokenWithIAM returned refreshToken None, expected an opaque token`. The branch mints through a helper that is hard-wired to issue no refresh token, on the stated rationale that "the refresh-token grant of this endpoint re-issues against a client registration, which an application ARN is not, so a refresh token handed out here would name a grant no later call could spend" — a rationale AWS contradicts, since the application's own refresh_token grant is exactly what makes the application ARN a spendable clientId for the refresh rotation.

Why: a client that completes a trusted-token-issuer / JWT-bearer sign-in has no way to renew: it gets a short-lived bearer token and no renewal credential, so every consumer of the identity-propagation flow (bearer-auth application APIs, downstream sts:identity_context use) must re-run a full IdP sign-in on every expiry, and code that reads `response.refreshToken` gets None/KeyError. The whole refresh_token rotation path for application-ARN clients is unreachable, so nothing downstream of it can be exercised at all — in both failing checks the later portal-refusal assertions (ListAccounts / ListAccountRoles / GetRoleCredentials / Logout answering 401 UnauthorizedException with message "Session token not found or invalid", and the renewed token still naming the same subject) are never reached and remain ungraded.

Fix: the CreateTokenWithIAM handler's JWT-bearer branch and the state helper it mints through — the decision to issue a refresh token must follow the resolved application's configured grants (a `refresh_token` grant present => mint and persist one, bound to the application ARN, the region and the resolved identity, so the refresh-token branch can later rotate it) rather than being a constant. The refresh-token branch's rotation must accept an application ARN as `clientId` and carry the identity binding forward so the rotated token's `idToken` still names the same identity-store user.

Traces: services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token_with_iam.rs lines 815-828 (`issue_identity_bound_token` call and the `// No refresh token` comment) and services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state.rs lines 1088-1110 (`issue_identity_bound_token` passing `false` for `with_refresh_token`). Failing checks: sso__sso-oidc.portal-refuses-application-access-token, sso__sso-oidc.portal-logout-refuses-application-token-session-survives.

## Evidence
Expected (AWS / recorded): CreateTokenWithIAM(clientId=<arn:aws:sso::<account>:application/<instanceId>/apl-XXXXXXXXXXXXXXXX>, grantType="urn:ietf:params:oauth:grant-type:jwt-bearer", assertion=<Cognito ID token>) -> HTTP 200 with accessToken=<opaque, >=32 chars>, tokenType="Bearer", refreshToken=<opaque, >=32 chars, != accessToken>, idToken=<three-segment JWT whose sub is the identity-store userId>. A following CreateTokenWithIAM(clientId=<same application ARN>, grantType="refresh_token", refreshToken=<that refreshToken>) -> HTTP 200, tokenType="Bearer", a new accessToken != the first, idToken sub unchanged.

Actual (emulator): the JWT-bearer exchange answers HTTP 200 but with refreshToken absent/null. Assertion raised by both checks:
  AssertionError: CreateTokenWithIAM returned refreshToken None, expected an opaque token
  (check_sso__sso_oidc_portal_refuses_application_access_token.py line 201, check_sso__sso_oidc_portal_logout_refuses_application_token_session_survives.py line 201)
Because no refresh token is handed out, the refresh rotation call that follows it in both checks can never be made, and every later assertion in both checks is unreached.

## Steps to Reproduce
1. sso-admin: CreateInstance, wait for DescribeInstance Status=ACTIVE and note IdentityStoreId.
2. cognito-idp: CreateUserPool, CreateUserPoolClient with ExplicitAuthFlows [ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], AdminCreateUser + AdminSetUserPassword(Permanent=true).
3. identitystore: CreateUser in the instance's identity store with the same email as the Cognito user.
4. sso-admin: CreateTrustedTokenIssuer(TrustedTokenIssuerType=OIDC_JWT) pointing at the user pool's issuer URL, with ClaimAttributePath=email and IdentityStoreAttributePath=emails.value.
5. sso-admin: CreateApplication with ApplicationProviderArn=arn:aws:sso::aws:applicationProvider/custom; PutApplicationAssignmentConfiguration(AssignmentRequired=false); PutApplicationGrant(GrantType="urn:ietf:params:oauth:grant-type:jwt-bearer", Grant.JwtBearer authorizing the issuer and the Cognito client id); PutApplicationGrant(GrantType="refresh_token", Grant={"RefreshToken": {}}); PutApplicationAuthenticationMethod(IAM, ActorPolicy allowing sso-oauth:CreateTokenWithIAM).
6. cognito-idp: AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to obtain an IdToken.
7. sso-oidc: CreateTokenWithIAM(clientId=<applicationArn>, grantType="urn:ietf:params:oauth:grant-type:jwt-bearer", assertion=<IdToken>).
8. Observe the response has no refreshToken. On AWS it carries an opaque refreshToken that step 9 can spend.
9. sso-oidc: CreateTokenWithIAM(clientId=<applicationArn>, grantType="refresh_token", refreshToken=<the value from step 8>) — unreachable against the emulator.
