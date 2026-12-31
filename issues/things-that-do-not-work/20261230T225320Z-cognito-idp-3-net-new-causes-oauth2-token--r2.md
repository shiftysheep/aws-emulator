Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens cognito-idp.update-provisioned-limit-out-of-range-value-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token|run#23|AssertionError|assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
Issue-Key: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens|run#21|AssertionError|assert challenge == f"Bearer realm={realm}, error={want_error}", (
Issue-Key: cognito-identity-provider|UpdateProvisionedLimit|InvalidParameterException
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 43fd97e5eef5432a5864f42033636c8a29c1ca6a

# cognito-idp: 3 net-new causes — /oauth2/token answers still carry no Content-Type, /oauth2/userInfo refusals still carry no WWW-Authenticate challenge, and UpdateProvisionedLimit now refuses the free rate on an account that has provisioned nothing

> _Note: this issue was identified against the code base at commit `43fd97e5eef5432a5864f42033636c8a29c1ca6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
REOPENS 20261226T183401Z-cognito-idp-3-net-new-causes-oauth2-token.md: its fix left the call refused.

That resolved issue named exactly these three surfaces (the /oauth2/token Content-Type, the /oauth2/userInfo WWW-Authenticate challenge, and the UpdateProvisionedLimit no-op comparison). Causes 1 and 2 below are unchanged from it — the two headers still never reach the client. Cause 3 is the other side of its Cause 3: the comparison was widened until UpdateProvisionedLimit now REFUSES a request AWS accepts, so the operation is refused where the recording succeeds. None of these is being reported as a new defect.

This issue carries THREE root causes. A fixer must close ALL THREE before submitting; each cause names its own failing check ids below. Causes 1 and 2 are both a response header the hosted authorization server sets in code but that never reaches the wire and plausibly share one mechanism, but they are two distinct observable divergences on two different endpoints and each must be confirmed by its own check.

=== Cause 1 of 3: a served /oauth2/token grant answers with NO Content-Type header ===

AWS: recorded behavior only — the hosted OAuth2 endpoints are not members of this service's Smithy model (the nearest modeled surfaces are InitiateAuth and GetTokensFromRefreshToken, which are JSON-1.1 RPC operations, not these REST endpoints). Recorded behavior of a pool's hosted authorization server: every answer of /oauth2/token, the grants and the refusals alike, is a JSON document typed `Content-Type: application/json;charset=UTF-8`. The entire header value is FIXED text for this endpoint — nothing in it is taken from the request, the pool or the app client. RFC 6749 section 5.1 requires the token response to be JSON-typed, and the emulator's own code already states the same requirement (a JSON media-type constant set on every answer the hosted OAuth2 module builds).

Emulator: a `grant_type=refresh_token` exchange at the pool's published token endpoint answers HTTP 200 with a correct JSON body — the check's `status == 200` assertion passes and the body parses and carries exactly [access_token, expires_in, id_token, token_type] — but the response carries NO Content-Type header at all: `headers.get('Content-Type')` is None. The three refusal legs before it also pass on status and body, so only the header diverges. The header the handler sets does not survive to the wire; the answer is served untyped.

Why: a client that selects its parser from the response media type — every spec-compliant OAuth 2.0 / OIDC client library, and any gateway or proxy in front of one — cannot tell that the token response is JSON. It either refuses the response outright (RFC 6749 section 5.1) or treats the body as opaque bytes, so the token exchange fails against the emulator even though the body is correct. Caching and content-negotiation intermediaries mistype the response as well.

Fix: the response construction of the hosted OAuth2 endpoints in the cognito-idp crate and whatever carries that response to the wire — the module that serves /oauth2/* and the routing seam that returns its response. Headers an OAuth2 answer sets must be delivered, not dropped.

Traces: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

=== Cause 2 of 3: every /oauth2/userInfo refusal answers with NO WWW-Authenticate challenge ===

AWS: recorded behavior only (same non-modeled hosted surface). Recorded behavior of the user-info endpoint, which RFC 6750 section 3 requires of a protected resource that refuses a bearer credential: each refusal carries `WWW-Authenticate: Bearer realm=<issuer>, error=<ERROR_CLASS>`. The structure is fixed text — the scheme token `Bearer`, then `realm=` and `, error=`, both values unquoted — and its two variable parts come from state and from the refusal itself: `realm` is the refusing pool's token ISSUER (the URL under which that pool publishes `.well-known/openid-configuration` and `jwks.json`, i.e. `<cognito-idp endpoint>/<UserPoolId>`), and `error` is the body's own `error` code spelled in UPPER CASE, so header and body cannot disagree. All three recorded refusals of this endpoint carry one: a malformed token -> HTTP 401 {"error":"invalid_token","error_description":"Access token format is not valid"} with `error=INVALID_TOKEN`; an access token without the `openid` scope -> HTTP 401 {"error":"invalid_token","error_description":"Access token does not contain the 'openid' scope"} with `error=INVALID_TOKEN`; no Authorization header -> HTTP 400 {"error":"invalid_request","error_description":"Authorization header required, but missing from request"} with `error=INVALID_REQUEST`. A given run's host, port and pool id only FILL the realm template and are not themselves the requirement.

Emulator: the refusals are otherwise exactly right — the combined (status, body) assertion for the malformed-token leg passes before the header assertion is reached, so the status 401, the error code `invalid_token` and the message `Access token format is not valid` are all correct — but the response carries NO WWW-Authenticate header at all. The check renders `(challenge or '')`, so the reported empty string means the header is ABSENT, not differently worded. The challenge the bearer-refusal path sets is not delivered.

Why: WWW-Authenticate is the one machine-readable signal RFC 6750 gives a client about WHICH protection space refused it and WHY. An OAuth client, API gateway or reverse proxy uses it to decide whether to refresh the credential and against which issuer to re-authenticate. With no challenge at all a 401 is indistinguishable from any other failure, so automatic token refresh never triggers and the caller is stuck on a dead access token.

Fix: the same hosted-OAuth2 response path as Cause 1, for the user-info endpoint's refusals — the WWW-Authenticate set by the bearer-refusal helper must reach the client, carrying the refusing pool's issuer as `realm` and the body's own `error` code upper-cased.

Traces: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

=== Cause 3 of 3: UpdateProvisionedLimit refuses the in-range value a read publishes on an account that has never provisioned a rate ===

AWS: Smithy — UpdateProvisionedLimit{LimitDefinition: LimitDefinitionType @required, RequestedLimitValue: IntegerType @required} -> {Limit: LimitType @required}; modeled errors InvalidParameterException(400), ServiceQuotaExceededException(400), NotAuthorizedException(403), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500). LimitType.ProvisionedLimitValue (@required, "the rate that Amazon Cognito currently enforces for your account") and LimitType.FreeLimitValue (@required) are both always serialized, so a read of an unadjusted account reports ProvisionedLimitValue equal to FreeLimitValue and a client cannot tell from the wire whether a rate was ever explicitly provisioned. Recorded behavior: on a LimitDefinition the account has NOT adjusted, UpdateProvisionedLimit with RequestedLimitValue set to the value GetProvisionedLimit publishes is ACCEPTED — HTTP 200 with Limit.ProvisionedLimitValue equal to the requested value — and a value far beyond the account's Service Quotas ceiling is refused HTTP 400 ServiceQuotaExceededException with the stored value unchanged. The refusal message text for InvalidParameterException is free-form in the model (recorded behavior only).

Emulator: GetProvisionedLimit(LimitDefinition={LimitClass: API_CATEGORY, Attributes:{Category: UserAuthentication}}) is read, and UpdateProvisionedLimit with RequestedLimitValue set to exactly that published value is REFUSED HTTP 400 InvalidParameterException with the message `Requested value is the same as the current provisioned limit`. The refusal lands on the check's positive control, so the out-of-range leg that should answer ServiceQuotaExceededException is never reached and the operation's quota-ceiling branch is now unverifiable. The no-op comparison is being made against the value a READ publishes (which falls back to the free rate) rather than against an explicitly provisioned rate, so the FIRST adjustment of a LimitDefinition is refused.

This is a narrow correction, not a revert: the sibling check cognito-idp.provisioned-limit-numeric-precision-preserved PASSES in this replay and requires the no-op refusal to keep firing (HTTP 400 InvalidParameterException, message exactly `Requested value is the same as the current provisioned limit` — the whole sentence is fixed text, nothing interpolated, no trailing full stop) once a rate HAS been explicitly provisioned at that value. Hypothesis: AWS decides the no-op against an explicitly provisioned rate, and treats the free rate reported by default as "nothing provisioned", so the two recordings are consistent. Both branches must hold after the fix.

Why: a caller that re-asserts its desired limit — the idempotent "ensure the limit is N" idiom, every quota-reconciliation loop, and any bootstrap that sets a category to its free rate — is told by AWS that the request succeeded and by the emulator that its parameter is invalid. The 400 is unrecoverable for that client: there is no request it can make to reach the state it asked for, and no wire-visible way to tell that the rate it asked for is already in force. It also masks the ServiceQuotaExceededException branch entirely, so code handling the real ceiling refusal is never exercised.

Fix: the no-op comparison in the provisioned-limit state of the cognito-idp crate, surfaced through the refusal mapping of the UpdateProvisionedLimit handler. A RequestedLimitValue equal to the published ProvisionedLimitValue must be ACCEPTED (HTTP 200, the value echoed) when no rate has been explicitly provisioned for that LimitDefinition, and must still be refused HTTP 400 InvalidParameterException `Requested value is the same as the current provisioned limit` when that exact rate was explicitly provisioned by an earlier UpdateProvisionedLimit; a value beyond the account's Service Quotas ceiling must still be refused ServiceQuotaExceededException with the stored value unchanged.

Traces: cognito-idp.update-provisioned-limit-out-of-range-value-rejected (and the passing cognito-idp.provisioned-limit-numeric-precision-preserved, which pins the branch that must be preserved).

## Evidence
All three causes come from one replay of simparity-behavioral-aws-v1 against the emulator built from this checkout. The emulator is up and serving (bootstrap_signal false; 1471/1551 checks passed, 68 mismatched, 12 errored, 0 skipped, 0 unloadable; service cognito-idp 1125/1183). These are the only three failing checks in the whole report that are marked neither ALREADY FILED (stub-blocked) nor OWNED by an open issue; every other failure in the report is marked OWNED and was skipped.

Cause 1 — cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token (verdict: mismatch):
```
File "check_cognito_idp_oauth2_token_refresh_grant_returns_new_access_token_without_refresh_token.py", line 84, in run
    assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
AssertionError: token response Content-Type was None
```
The three refusal legs ahead of it all passed — a garbage refresh_token -> (400, {"error":"invalid_grant"}), an unknown client_id -> (400, {"error":"invalid_client"}), and a refresh grant with no refresh_token -> (400, {"error":"invalid_request","error_description":"invalid_refresh_token"}) — and the served grant's own `status == 200` assertion passed, so only the header diverges.
Expected: HTTP 200 with header `Content-Type: application/json;charset=UTF-8` (the whole value is fixed text for this endpoint).
Actual: HTTP 200 with no Content-Type header at all (None).

Cause 2 — cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens (verdict: mismatch):
```
File "check_cognito_idp_oauth2_userinfo_returns_claims_and_rejects_bad_tokens.py", line 96, in run
    assert challenge == f"Bearer realm={realm}, error={want_error}", (
AssertionError: userInfo with a malformed token: WWW-Authenticate was '', expected realm <issuer>, error=INVALID_TOKEN
```
The assertion immediately before it — `(status, _json(body)) == (401, {"error": "invalid_token", "error_description": "Access token format is not valid"})` — passed, so the status, error code and error message of the refusal are all correct and only the challenge header is missing. The reported value is the empty string because the check renders `(challenge or '')`: the header is ABSENT, not differently worded.
Expected on each of the three refusals: `WWW-Authenticate: Bearer realm=<the refusing pool's issuer URL>, error=INVALID_TOKEN` (malformed token, 401); `... error=INVALID_TOKEN` (token without the openid scope, 401); `... error=INVALID_REQUEST` (no Authorization header, 400). Fixed structure, realm taken from the pool's issuer, error taken from the body's own `error` code upper-cased.
Actual: no WWW-Authenticate header on the refusal at all. The host and port inside the realm are per-environment values and are not part of the requirement.

Cause 3 — cognito-idp.update-provisioned-limit-out-of-range-value-rejected (verdict: error):
```
File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit
```
The check read GetProvisionedLimit(LimitDefinition={LimitClass: "API_CATEGORY", Attributes: {"Category": "UserAuthentication"}}), took `current_value = Limit.ProvisionedLimitValue`, and issued its positive control UpdateProvisionedLimit(LimitDefinition=<the same>, RequestedLimitValue=current_value).
Expected: HTTP 200 with Limit.ProvisionedLimitValue == current_value, after which UpdateProvisionedLimit(RequestedLimitValue=2000000000) is refused HTTP 400 ServiceQuotaExceededException and GetProvisionedLimit still reports current_value.
Actual: HTTP 400 InvalidParameterException "Requested value is the same as the current provisioned limit", raised on the positive control, so the out-of-range ServiceQuotaExceededException leg and the unchanged-value re-read were never reached. The category UserAuthentication and the account's particular rate are the request's values filling the template; the requirement is the relation (RequestedLimitValue equal to the published ProvisionedLimitValue on a LimitDefinition no earlier call adjusted must be accepted), not any literal number.
Counterpart evidence: cognito-idp.provisioned-limit-numeric-precision-preserved PASSES in this same replay, and it asserts the opposite outcome once a rate has been explicitly provisioned — so the refusal branch exists for a reason and must survive the fix.

## Steps to Reproduce
Cause 1 (check cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token):
1. CreateUserPool; CreateUserPoolClient with ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], AccessTokenValidity=30, IdTokenValidity=45, TokenValidityUnits={AccessToken: minutes, IdToken: minutes}; CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>).
2. GET {issuer}/.well-known/openid-configuration and read `token_endpoint`.
3. AdminCreateUser(MessageAction=SUPPRESS) + AdminSetUserPassword(Permanent=true); AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to obtain a refresh token.
4. POST that token endpoint with Content-Type: application/x-www-form-urlencoded and body `grant_type=refresh_token&client_id=<clientId>&refresh_token=<the refresh token>`.
   Expect: HTTP 200, header `Content-Type: application/json;charset=UTF-8`, body members exactly [access_token, expires_in, id_token, token_type].
   Observe: HTTP 200 with the right body but NO Content-Type header.
5. Also confirm the refusal answers of the same endpoint carry that media type — they are JSON documents too.
6. Re-replay cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

Cause 2 (check cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens):
1. CreateUserPool; CreateUserPoolClient with AllowedOAuthFlows=[code], AllowedOAuthScopes=[openid, email], AllowedOAuthFlowsUserPoolClient=true, CallbackURLs=[https://example.com/callback], SupportedIdentityProviders=[COGNITO], ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]; CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>).
2. AdminCreateUser with email + email_verified=true; AdminSetUserPassword(Permanent=true); AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) for an access token WITHOUT the openid scope.
3. GET /oauth2/userInfo on the pool's hosted domain with `Authorization: Bearer not-a-jwt`.
   Expect: HTTP 401, body {"error":"invalid_token","error_description":"Access token format is not valid"}, AND header `WWW-Authenticate: Bearer realm=<pool issuer>, error=INVALID_TOKEN`.
   Observe: status and body right; no WWW-Authenticate header present.
4. Repeat with `Authorization: Bearer <the non-openid access token>` (expect 401, error_description "Access token does not contain the 'openid' scope", challenge error=INVALID_TOKEN) and with no Authorization header at all (expect 400, error_description "Authorization header required, but missing from request", challenge error=INVALID_REQUEST).
5. Positive control: sign in through the hosted UI, exchange the authorization code, and GET /oauth2/userInfo with that openid-scoped access token — expect 200 with sub/email/email_verified/username matching AdminGetUser.
6. Re-replay cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

Cause 3 (check cognito-idp.update-provisioned-limit-out-of-range-value-rejected):
1. On a fresh emulator, call GetProvisionedLimit(LimitDefinition={LimitClass: "API_CATEGORY", Attributes: {"Category": "UserAuthentication"}}) and note Limit.ProvisionedLimitValue (nothing has been provisioned, so it equals FreeLimitValue).
2. Call UpdateProvisionedLimit(LimitDefinition=<the same>, RequestedLimitValue=<that ProvisionedLimitValue>).
   Expect: HTTP 200 with Limit.ProvisionedLimitValue equal to the requested value.
   Observe: HTTP 400 InvalidParameterException "Requested value is the same as the current provisioned limit".
3. Then call UpdateProvisionedLimit(LimitDefinition=<the same>, RequestedLimitValue=2000000000).
   Expect: HTTP 400 ServiceQuotaExceededException, and GetProvisionedLimit still reporting the value from step 1.
4. Regression guard — the branch that must NOT be lost: after an UpdateProvisionedLimit that explicitly provisions a rate R for a LimitDefinition, a second UpdateProvisionedLimit with RequestedLimitValue=R for that same LimitDefinition must still be refused HTTP 400 InvalidParameterException with the message exactly `Requested value is the same as the current provisioned limit` (fixed text, nothing interpolated, no trailing full stop), leaving the stored value untouched.
5. Re-replay cognito-idp.update-provisioned-limit-out-of-range-value-rejected AND cognito-idp.provisioned-limit-numeric-precision-preserved; both must pass.
