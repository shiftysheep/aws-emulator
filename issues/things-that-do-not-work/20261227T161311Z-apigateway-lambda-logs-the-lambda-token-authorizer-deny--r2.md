Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f3a6f41d428450193b5969617bbb32766a905c1f

# apigateway__lambda__logs: the Lambda TOKEN-authorizer Deny scenario still reaches no verdict — neither the 403 refusal nor the empty backend log group is observable within the budget

> _Note: this issue was identified against the code base at commit `f3a6f41d428450193b5969617bbb32766a905c1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, TOKEN authorizer Deny)

## Description
Cause 1 of 1: the scenario proving that a Lambda TOKEN authorizer's Deny decision blocks the backend invocation never reaches a verdict against this emulator — the check is killed at the 60 s harness cap with no status produced.

AWS: a method with authorizationType=CUSTOM bound to a TOKEN authorizer (apigateway CreateAuthorizer, type=TOKEN, identitySource=method.request.header.Authorization) whose returned policyDocument Denies execute-api:Invoke on the methodArn is refused at the stage with HTTP 403 and an explicit-deny body whose message contains "not authorized" (the check asserts `"not authorized" in body.lower()`); the fixed text is API Gateway's explicit-deny message and its variable parts are the caller principal and the method ARN taken from the request, never values from one recording. The backend AWS_PROXY integration is NOT dispatched, which AWS makes observable as the absence of the backend function's `BACKEND-INVOKED <marker>` line in its CloudWatch Logs log group while the gateway's own access log DOES record the refusal: a record carrying `"403"`, a stage-qualified `$context.path` of the form `/<stage>/<resource>` (here `/test/secure`) and a non-empty `$context.requestId`. The control leg — the same route and authorizer with an allowing token — returns 200, the backend marker in the body, and the backend log line. Recorded behavior only for the exact timings.

Emulator: no verdict at all — `Error: Check timed out after 60.0s`. Nothing in the scenario (the 403 deny, the "not authorized" message, the access-log record naming /test/secure with a bound requestId, the absence of the backend invocation, or the allowing control) is ever established, so the emulator produced no status, no error code and no log evidence for any of them.

Why: a client cannot verify the single most important property of a custom authorizer — that a Deny stops the request before the backend runs. If the emulator in fact serves the denied request (this check is in the suite's overly-permissive group), an authorizer-protected API is wide open against it; and a scenario that hangs rather than answering is worse than a wrong answer, because callers get no status at all.

Why this is not covered by an existing issue: the open 20261107T191316Z-apigateway-lambda-logs-the-lambda-authorizer-deny-check.md names this same check id, but it was filed against a different replay key (`_request_until_logged#23`, a 180 s cap) and the suite did NOT mark this failure as owned by it, so it does not carry this failure's replay key. The resolved 20261226T174005Z-apigateway-lambda-logs-the-lambda-token-authorizer-deny.md, 20261130T024358Z-...-r2.md, 20261124T223818Z-... and 20261208T053524Z-... each claimed this scenario; it fails again, so the fix did not hold.

Fix: the execute-api authorizer path must reach a terminal decision — evaluate the TOKEN authorizer's returned policyDocument and, on an explicit Deny for the methodArn, answer 403 with API Gateway's explicit-deny message WITHOUT dispatching the integration — and the stage's access-log delivery plus the backend function's execution-log delivery into CloudWatch Logs must settle so the 403 record and the empty backend log group are both readable.

Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

## Evidence
apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation:
  Error: Check timed out after 60.0s

Expected (AWS), from the check's assertions:
  - deny_status == 403 for Authorization: deny-me (the check accepts 200/401/403 and then requires 403; a 200 means the authorizer's policy document was ignored)
  - "not authorized" appears in the refusal body (API Gateway's explicit-deny message)
  - no `BACKEND-INVOKED <marker>` event in the backend function's log group, before and after the denied requests are re-issued
  - an access-log record containing "403", parsing as the configured JSON format, with path == "/test/secure" and a non-empty requestId
  - control: Authorization: allow-me returns 200 with marker == <marker> in the body, and the backend log line then appears
Actual: none of the above was reached — the check was killed at the 60 s cap, so the emulator returned no status, error code or log evidence for any leg of the scenario.

## Steps to Reproduce
1. Create two Python Lambda functions: an authorizer returning {"principalId": "sim2real-principal", "policyDocument": {... Effect: "Allow" if authorizationToken == "allow-me" else "Deny", Action: "execute-api:Invoke", Resource: event["methodArn"]}}, and a backend that logs `BACKEND-INVOKED <marker>` and returns {"marker": <marker>}.
2. CreateRestApi; CreateResource pathPart="secure"; CreateAuthorizer(type="TOKEN", identitySource="method.request.header.Authorization", authorizerUri -> the authorizer function); PutMethod(httpMethod=GET, authorizationType="CUSTOM", authorizerId=<id>); PutIntegration(type=AWS_PROXY -> the backend function); add the lambda:InvokeFunction permissions; CreateDeployment(stageName="test").
3. UpdateStage to set accessLogSettings.destinationArn to a CloudWatch Logs log group and a JSON format naming $context.requestId, $context.status and $context.path, then confirm GetStage persists destinationArn and format byte-exact.
4. GET https://<stage-base>/secure with Authorization: deny-me. Expect 403 with a "not authorized" message, an access-log record carrying "403" and path "/test/secure" with a non-empty requestId, and NO BACKEND-INVOKED line in the backend's log group.
5. GET the same URL with Authorization: allow-me. Expect 200, the backend marker in the body, and the BACKEND-INVOKED line.
6. Observe that the scenario does not complete: no leg of it becomes observable within the check's budget.
