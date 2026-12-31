Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.oauth2-token-undefined-resource-server-scope-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.oauth2-token-undefined-resource-server-scope-rejected|run#21|AssertionError|assert (status, body) == (400, {"error": "invalid_scope"}), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 607cb6035556c10b8346b537405102f7f0fb4137

# cognito-idp: /oauth2/token refuses a client_credentials request for an UNDEFINED resource-server scope with invalid_grant instead of invalid_scope

> _Note: this issue was identified against the code base at commit `607cb6035556c10b8346b537405102f7f0fb4137`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TokenEndpoint

## Description
REOPENS 20261229T150238Z-cognito-idp-6-net-new-causes-oauth2-token.md: its fix left the call refused.

That resolved issue's Cause 1 changed the error-code mapping of the /oauth2/token scope check so that a client_credentials request asking for a scope OUTSIDE the client's AllowedOAuthScopes answers HTTP 400 {"error": "invalid_grant"} (the two checks it named now pass). The mapping was widened to every scope problem, so the neighbouring class — a scope the RESOURCE SERVER does not define at all — is now refused with that same code instead of the one AWS uses, and the refusal is still wrong on the wire. This is not being reported as a new defect; it is the other side of that fix.

This issue carries ONE root cause. A fixer must close it and keep the branch the resolved issue pinned (a scope that IS defined but is outside the client's AllowedOAuthScopes must still answer invalid_grant) before submitting.

=== Cause 1 of 1: an undefined resource-server scope at /oauth2/token answers invalid_grant, not invalid_scope ===

AWS: recorded behavior only — the hosted authorization-server endpoints (/oauth2/token, /oauth2/userInfo, /oauth2/authorize) are NOT members of this service's Smithy model; the nearest modeled surfaces are the control-plane operations CreateResourceServer (Scopes: ResourceServerScopeListType, the set of scope names a resource server defines) and CreateUserPoolClient (AllowedOAuthScopes: ScopeListType, with its own modeled error ScopeDoesNotExistException(400) — the model itself distinguishes 'this scope does not exist' from the other scope refusals). Recorded behavior of the hosted token endpoint for the client_credentials grant, and the classification RFC 6749 section 5.2 defines: a requested scope that the pool's resource server does NOT define is refused with HTTP 400 and the JSON body {"error": "invalid_scope"}, with no token issued. The body is exactly that one member — fixed text, nothing interpolated from the request. The neighbouring classes are distinct and must stay distinct: a scope that the resource server DOES define but which is not in the app client's AllowedOAuthScopes is refused HTTP 400 {"error": "invalid_grant"} (pinned by the two checks of the resolved issue, both passing in this replay), and an undefined scope requested ALONGSIDE a defined, allowed scope is not a refusal at all — it is dropped, the request is granted HTTP 200 and the access token's `scope` claim holds only the defined scope.

Emulator: with a resource server defining only `<identifier>/orders.list` and an app client whose AllowedOAuthFlows=[client_credentials] and AllowedOAuthScopes=[<identifier>/orders.list], a POST to the pool's published token endpoint with grant_type=client_credentials and scope=<identifier>/orders.cancel (a scope name the resource server never defined) answers HTTP 400 with body {"error": "invalid_grant"}. The status is right and no token is issued; only the error code diverges. The positive control immediately before it — the same request with the defined scope — answered HTTP 200 with scope=<identifier>/orders.list, so the endpoint, the domain and the client authentication are all working.

Why: an OAuth 2.0 client branches on the error code to choose its recovery. `invalid_scope` tells it the scope string itself is not a scope of this authorization server, so it must correct its scope configuration; `invalid_grant` tells it the grant/credential is at fault, so a conforming client library re-authenticates, re-registers the client or retries the same bad scope rather than reporting the misconfigured scope. The two classes also carry different operational meanings (a typo in a scope name vs. a client that was never entitled), so an operator reading the emulator's answer is pointed at the wrong resource.

Fix: the scope-resolution branch of the /oauth2/token client_credentials grant in the hosted-UI/OAuth2 endpoint layer of the cognito-idp service, and the error-code mapping it feeds. The branch must separate 'the resource server does not define this scope' (-> 400 invalid_scope) from 'defined but not allowed for this client' (-> 400 invalid_grant), and must keep dropping an undefined scope silently when at least one defined, allowed scope is also requested (-> 200 with only the defined scope in the token's scope claim).

Traces: cognito-idp.oauth2-token-undefined-resource-server-scope-rejected.

## Evidence
From one replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator up and serving: bootstrap_signal false; 1477/1551 checks passed, 62 mismatched, 12 errored, 0 skipped, 0 unloadable; service cognito-idp 1130/1183).

cognito-idp.oauth2-token-undefined-resource-server-scope-rejected (verdict: mismatch):
```
File "check_cognito_idp_oauth2_token_undefined_resource_server_scope_rejected.py", line 74, in run
    assert (status, body) == (400, {"error": "invalid_scope"}), (
AssertionError: the undefined scope returned HTTP 400 with {'error': 'invalid_grant'}, expected 400 invalid_scope
```
Expected: HTTP 400 with body exactly {"error": "invalid_scope"} and no token.
Actual:   HTTP 400 with body {"error": "invalid_grant"} and no token.
The error code is the only divergence: the status (400) and the absence of a token both match, and the preceding positive control (grant_type=client_credentials with the DEFINED scope) answered HTTP 200 with an access token whose `scope` claim equalled the defined scope.
The resource-server identifier, the scope names (orders.list / orders.cancel), the pool id and the client id are per-run values filling the template; the requirement is the relation — a requested scope the resource server does not define is refused `invalid_scope`.
Branch that must be preserved: cognito-idp.oauth2-client-credentials-scope-outside-the-clients-allowed-scopes-rejected and cognito-idp.oauth2-client-credentials-grant-on-a-code-flow-client-rejected both PASS in this replay and require HTTP 400 {"error": "invalid_grant"} for a DEFINED-but-not-allowed scope and for a client whose AllowedOAuthFlows omits client_credentials.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateUserPool(PoolName=<name>).
3. CreateResourceServer(UserPoolId=<pool>, Identifier=<server>, Name="orders api", Scopes=[{ScopeName: "orders.list", ScopeDescription: "list orders"}]); confirm DescribeResourceServer reports exactly ['orders.list'].
4. CreateUserPoolClient(UserPoolId=<pool>, GenerateSecret=true, AllowedOAuthFlowsUserPoolClient=true, AllowedOAuthFlows=["client_credentials"], AllowedOAuthScopes=["<server>/orders.list"]).
5. CreateUserPoolDomain(UserPoolId=<pool>, Domain=<prefix>); GET {issuer}/.well-known/openid-configuration and take `token_endpoint`.
6. Positive control: POST that token endpoint with Content-Type: application/x-www-form-urlencoded, Authorization: Basic base64(clientId:clientSecret), body `grant_type=client_credentials&scope=<server>/orders.list`. Expect HTTP 200 and an access token whose `scope` claim is `<server>/orders.list`.
7. POST the same endpoint and credentials with body `grant_type=client_credentials&scope=<server>/orders.cancel` (a scope the resource server does NOT define).
   Expect: HTTP 400, body exactly {"error": "invalid_scope"}, no token.
   Observe: HTTP 400, body {"error": "invalid_grant"}.
8. POST with body `grant_type=client_credentials&scope=<server>/orders.list <server>/orders.cancel` (URL-encoded space). Expect HTTP 200 with the undefined scope dropped and the token's `scope` claim holding only `<server>/orders.list`.
9. Regression guard that must survive the fix: with a second resource server/scope that IS defined but is NOT in this client's AllowedOAuthScopes, the same request must still be refused HTTP 400 {"error": "invalid_grant"}; and a client whose AllowedOAuthFlows=["code"] asking for grant_type=client_credentials must still be refused HTTP 400 {"error": "invalid_grant"}.
10. Re-replay cognito-idp.oauth2-token-undefined-resource-server-scope-rejected, plus cognito-idp.oauth2-client-credentials-scope-outside-the-clients-allowed-scopes-rejected and cognito-idp.oauth2-client-credentials-grant-on-a-code-flow-client-rejected; all three must pass.
