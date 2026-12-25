Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda|run#24|AssertionError|assert not iss_wrong, f"claims.iss {claims['iss']!r} is not the pool's issuer: {iss_wrong}"
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration|run#19|AssertionError|assert not iss_wrong, (
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cda0ec6f094b9e0e684558fbafa3c141adb9dd25

# apigateway__cognito-idp__lambda: 2 causes — the Cognito ID token's iss claim names cognito-idp.<region>.amazonaws.com, which the emulator does not serve, and the no-token/invalid-token refusal path never answers (60 s hang)

> _Note: this issue was identified against the code base at commit `cda0ec6f094b9e0e684558fbafa3c141adb9dd25`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Two distinct root causes in the COGNITO_USER_POOLS-authorizer path of a deployed REST stage. Neither is marked ALREADY FILED or OWNED in the replay report. The open report 20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md describes the same family (Cognito-authorizer traffic hanging to the 60 s cap, deployed stage URLs answering 404) and the open reports 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md and 20261122T054242Z-cognito-idp-3-net-new-causes-id-token.md describe the issuer claim for cognito-idp alone; none of them carries these checks, so they are filed here and should be closed together with those only if the same code path turns out to be the cause.

Cause 1 of 2: the iss claim of the ID token the pool mints is an address the emulator does not serve.
AWS: recorded behavior only for the emulator's own addressing; AWS documents the user pool's ID-token issuer as https://cognito-idp.<region>.amazonaws.com/<userPoolId> (the Smithy model for com.amazonaws.cognitoidentityprovider does not model token claims — AuthenticationResultType.IdToken is an opaque string). The requirement the recording pins is the emulator-side analogue of that rule: the issuer stamped into the token, and therefore the iss claim surfaced to the integration in event.requestContext.authorizer.claims, must be an authority the emulator itself answers on — i.e. http(s)://<own host>:<port>/<userPoolId>, with the pool id as the path and the region/pool-id values taken from the request and the emulator's own state; only the host:port is environment-specific.
Emulator: the token carries iss = https://cognito-idp.<region>.amazonaws.com/<poolId> (for example 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_9f38640ae'), whose host is not one of the emulator's own hosts. The harness reports: "its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://<own host>:<port>/<resource path>". The remaining claims (token_use, aud, sub, cognito:username) are reached only after this assertion, so they are untested.
Why: a relying party validates an ID token by fetching the issuer's OpenID configuration and JWKS at <iss>/.well-known/openid-configuration and <iss>/.well-known/jwks.json. With an iss pointing at the real AWS endpoint, every verifier either egresses to real AWS or fails to resolve, so no client can verify a token the emulator minted, and per-user authorization built on the claims the gateway forwards cannot be exercised at all.
Fix: the user-pool token minting in the cognito-idp service (the issuer/iss construction shared by InitiateAuth / AdminInitiateAuth and the OpenID discovery documents), so the issuer is the emulator's own served authority with the pool id as its path; the apigateway authorizer must then surface that same value verbatim in requestContext.authorizer.claims.iss.
Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda, apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration.

Cause 2 of 2: a COGNITO_USER_POOLS-protected method never answers the missing-token and invalid-token cases, so the check is killed at its 60 s budget with no verdict.
AWS: recorded behavior only (the execute-api data plane is not in the Smithy model). AWS answers a request to a COGNITO_USER_POOLS method with no Authorization header, and one carrying an invalid token, with HTTP 401 Unauthorized — the gateway refuses before the integration runs, so the backend is not invoked in either case — while a request carrying a valid IdToken answers 200 and does invoke it. The 401 body is API Gateway's fixed Unauthorized gateway-response text; nothing in it is taken from the request.
Emulator: no answer at all — 'Check timed out after 60.0s'. Neither the 401s, the 200, nor the 'backend not invoked' evidence is produced. Hypothesis: the authorizer gate on the deployed stage neither admits nor refuses, leaving the caller's request open.
Why: a caller cannot distinguish 'refused' from 'hung', and a private API fronted by a Cognito authorizer cannot be shown to refuse anonymous callers — the most security-relevant behaviour of the authorizer is unobservable, and an authorizer that lets a request through would expose the API.
Fix: the execute-api invoke path's COGNITO_USER_POOLS authorizer gate in the apigateway crate (the deployed-stage invoke service), which must answer 401 for an absent or invalid token without invoking the integration.
Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Cause 1 — check apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda:
  AssertionError: claims.iss 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_9f38640ae' is not the pool's issuer: the emulator published https://cognito-idp.us-west-2.amazonaws.com/us-west-2_9f38640ae: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
  check apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration fails identically for its own pool id.
  Expected: iss = the emulator's own served authority with the user pool id as the path (the emulator-side form of AWS's https://cognito-idp.<region>.amazonaws.com/<userPoolId>), reachable for /.well-known/openid-configuration and /.well-known/jwks.json.
  Actual: iss = the real AWS cognito-idp endpoint for the region, which the emulator does not serve.

Cause 2 — check apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered:
  Error: Check timed out after 60.0s
  Expected: GET <stage url>/<resource> with no Authorization header -> 401 Unauthorized, backend not invoked (no 'BACKEND-INVOKED <marker>' line in /aws/lambda/<fn>); the same with an invalid token -> 401, backend not invoked; with a valid IdToken -> 200 and the backend invoked.
  Actual: no response within the whole 60 s budget; none of the three legs is reached, so there is no status or body to compare — the divergence is the absence of any answer.

## Steps to Reproduce
1. CreateUserPool and CreateUserPoolClient; create and confirm a user (AdminCreateUser/AdminSetUserPassword or SignUp + AdminConfirmSignUp) with an email attribute.
2. Authenticate (InitiateAuth / AdminInitiateAuth, ADMIN_USER_PASSWORD_AUTH or USER_PASSWORD_AUTH) and take AuthenticationResult.IdToken.
3. CreateRestApi; CreateResource 'secure'; CreateAuthorizer type=COGNITO_USER_POOLS providerARNs=[<pool arn>] identitySource=method.request.header.Authorization; PutMethod authorizationType=COGNITO_USER_POOLS authorizerId=<id>; PutIntegration AWS_PROXY to a Lambda that echoes event.requestContext.authorizer.claims; CreateDeployment.
4. GET <stage url>/secure with Authorization: <IdToken> -> decode the returned claims. AWS: claims.iss is the pool's issuer URL, resolvable for JWKS. Emulator: claims.iss is https://cognito-idp.<region>.amazonaws.com/<poolId>, a host the emulator does not serve (Cause 1).
5. On a second API whose Lambda prints a marker, GET <stage url>/<resource> with no Authorization header, then with an invalid token, then with the valid IdToken. AWS: 401, 401, 200 with the backend invoked only on the last. Emulator: no answer at all within 60 s (Cause 2).
