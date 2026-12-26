Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.jwt-authorizer-claim-rule-mismatch-forbidden
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.jwt-authorizer-claim-rule-mismatch-forbidden|_first_ok#21|Timeout|time.sleep(min(2 ** n, 8)) # backs off from 1 s while a new stage rolls out
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 87a246e1a167e2fc443102264402a0ea3bfcb568

# apigateway: a deployed REST stage behind a native JWT authorizer never serves a token that satisfies the route's claim rule, so the claim-rule 403 and the no-token 401 are never reached

> _Note: this issue was identified against the code base at commit `87a246e1a167e2fc443102264402a0ea3bfcb568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, JWT authorizer)

## Description
Cause 1 of 1: a REGIONAL REST API with two native JWT authorizers (type=JWT) — one whose issuer rule requires the additional claim token_use=id, one requiring token_use=access — and two MOCK routes bound to them, deployed to a stage, never answers 200 to a request carrying a Cognito ID token that satisfies the route's claim rule. The check polls the matching route for a 200 with backoff and the route never produces one, so the check runs to the suite's 60 s per-check cap and none of the three graded answers (the 200 on the matching route, the 403 on the mismatching route, the 401 with no token) is ever observed. Failing check id: apigateway.jwt-authorizer-claim-rule-mismatch-forbidden.

AWS: Smithy (com.amazonaws.apigateway) models CreateAuthorizer.type with the enum value JWT — "JWT for using a native JWT authorizer with the trusted issuers, audiences, and signing algorithms that you declare" — and JwtConfigurationInput.issuers / JwtIssuerInput{issuer, audiences, additionalClaims} / JwtAdditionalClaim{claimName, format=SINGLE_STRING, required, expectedValues}. The model states the rule the data plane must apply: issuer "must exactly match the iss claim of the token", the token's aud claim "must contain at least one of these values", and for an additional claim "the claim must match it [expectedValues] exactly, and the match is case-sensitive". So a deployed stage must: serve the route's integration (here a MOCK integration returning its response template) with 200 when the presented bearer token's iss/aud/algorithm and every additional-claim rule of the matched issuer hold; refuse the SAME otherwise-valid token on a route whose authorizer expects a different value for that claim; and refuse a request carrying no token at all. Recorded behavior only for the refusal bodies: the claim-rule failure is answered 403 with body {"Message": "Access Denied"} and the request with no Authorization header is answered 401 with body {"message": "Unauthorized"} (fixed text in both; neither body carries request-derived values).

Emulator: the stage never answers 200 on the route whose claim rule the token satisfies. The check's poll loop (10 reads, backing off 1 s..8 s) exhausts its budget and the check ends as `Error: Check timed out after 60.0s`, so the emulator produced no graded status at all for any of the three legs. Hypothesis: the JWT authorizer path either reaches no verdict for a Cognito-signed token (the issuer's OIDC discovery document / JWKS for https://cognito-idp.<region>.amazonaws.com/<poolId> is not resolvable from inside the emulator — see the related open issue 20261219T083309Z-apigateway-cognito-idp-lambda-2-causes-the-cognito.md, whose cause is the ID token's iss naming a host the emulator does not serve) or refuses every token, in which case the matching route answers a refusal forever instead of 200. The model/recording do not state which, only that no 200 ever arrives.

Why: a client cannot use a native JWT authorizer on a REST stage at all. The positive leg never serves, so an API that is correctly configured appears permanently broken; and because no verdict is reached, the two refusals that make a JWT authorizer worth having — 403 for a token that fails a claim rule and 401 for no token — are indistinguishable from a hung endpoint. A caller gets no status, which is worse than a wrong status: retries and circuit breakers see a timeout rather than an auth decision.

Fix: the execute-api data plane's JWT authorizer evaluation for REST stages — it must reach a terminal decision per request (verify signature against the declared defaultAlgorithms and the issuer's keys, match iss exactly, require aud to contain one declared audience, then apply each JwtAdditionalClaim of the matched issuer) and, on success, dispatch the method's integration so the route answers 200; on a claim-rule mismatch answer 403 {"Message": "Access Denied"} and with no identity source present answer 401 {"message": "Unauthorized"}. Resolving the trusted issuer's keys must not depend on an address the emulator does not answer.

Traces: apigateway.jwt-authorizer-claim-rule-mismatch-forbidden. Related open issues that do NOT cover this (named for the fixer): 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md covers CreateAuthorizer input validation, not the data-plane decision; the apigatewayv2 JWT-authorizer issues (20261025T084658Z, 20261029T070719Z, 20261029T182116Z) are HTTP APIs, a different service.

## Evidence
Expected (AWS): GET <stage-url>/profile with `Authorization: Bearer <id token>` whose token_use claim equals the route authorizer's expectedValues -> 200 with the MOCK integration's response template body; GET <stage-url>/ledger with the SAME token, where the route's authorizer requires token_use=access -> 403 {"Message": "Access Denied"}; GET <stage-url>/profile with no Authorization header -> 401 {"message": "Unauthorized"}; then the first request again -> 200.
Actual (emulator): the first leg never succeeds. The route is polled 10 times with backoff and never returns 200, and the check ends with `Error: Check timed out after 60.0s`. No status code, error code or body was produced for the 403 and 401 legs — they are never reached.

## Steps to Reproduce
1. CreateUserPool + CreateUserPoolClient (GenerateSecret=false, ALLOW_ADMIN_USER_PASSWORD_AUTH), AdminCreateUser + AdminSetUserPassword, then AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to obtain an ID token; note the pool's OIDC issuer https://cognito-idp.<region>.amazonaws.com/<poolId>.
2. CreateRestApi(endpointConfiguration.types=[REGIONAL]).
3. CreateAuthorizer twice with type=JWT, identitySource=method.request.header.Authorization, jwtConfiguration={issuers:[{issuer:<issuer>, audiences:[<clientId>], additionalClaims:[{claimName:"token_use", format:"SINGLE_STRING", required:true, expectedValues:["id"]}]}], defaultAlgorithms:["RS256"]} — and a second one identical except expectedValues:["access"].
4. For each authorizer: CreateResource (pathPart "profile" / "ledger"), PutMethod(httpMethod=GET, authorizationType="JWT", authorizerId=<id>), PutIntegration(type=MOCK, requestTemplates={"application/json": "{\"statusCode\": 200}"}), PutMethodResponse(200), PutIntegrationResponse(200, a JSON response template).
5. CreateDeployment(stageName="live").
6. GET https://<api-id>.execute-api.<region>.<host>/live/profile with header `Authorization: Bearer <id token>`.
7. Observe that no 200 is ever returned (the request is polled with backoff to the 60 s cap), so the subsequent 403 (claim-rule mismatch on /ledger) and 401 (no token) legs are never exercised.
