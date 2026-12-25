Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# apigateway__lambda__logs: a REST route protected by a TOKEN Lambda authorizer never reaches a verdict — the execute-api stage does not resolve the authorizer's Deny into a 403

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api Invoke (REST API stage data plane, authorizationType=CUSTOM)

## Description
Cause 1 of 1: a GET on a stage route whose method is authorizationType=CUSTOM with a TOKEN authorizer never produces an authorization verdict from the emulator's execute-api front door, so the check is killed at its budget without the gateway ever answering 200, 401 or 403.

AWS: a TOKEN Lambda authorizer is invoked with the identity source header, and API Gateway enforces the policy document it returns. A policy whose Statement has Effect "Deny" for the method ARN makes the stage answer HTTP 403 with a body whose message contains "not authorized" (API Gateway's explicit-deny message, variable parts being the principal/method named in the request), and the backend integration is never invoked. An allowing policy makes the same route answer 200 from the AWS_PROXY integration. The 403 is also written to the stage's accessLogSettings destination, with $context.status "403" and $context.path the stage-qualified "/<stage>/<resource>" (recorded behavior for the $context fields; the 403/200 statuses and the explicit-deny message are AWS requirements).

Emulator: the first poll of the invoke URL — which accepts ANY of 200, 401 or 403 and keeps retrying for up to 150s otherwise — never reaches an accepted status, and the check's whole 60s budget is consumed polling. The emulator therefore serves neither the Deny's 403 nor the integration's 200 on a CUSTOM-authorized route: it answers some other status (or no connection) for the authorizer-protected path, so no verdict about the authorizer is reachable at all. Everything the check does before the poll (CreateAuthorizer, PutMethod with authorizerId, PutIntegration AWS_PROXY, AddPermission for both functions, the account cloudwatchRoleArn, CreateDeployment and the accessLogSettings patch) is accepted.

Why: a client cannot protect a REST route with a Lambda authorizer at all against this emulator. An explicit Deny is the primary authorization control for custom authorizers; a front door that never answers 403 means a caller sees no refusal where AWS refuses, and the far worse failure mode the check exists to catch — the backend Lambda running for a denied request — cannot even be ruled out.

Fix: the apigateway data-plane request pipeline — the stage/method dispatch must, for a method with authorizationType=CUSTOM, invoke the named TOKEN authorizer with the identitySource header, evaluate the returned policyDocument against the method ARN, answer 403 with API Gateway's explicit-deny message on Deny without touching the integration, and continue to the AWS_PROXY integration on Allow.

Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

## Evidence
Check apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation: 'Check timed out after 60.0s' (suite verdict: mismatch). The first observation after deployment is _poll_http(url, accept=lambda s: s in (200, 401, 403), headers={'Authorization': 'deny-me'}, timeout_s=150.0) — it returns as soon as the gateway answers any of those three statuses, so a correctly behaving gateway answers it in one request. No accepted status was ever observed, so the assertions that follow (deny_status == 403; 'not authorized' in the body; no 'BACKEND-INVOKED <marker>' line in /aws/lambda/<backend>; the 403 access-log record naming /secure with a stage-qualified $context.path of '/<stage>/secure' and a non-empty $context.requestId; the allow-token control returning 200 with the backend marker) were never evaluated.

## Steps to Reproduce
1. Create two Lambda functions: a TOKEN authorizer returning Effect 'Allow' only for authorizationToken == 'allow-me' (Deny otherwise) for event['methodArn'], and a backend AWS_PROXY function that prints a marker and returns 200.
2. apigateway.create_rest_api; create_authorizer(type='TOKEN', authorizerUri=<authorizer fn invoke arn>, identitySource='method.request.header.Authorization', authorizerResultTtlInSeconds=0); add the execute-api invoke permission on the authorizer ARN.
3. create_resource(pathPart='secure'); put_method(httpMethod='GET', authorizationType='CUSTOM', authorizerId=<id>); put_integration(type='AWS_PROXY', integrationHttpMethod='POST', uri=<backend fn invoke arn>); add the execute-api invoke permission for <api>/*/*.
4. Set the account cloudwatchRoleArn and create_deployment stageName='test' with accessLogSettings.
5. GET https://<api-id>.execute-api.<region>.amazonaws.com/test/secure with header Authorization: deny-me. AWS answers 403 with a 'not authorized' body; the emulator never answers 200/401/403.
