Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes|run#25|AssertionError|assert claims["iss"] == issuer, "the token's iss is not the pool's issuer at the API endpoint"
Issue-Key: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token|run#23|AssertionError|assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
Issue-Key: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens|run#21|AssertionError|assert challenge == f"Bearer realm={realm}, error={want_error}", (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: acb467a105dae11a16caddae6cffe5ca41632815

# cognito-idp: 3 net-new causes on the hosted OAuth2 endpoints — the client_credentials access token's iss is not the pool's issuer, /oauth2/token answers without a Content-Type, and /oauth2/userInfo refusals carry no WWW-Authenticate

> _Note: this issue was identified against the code base at commit `acb467a105dae11a16caddae6cffe5ca41632815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Oauth2Token

## Description
Three net-new root causes on the pool's hosted OAuth2 surface, all in service cognito-idp. Each must be closed before this issue is submitted.

Cause 1 of 3: the access token a client_credentials grant mints at /oauth2/token does not carry the pool's issuer in its iss claim (1 check: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes).
AWS: the hosted /oauth2/token endpoint is not in the Smithy model (recorded behavior only). The recording shows an M2M access token whose iss claim is the pool's OIDC issuer — the URL under which the pool serves .well-known/openid-configuration and .well-known/jwks.json, i.e. https://cognito-idp.<region>.amazonaws.com/<userPoolId> in AWS, and in replay the pool's issuer at the service endpoint the client is configured with. The fixed text is the scheme+host of the pool's own issuer; the variable parts are the Region and the pool id. That same URL is where the check then fetches the JWKS keyed by the token's kid, so iss and the key-publication address must be the one host.
Emulator: the grant succeeds (200, the scope/token_use/client_id/sub/exp claims all match) but the token's iss is a different authority than the pool's issuer at the API endpoint; the assertion compares claims["iss"] to <endpoint>/<poolId> and fails. The open issues 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md, 20261111T061507Z-cognito-idp-3-net-new-causes-the-id.md and 20261122T054242Z-cognito-idp-3-net-new-causes-id-token.md record the same divergence for the ID token minted through the API (iss = the bare emulator endpoint / an unserved cognito-idp.<region>.localhost host); none of them carries this check's replay key, and none mentions the client_credentials token minted at the hosted token endpoint, so this path is not covered by them.
Why: a machine-to-machine client validates an access token by matching iss against the configured issuer and then fetching <iss>/.well-known/jwks.json. An iss that is not the pool's issuer makes every library-side verification fail (or sends the client to a host that publishes no keys), so no resource server can accept an M2M token.
Fix: the token minting used by the hosted /oauth2/token client_credentials grant — the issuer it stamps into iss must be the same pool-issuer URL the discovery document and JWKS are served under, as the API-minted tokens must be.
Traces: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes.

Cause 2 of 3: a successful /oauth2/token response carries no Content-Type header (1 check: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token).
AWS: recorded behavior only (the hosted token endpoint is not modeled). A 200 from /oauth2/token is a JSON document served with the response header Content-Type: application/json;charset=UTF-8 — the whole header value is fixed text, nothing in it comes from the request or the pool. In this check every other requirement of the refresh grant already matches (the 400 invalid_grant / invalid_client / invalid_request refusals, and the 200 is reached).
Emulator: the refresh grant answers HTTP 200 with the expected body but with NO Content-Type header at all (the assertion reports Content-Type was None).
Why: a client that selects its parser from the response media type (any OAuth/OIDC library, and browsers reading the response) gets an untyped body; a browser in particular will not treat it as JSON, so the token exchange breaks even though the payload is right.
Fix: the hosted OAuth2 token-endpoint handler's response serializer — it must set Content-Type: application/json;charset=UTF-8 on the grant responses (the refusal bodies are JSON too and must be typed the same way).
Traces: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

Cause 3 of 3: /oauth2/userInfo refusals omit the WWW-Authenticate challenge header (1 check: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens).
AWS: recorded behavior only (userInfo is not in the Smithy model). Every refusal of GET /oauth2/userInfo carries a WWW-Authenticate response header of the form `Bearer realm=<issuer>, error=<ERROR>`: the fixed text is `Bearer realm=`, the `, error=` separator and the uppercase error token; the variable part is the realm, which is the pool's issuer URL (https://cognito-idp.<region>.amazonaws.com/<userPoolId> in AWS, the pool's issuer at the service endpoint in replay). The error token is fixed per refusal class — INVALID_TOKEN for the 401 {"error":"invalid_token"} answers (a malformed bearer token: "Access token format is not valid"; a token without the openid scope: "Access token does not contain the 'openid' scope") and INVALID_REQUEST for the 400 {"error":"invalid_request","error_description":"Authorization header required, but missing from request"}.
Emulator: the statuses and JSON bodies of all three refusals match, but the response carries no WWW-Authenticate header (the assertion reports it as the empty string for the first refusal, a malformed token, where `Bearer realm=<issuer>, error=INVALID_TOKEN` is required).
Why: an OAuth client or API gateway reads WWW-Authenticate to learn which realm rejected it and why, and to decide whether to refresh and retry; with no challenge header the 401 is indistinguishable from any other failure and the client cannot drive the documented recovery.
Fix: the hosted /oauth2/userInfo handler's refusal path — it must emit the Bearer challenge header beside each error body, with realm set to the pool's issuer and the error token matching the error class.
Traces: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

## Evidence
Cause 1 — cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes:
```
File "check_cognito_idp_oauth2_client_credentials_token_carries_resource_server_scopes.py", line 86, in run
    assert claims["iss"] == issuer, "the token's iss is not the pool's issuer at the API endpoint"
AssertionError: the token's iss is not the pool's issuer at the API endpoint
```
Expected: the client_credentials access token's iss == the pool's issuer (<service endpoint>/<userPoolId>), which is also the base of the .well-known/jwks.json the token's kid resolves against.
Actual: a different authority (the value is not printed by the assertion; the sibling open issues record the emulator stamping the bare listener endpoint / an unserved cognito-idp.<region>.localhost authority).
Not part of the requirement: the generated pool id, app-client id, resource-server identifier, kid, and the host:port of the replay endpoint.

Cause 2 — cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token:
```
File "check_cognito_idp_oauth2_token_refresh_grant_returns_new_access_token_without_refresh_token.py", line 84, in run
    assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
AssertionError: token response Content-Type was None
```
Expected: HTTP 200 with header `Content-Type: application/json;charset=UTF-8` (entirely fixed text).
Actual: HTTP 200 with no Content-Type header.

Cause 3 — cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens:
```
File "check_cognito_idp_oauth2_userinfo_returns_claims_and_rejects_bad_tokens.py", line 96, in run
    assert challenge == f"Bearer realm={realm}, error={want_error}", (
AssertionError: userInfo with a malformed token: WWW-Authenticate was '', expected realm <issuer>, error=INVALID_TOKEN
```
Expected: each refusal answers with `WWW-Authenticate: Bearer realm=<pool issuer>, error=INVALID_TOKEN` (401 invalid_token cases) or `... error=INVALID_REQUEST` (the 400 missing-Authorization case), beside the already-matching status and JSON body.
Actual: no WWW-Authenticate header on the refusal.
Not part of the requirement: the realm's concrete host:port and pool id in any single run.

## Steps to Reproduce
Cause 1:
1. cognito-idp:CreateUserPool; CreateResourceServer(Identifier=<id>, Scopes=[entries.read, entries.write]); CreateUserPoolClient(GenerateSecret=true, AllowedOAuthFlowsUserPoolClient=true, AllowedOAuthFlows=['client_credentials'], AllowedOAuthScopes=[<id>/entries.read, <id>/entries.write]); CreateUserPoolDomain(Domain=<prefix>).
2. GET <issuer>/.well-known/openid-configuration to read token_endpoint, then POST grant_type=client_credentials to it with HTTP Basic client authentication.
   Expect: 200, and the access token's iss == <issuer> (the same URL the discovery document and jwks.json are served under).
   Observe: iss is a different authority than the pool's issuer at the service endpoint.

Cause 2:
1. Create a pool, a client with ALLOW_ADMIN_USER_PASSWORD_AUTH + ALLOW_REFRESH_TOKEN_AUTH and AccessTokenValidity=30 minutes, a prefix domain, and a user with a permanent password; AdminInitiateAuth to get a refresh token.
2. POST grant_type=refresh_token&client_id=<id>&refresh_token=<rt> to the published token_endpoint.
   Expect: HTTP 200 with Content-Type: application/json;charset=UTF-8.
   Observe: HTTP 200 with no Content-Type header.

Cause 3:
1. Create a pool with a client allowing the code flow and scopes openid+email, a prefix domain, and a confirmed user.
2. GET <domain>/oauth2/userInfo with (a) Authorization: Bearer not-a-jwt, (b) an access token lacking the openid scope, (c) no Authorization header.
   Expect: 401/401/400 with the documented JSON bodies AND `WWW-Authenticate: Bearer realm=<pool issuer>, error=INVALID_TOKEN|INVALID_REQUEST`.
   Observe: the bodies and statuses match; the WWW-Authenticate header is absent.
3. Replay the three check ids in trace_ids to confirm a fix.
