Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 637aece67635d8a5f3e87faaeab7d4e216225936

# apigateway__cognito-idp__lambda: a deployed REST stage behind a COGNITO_USER_POOLS authorizer never answers an unauthenticated request — the check is killed at the 60 s cap with no status at all

> _Note: this issue was identified against the code base at commit `637aece67635d8a5f3e87faaeab7d4e216225936`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, COGNITO_USER_POOLS authorizer)

## Description
Cause 1 of 1: a request to a deployed REST API stage whose method is gated by a COGNITO_USER_POOLS authorizer never reaches a terminal HTTP status, so the whole missing-token / invalid-token refusal contract is unobservable. Failing check: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

AWS: Smithy (apigateway control plane) models CreateAuthorizer with a required `type` of AuthorizerType, of which COGNITO_USER_POOLS is a member, bound to POST /restapis/{restApiId}/authorizers (201); the stage-side evaluation itself is recorded behavior only. Recorded behavior: a GET against the deployed stage path for a method with authorizationType=COGNITO_USER_POOLS and no Authorization header is refused AT THE GATEWAY with HTTP 401, header `x-amzn-errortype: UnauthorizedException` and the Unauthorized gateway-response body `{"message":"Unauthorized"}` — that text is fixed, it carries no request- or state-derived values. A token-shaped string that the pool cannot verify is refused the same way (401 Unauthorized). In neither case is the AWS_PROXY integration dispatched, which AWS makes observable as the ABSENCE of the backend function's log line in its /aws/lambda/<function-name> log group, while a request carrying a real IdToken returns the integration's 200 and the backend's log line does appear.

Emulator: no status, no error code and no body are produced at all. The replay output for the check is `Error: Check timed out after 60.0s`: the request to the deployed stage URL never reaches any of the statuses the check will accept (200, 401 or 403), so the emulator neither refused the unauthenticated request nor served it — it simply never answered within the budget.

Why: a client calling an authorizer-protected API blocks until its own socket timeout instead of getting a fast 401, and the single security-relevant property of a Cognito authorizer — that a request with no token or an unverifiable token is stopped before the backend runs — cannot be established at all. A hang is worse than a wrong answer: callers get no status to branch on, and an over-permissive authorizer would be indistinguishable from a broken one.

Fix: the execute-api data-plane request path for a deployed REST stage and its COGNITO_USER_POOLS authorizer evaluation must reach a terminal decision and respond — 401 UnauthorizedException with the Unauthorized gateway-response body for a missing or unverifiable token, without dispatching the method's integration, and the integration's response for a valid IdToken. The related open issue 20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md names this same check in its Cause 1 but its replay key no longer matches this failure, so the replay suite does not report it as owned; this filing carries the current key.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Expected: GET <stage invoke URL>/secure with no Authorization header -> HTTP 401, `x-amzn-errortype: UnauthorizedException`, body `{"message":"Unauthorized"}` (fixed text, no variable parts); the same for `Authorization: Bearer <unverifiable token>`; no BACKEND-INVOKED line in /aws/lambda/<backend function name>; and, as the control, 200 plus the backend marker for a real IdToken from AdminInitiateAuth.
Actual: `Error: Check timed out after 60.0s` — the deployed stage URL never returned 200, 401 or 403, so no status, no `x-amzn-errortype` and no body were produced at all, and whether the backend was invoked could never be read.

## Steps to Reproduce
1. cognito-idp: CreateUserPool + CreateUserPoolClient(ALLOW_ADMIN_USER_PASSWORD_AUTH) + AdminCreateUser + AdminSetUserPassword, then AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) for an IdToken.
2. lambda: CreateFunction for a proxy backend that logs a marker line on every invocation.
3. apigateway: CreateRestApi(REGIONAL) + CreateAuthorizer(type="COGNITO_USER_POOLS", providerARNs=[pool ARN], identitySource="method.request.header.Authorization") + CreateResource(pathPart="secure") + PutMethod(GET, authorizationType="COGNITO_USER_POOLS", authorizerId=<id>) + PutIntegration(AWS_PROXY to the backend) + lambda:AddPermission for apigateway.amazonaws.com + CreateDeployment/CreateStage("test").
4. GET <invoke url>/secure with no Authorization header. Expect HTTP 401 with `{"message":"Unauthorized"}`; observe that the request never reaches any terminal status and the check is killed at the 60 s cap.
5. Re-replay apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered to confirm the fix.
