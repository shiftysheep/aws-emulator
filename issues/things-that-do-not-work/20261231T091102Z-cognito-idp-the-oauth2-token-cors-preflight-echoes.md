Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors|run#28|AssertionError|assert (status, answered) == (200, allowed), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 607cb6035556c10b8346b537405102f7f0fb4137

# cognito-idp: the /oauth2/token CORS preflight echoes Access-Control-Request-Headers verbatim instead of answering the normalised, comma-space separated Access-Control-Allow-Headers list

> _Note: this issue was identified against the code base at commit `607cb6035556c10b8346b537405102f7f0fb4137`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TokenEndpoint

## Description
This issue carries ONE root cause.

Context, not coverage: 20261229T150238Z-cognito-idp-6-net-new-causes-oauth2-token.md (resolved) covered the MISSING cross-origin headers on this endpoint (Access-Control-Allow-Credentials and Vary), and 20261230T225320Z-cognito-idp-3-net-new-causes-oauth2-token--r2.md (open) covers the missing Content-Type on token answers. Both of those surfaces are now correct in this replay — the granted answer's header set assertion passes — and neither names the preflight's Access-Control-Allow-Headers VALUE, which is what diverges here.

=== Cause 1 of 1: the preflight's Access-Control-Allow-Headers is the raw request header value, not the normalised list ===

AWS: recorded behavior only — the hosted authorization-server endpoints are not members of this service's Smithy model. Recorded behavior of /oauth2/token's OPTIONS preflight from a browser origin: HTTP 200 carrying Access-Control-Allow-Origin: <the request's Origin>, Access-Control-Allow-Credentials: true, Vary: Access-Control-Request-Headers, Access-Control-Allow-Methods: POST, Access-Control-Max-Age: 1800, and Access-Control-Allow-Headers listing the headers named in the request's Access-Control-Request-Headers as a comma-AND-SPACE separated list — the endpoint re-serialises the requested header names into a canonical list rather than echoing the request's own string. For a preflight asking `Access-Control-Request-Headers: authorization,content-type` the recorded answer is `Access-Control-Allow-Headers: authorization, content-type`. The separator (`, `) and the fixed-value headers (POST, true, 1800, Access-Control-Request-Headers) are the requirement; the header NAMES in the list and the origin come from the request.

Emulator: the same preflight answers HTTP 200 with every other CORS header correct — access-control-allow-origin echoing the origin, access-control-allow-credentials: true, vary: Access-Control-Request-Headers, access-control-allow-methods: POST, access-control-max-age: 1800 — but access-control-allow-headers is `authorization,content-type`: the Access-Control-Request-Headers value copied through byte for byte, with no re-serialisation. The granted and refused cross-origin POSTs ahead of the preflight both pass, so the divergence is confined to how the preflight builds this one header value.

Why: a client or intermediary that compares the allowed-header list against a canonical rendering of what it asked for — an SDK or gateway that re-serialises header lists, a CORS-policy conformance test, or a cache keyed on the response header value — sees a different string from the one AWS serves for the same request, so an emulator-backed test of a single-page app's token exchange cannot be compared byte-for-byte with the real endpoint. The emulator also inherits any malformed spacing a hostile or sloppy client puts in Access-Control-Request-Headers instead of emitting its own canonical list.

Fix: the preflight (OPTIONS) response construction of the hosted /oauth2/* endpoints in the cognito-idp service: parse Access-Control-Request-Headers into header names and re-serialise them joined by `, ` for Access-Control-Allow-Headers, rather than forwarding the request header's raw value.

Traces: cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors.

## Evidence
From one replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator up and serving: bootstrap_signal false; 1477/1551 passed, 62 mismatched, 12 errored, 0 skipped, 0 unloadable; service cognito-idp 1130/1183).

cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors (verdict: mismatch):
```
File "check_cognito_idp_oauth2_token_endpoint_answers_a_browser_origin_with_cors.py", line 93, in run
    assert (status, answered) == (200, allowed), (
AssertionError: the preflight answered HTTP 200 with CORS headers {'access-control-allow-methods': 'POST', 'access-control-allow-headers': 'authorization,content-type', 'access-control-max-age': '1800', 'access-control-allow-origin': 'https://app.example.com', 'access-control-allow-credentials': 'true', 'vary': 'Access-Control-Request-Headers'}
```
Request: OPTIONS <token_endpoint> with Origin: <origin>, Access-Control-Request-Method: POST, Access-Control-Request-Headers: `authorization,content-type`.
Expected: HTTP 200 with access-control-allow-origin: <origin>, access-control-allow-credentials: true, vary: Access-Control-Request-Headers, access-control-allow-methods: POST, access-control-max-age: 1800 and access-control-allow-headers: `authorization, content-type`.
Actual:   HTTP 200 with every one of those correct EXCEPT access-control-allow-headers, which is `authorization,content-type` — the request's own Access-Control-Request-Headers value echoed unchanged (no space after the comma).
The two legs before the preflight passed: the granted cross-origin POST carried exactly {access-control-allow-origin: <origin>, access-control-allow-credentials: true, vary: Access-Control-Request-Headers} with a token naming the requesting client, and the wrong-secret POST answered HTTP 400 {"error": "invalid_client", "error_description": "invalid_client_secret"} with the same header set.
The origin value and the particular header names are the request's values filling the template; the requirement is that the allowed-header list is re-serialised with `, ` separators.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateUserPool(PoolName=<name>); CreateResourceServer(UserPoolId=<pool>, Identifier=<api>, Name="catalog", Scopes=[{ScopeName: "items.read", ScopeDescription: "read items"}]).
3. CreateUserPoolClient(UserPoolId=<pool>, GenerateSecret=true, AllowedOAuthFlowsUserPoolClient=true, AllowedOAuthFlows=["client_credentials"], AllowedOAuthScopes=["<api>/items.read"]); CreateUserPoolDomain(UserPoolId=<pool>, Domain=<prefix>).
4. GET {issuer}/.well-known/openid-configuration and take `token_endpoint`.
5. Send OPTIONS to that token endpoint with headers Origin: https://app.example.com, Access-Control-Request-Method: POST, Access-Control-Request-Headers: authorization,content-type.
   Expect: HTTP 200 with Access-Control-Allow-Origin: https://app.example.com, Access-Control-Allow-Credentials: true, Vary: Access-Control-Request-Headers, Access-Control-Allow-Methods: POST, Access-Control-Max-Age: 1800, Access-Control-Allow-Headers: `authorization, content-type`.
   Observe: all of those except Access-Control-Allow-Headers, which comes back as `authorization,content-type`.
6. Repeat the preflight with Access-Control-Request-Headers written with varied spacing (e.g. `authorization , content-type`) and confirm the answer is the same canonical `authorization, content-type` list rather than the request's string.
7. Keep the already-correct legs passing: a cross-origin POST with the right client secret (HTTP 200, token for the requesting client) and with a wrong secret (HTTP 400 {"error": "invalid_client", "error_description": "invalid_client_secret"}), both carrying Access-Control-Allow-Origin: <origin>, Access-Control-Allow-Credentials: true and Vary: Access-Control-Request-Headers.
8. Re-replay cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors.
