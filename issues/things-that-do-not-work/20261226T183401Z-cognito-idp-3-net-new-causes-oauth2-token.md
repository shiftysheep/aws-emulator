Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens cognito-idp.provisioned-limit-numeric-precision-preserved
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token|run#23|AssertionError|assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
Issue-Key: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens|run#21|AssertionError|assert challenge == f"Bearer realm={realm}, error={want_error}", (
Issue-Key: cognito-idp.provisioned-limit-numeric-precision-preserved|run#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 15021e5763c08d55a34c90ecb86adc58405edf74

# cognito-idp: 3 net-new causes — /oauth2/token answers carry no Content-Type, /oauth2/userInfo refusals carry no WWW-Authenticate challenge, and UpdateProvisionedLimit accepts the rate the account already has provisioned

> _Note: this issue was identified against the code base at commit `15021e5763c08d55a34c90ecb86adc58405edf74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
Three net-new root causes in the cognito-idp surface, grounded in the three failing behavioral checks of the simparity-behavioral-aws-v1 replay that the report marks neither ALREADY FILED (stub-blocked) nor OWNED by an open issue (overall 1404/1454 passed, emulator up and serving, bootstrap_signal=false; cognito-idp 1064/1090). A fixer must close ALL THREE causes before submitting; each cause names its own failing check id. Causes 1 and 2 are both a RESPONSE HEADER the hosted authorization server sets in code but that never reaches the client, and they plausibly share one mechanism — but they are two distinct observable divergences on two different endpoints and each one must be confirmed by its own check, so closing one does not close the other.

=== Cause 1 of 3: a served /oauth2/token grant answers with NO Content-Type header ===

AWS: recorded behavior only — the hosted OAuth2 endpoints are not members of this service's Smithy model (the nearest modeled surfaces are InitiateAuth/GetTokensFromRefreshToken). Recorded behavior of a pool's hosted authorization server: every answer of /oauth2/token — the grants and the refusals alike — is a JSON document typed `Content-Type: application/json;charset=UTF-8`. The whole header value is FIXED text for this endpoint: nothing in it is taken from the request, the pool or the app client. The emulator's own code states the same requirement: `JSON_MEDIA_TYPE` in services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/service/oauth2.rs documents it as recorded behaviour and `answered_json()` sets it on every answer it builds.

Emulator: a `grant_type=refresh_token` exchange at the pool's published token endpoint answers HTTP 200 with the correct JSON body (the check's status assertion passes and the body is parsed), but the response carries NO Content-Type header at all — `headers.get('Content-Type')` is None. The header the handler sets via `set_header(&mut response, "content-type", JSON_MEDIA_TYPE)` does not survive to the wire, so the answer is served untyped.

Why: a client that selects its parser from the response media type — every spec-compliant OAuth 2.0 / OIDC client library, and any API gateway or proxy in front of one — cannot tell that the token response is JSON. It either refuses the response outright (RFC 6749 §5.1 requires the token response to be `application/json`) or falls back to treating the body as opaque bytes, so the access/id token exchange fails against the emulator even though the body is correct. Caching and content-negotiation intermediaries also mistype the response.

Fix: the response construction of the hosted OAuth2 endpoints in the cognito-idp crate and whatever carries it to the wire — the `override_routing_error` seam that serves these endpoints (services/.../src/service/oauth2.rs, `answered_json` / `set_header`, and the seam that returns the response in services/.../src/service.rs). The headers an OAuth2 answer sets must be delivered on the response, not dropped.

Traces: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

=== Cause 2 of 3: every /oauth2/userInfo refusal answers with NO WWW-Authenticate challenge ===

AWS: recorded behavior only (same non-modeled hosted surface). Recorded behavior of the user-info endpoint, which RFC 6750 §3 requires of a protected resource that refuses a bearer credential: each refusal carries `WWW-Authenticate: Bearer realm=<issuer>, error=<ERROR_CLASS>`. Its structure is fixed — the scheme token `Bearer`, then `realm=` and `, error=` unquoted — and its two variable parts come from state and from the refusal itself: `realm` is the refusing pool's token ISSUER (the URL under which that pool's `.well-known/openid-configuration` and `jwks.json` are published, i.e. `<endpoint>/<UserPoolId>`), and `error` is the body's own `error` code spelled in UPPER CASE, so header and body cannot disagree. All three recorded refusals of this endpoint carry one: a malformed token -> HTTP 401 {"error":"invalid_token","error_description":"Access token format is not valid"} with `error=INVALID_TOKEN`; an access token without the `openid` scope -> HTTP 401 {"error":"invalid_token","error_description":"Access token does not contain the 'openid' scope"} with `error=INVALID_TOKEN`; no Authorization header -> HTTP 400 {"error":"invalid_request","error_description":"Authorization header required, but missing from request"} with `error=INVALID_REQUEST`. The emulator's own code states this requirement too (`bearer_challenge` / `bearer_refusal` in services/.../src/service/oauth2.rs). The concrete host, port and pool id in any one run fill the realm template and are not themselves the requirement.

Emulator: the refusals are otherwise exactly right — the check's combined (status, body) assertion passes for the malformed-token case before the header assertion is reached — but the response carries NO WWW-Authenticate header at all (the check reports it as empty/absent, not as a differently worded challenge). The challenge `bearer_refusal()` sets is not delivered.

Why: WWW-Authenticate is the one machine-readable signal RFC 6750 gives a client about WHICH protection space refused it and WHY. An OAuth client, an API gateway or a reverse proxy in front of the pool uses it to decide whether to refresh the credential and re-try, and against which issuer to re-authenticate; with no challenge at all a 401 is indistinguishable from any other failure, so automatic token refresh never triggers and the caller is stuck on a dead access token.

Fix: the same response path as Cause 1, for the user-info endpoint's refusals — the `WWW-Authenticate` set in `bearer_refusal()` (services/.../src/service/oauth2.rs) must reach the client, carrying the refusing pool's issuer as `realm` and the body's `error` code upper-cased.

Traces: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

=== Cause 3 of 3: UpdateProvisionedLimit accepts a RequestedLimitValue equal to the ProvisionedLimitValue a read already reports ===

AWS: Smithy — UpdateProvisionedLimit{LimitDefinition: LimitDefinitionType @required, RequestedLimitValue: IntegerType @required} -> {Limit: LimitType @required}; modeled errors InvalidParameterException(400), ServiceQuotaExceededException(400), NotAuthorizedException(403), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500). LimitType carries both ProvisionedLimitValue ("the rate that Amazon Cognito currently enforces for your account") and FreeLimitValue, both @required. The refusal message is recorded behavior only — the model gives InvalidParameterException a free-form `message`. Recorded behavior: a request whose RequestedLimitValue equals the ProvisionedLimitValue that GetProvisionedLimit currently reports provisions nothing and is refused HTTP 400 InvalidParameterException with the message `Requested value is the same as the current provisioned limit` — the whole sentence is fixed text (no category, rate or account is interpolated, and it ends without a full stop). The comparison AWS makes is against the value a READ publishes, so it applies on an account that has never adjusted the limit and whose ProvisionedLimitValue therefore equals FreeLimitValue.

Emulator: GetProvisionedLimit(LimitDefinition={LimitClass: API_CATEGORY, Attributes:{Category: UserCreation}}) reports ProvisionedLimitValue == FreeLimitValue, and UpdateProvisionedLimit with RequestedLimitValue set to exactly that value is ACCEPTED (HTTP 200, the limit echoed) instead of refused. The store deliberately compares against a separately tracked "has the account ever provisioned a rate" value rather than against the rate a read publishes (`provisioned_api_rate()` returns None until an adjustment is stored, so `set_api_category_limit` never yields `RateRefusal::SameAsProvisioned` for the FIRST adjustment — services/.../src/state.rs, and the refusal mapping in services/.../src/ops/update_provisioned_limit.rs). The refusal therefore cannot be reached on a freshly created account, which is the only state nothing on the wire can distinguish from an account provisioned at its free rate.

Why: a caller that re-asserts its desired limit (the idempotent "ensure the limit is N" idiom, and every quota-reconciliation loop) is told by AWS that the request changed nothing, and by the emulator that it succeeded. Code written against the emulator never handles the InvalidParameterException it will hit in production, and code that treats the 400 as "already at the target" is never exercised; conversely an operator verifying that a limit change took effect gets a success for a request that provisioned nothing.

Fix: the no-op comparison in the provisioned-limit state of the cognito-idp crate (the rate comparison `set_api_category_limit` makes in services/.../src/state.rs, surfaced through `refused()` in services/.../src/ops/update_provisioned_limit.rs) — a RequestedLimitValue equal to the rate a read of the same LimitDefinition reports as ProvisionedLimitValue must be refused HTTP 400 InvalidParameterException `Requested value is the same as the current provisioned limit`, whether or not an earlier call stored that rate, and must leave the stored value untouched.

Traces: cognito-idp.provisioned-limit-numeric-precision-preserved.

## Evidence
All three causes come from one replay of the behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator up and serving, bootstrap_signal=false; 1404/1454 checks passed, 45 mismatched, 5 errored, 0 skipped; service cognito-idp 1064/1090). None of the three failing checks is marked ALREADY FILED (stub-blocked) or OWNED in the report.

Cause 1 — cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token (verdict: mismatch):
```
File "check_cognito_idp_oauth2_token_refresh_grant_returns_new_access_token_without_refresh_token.py", line 84, in run
    assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
AssertionError: token response Content-Type was None
```
The three refusal legs before it all passed — a garbage refresh_token -> (400, {"error":"invalid_grant"}), an unknown client_id -> (400, {"error":"invalid_client"}), a refresh grant with no refresh_token -> (400, {"error":"invalid_request","error_description":"invalid_refresh_token"}) — and the served grant's own `status == 200` assertion passed, so only the header diverges.
Expected: HTTP 200 with header `Content-Type: application/json;charset=UTF-8` (the whole value is fixed text for this endpoint).
Actual: HTTP 200 with no Content-Type header at all (None).

Cause 2 — cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens (verdict: mismatch):
```
File "check_cognito_idp_oauth2_userinfo_returns_claims_and_rejects_bad_tokens.py", line 96, in run
    assert challenge == f"Bearer realm={realm}, error={want_error}", (
AssertionError: userInfo with a malformed token: WWW-Authenticate was '', expected realm <issuer>, error=INVALID_TOKEN
```
The assertion immediately before it — `(status, _json(body)) == (401, {"error": "invalid_token", "error_description": "Access token format is not valid"})` — passed, so the status, the error code and the error message of the refusal are all correct and only the challenge header is missing. The reported value is the empty string because the check renders `(challenge or '')`: the header is ABSENT, not differently worded.
Expected on each of the three refusals: `WWW-Authenticate: Bearer realm=<the refusing pool's issuer URL>, error=INVALID_TOKEN` (malformed token, 401), `... error=INVALID_TOKEN` (token without the openid scope, 401), `... error=INVALID_REQUEST` (no Authorization header, 400) — fixed structure, with the realm taken from the pool's issuer and the error from the body's own `error` code upper-cased.
Actual: no WWW-Authenticate header on the refusal at all. The host and port inside the realm are per-environment values and are not part of the requirement.

Cause 3 — cognito-idp.provisioned-limit-numeric-precision-preserved (verdict: mismatch):
```
File "check_cognito_idp_provisioned_limit_numeric_precision_preserved.py", line 42, in run
    raise AssertionError(
AssertionError: UpdateProvisionedLimit accepted RequestedLimitValue=50 even though it already equals the current ProvisionedLimitValue -- real AWS rejects this as a no-op
```
The check first read GetProvisionedLimit(LimitDefinition={LimitClass: API_CATEGORY, Attributes:{Category: UserCreation}}) and found ProvisionedLimitValue == FreeLimitValue (an account that has provisioned nothing), then issued UpdateProvisionedLimit with RequestedLimitValue set to that same value.
Expected: HTTP 400, InvalidParameterException, message exactly `Requested value is the same as the current provisioned limit` (fixed text, no trailing full stop, nothing interpolated), with the stored value unchanged.
Actual: HTTP 200 — the update is accepted and echoes the value. The number 50 in the message above is this environment's FreeLimitValue filling the template; the requirement is the relation (RequestedLimitValue == the reported ProvisionedLimitValue), not that literal.

## Steps to Reproduce
Cause 1 (check cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token):
1. CreateUserPool; CreateUserPoolClient with ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], AccessTokenValidity=30, IdTokenValidity=45, TokenValidityUnits={AccessToken: minutes, IdToken: minutes}; CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>).
2. GET {issuer}/.well-known/openid-configuration and read `token_endpoint`.
3. AdminCreateUser(MessageAction=SUPPRESS) + AdminSetUserPassword(Permanent=true); AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) for a refresh token.
4. POST the token endpoint, Content-Type: application/x-www-form-urlencoded, body `grant_type=refresh_token&client_id=<clientId>&refresh_token=<the refresh token>`.
   Expect: HTTP 200, header `Content-Type: application/json;charset=UTF-8`, body members exactly [access_token, expires_in, id_token, token_type] (no refresh_token, since the client does not rotate).
   Observe: HTTP 200 with the right body but NO Content-Type header.
5. Also check the refusal answers of the same endpoint carry that media type (they are JSON documents too).
6. Re-replay cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

Cause 2 (check cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens):
1. CreateUserPool; CreateUserPoolClient with AllowedOAuthFlows=[code], AllowedOAuthScopes=[openid, email], AllowedOAuthFlowsUserPoolClient=true, CallbackURLs=[https://example.com/callback], SupportedIdentityProviders=[COGNITO], ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]; CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>).
2. AdminCreateUser with email + email_verified=true, AdminSetUserPassword(Permanent=true), AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) for an access token WITHOUT the openid scope.
3. GET /oauth2/userInfo with `Authorization: Bearer not-a-jwt`.
   Expect: HTTP 401, body {"error":"invalid_token","error_description":"Access token format is not valid"}, AND header `WWW-Authenticate: Bearer realm=<pool issuer>, error=INVALID_TOKEN`.
   Observe: the status and body are right; no WWW-Authenticate header is present.
4. Repeat with `Authorization: Bearer <the non-openid access token>` (expect 401, error_description "Access token does not contain the 'openid' scope", challenge error=INVALID_TOKEN) and with no Authorization header at all (expect 400, error_description "Authorization header required, but missing from request", challenge error=INVALID_REQUEST).
5. Positive control: sign in through the hosted UI, exchange the code, and GET /oauth2/userInfo with that openid-scoped access token — expect 200 with sub/email/email_verified/username matching AdminGetUser.
6. Re-replay cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

Cause 3 (check cognito-idp.provisioned-limit-numeric-precision-preserved):
1. On a fresh account/emulator, call GetProvisionedLimit(LimitDefinition={LimitClass: "API_CATEGORY", Attributes: {"Category": "UserCreation"}}) and note FreeLimitValue and ProvisionedLimitValue (they are equal — nothing has been provisioned).
2. Call UpdateProvisionedLimit(LimitDefinition=<the same>, RequestedLimitValue=<that ProvisionedLimitValue>).
   Expect: HTTP 400, InvalidParameterException, message `Requested value is the same as the current provisioned limit`.
   Observe: HTTP 200, the limit echoed back.
3. Confirm the refusal does not regress the neighbouring branches: UpdateProvisionedLimit with FreeLimitValue + 1 must still answer either ServiceQuotaExceededException `Requested value <n> exceeds Service Quota ceiling of <ceiling>` with the stored value unchanged, or a 200 that round-trips the exact integer through GetProvisionedLimit; and a value BELOW FreeLimitValue must keep its own InvalidParameterException.
4. Re-replay cognito-idp.provisioned-limit-numeric-precision-preserved.
