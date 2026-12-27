Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: ac5daff216e8df6105dc355bdbd1e1252deca9f7

# apigateway__lambda__logs: the Lambda TOKEN-authorizer Deny path still reaches no verdict — the deployed stage neither refuses with 403 nor leaves the backend's log group provably empty inside the check budget

> _Note: this issue was identified against the code base at commit `ac5daff216e8df6105dc355bdbd1e1252deca9f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, TOKEN authorizer Deny)

## Description
Cause 1 of 1: the scenario proving that a Lambda TOKEN authorizer's Deny decision blocks the backend integration reaches no verdict against this emulator — it runs to the suite's per-check cap with nothing observed.

Note: the open issue 20261107T191316Z-apigateway-lambda-logs-the-lambda-authorizer-deny-check.md describes the same scenario, but the replay suite did not report this check as owned by it, so this failure is filed separately rather than dropped; a fixer should treat that issue as related.

AWS: recorded behavior only for the timings. A REST method with authorizationType=CUSTOM bound to a TOKEN authorizer whose returned policy Denies is refused at the stage with HTTP 403 and header x-amzn-errortype: AccessDeniedException, and the backend integration is never dispatched. AWS makes that observable two ways at once: the authorizer function's CloudWatch Logs log group receives an invocation record for the request, while the backend function's log group receives none. The refusal body is the stage's Access Denied gateway response.

Emulator: the check makes no progress to its assertion and is killed — "Error: Check timed out after 60.0s". Neither the 403/AccessDeniedException refusal nor the "the backend's log group stayed empty" evidence is ever produced, so the emulator returns no status, no error code and no log evidence for this path at all.

Why: a client cannot verify the single property a custom authorizer exists for — that a Deny stops the request before the backend runs. A stage that hangs instead of answering is worse than one that answers wrongly: the caller gets no status to branch on, and an authorizer-protected API cannot be shown to be protected.

Fix: the execute-api authorizer path in the API Gateway stage handler must reach a terminal decision on a Deny policy (403 with x-amzn-errortype: AccessDeniedException, without dispatching the integration), and the function execution-log delivery into CloudWatch Logs must settle so the backend's log group can be read and shown to hold no record for the request.

Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

## Evidence
Expected: the deployed stage refuses the request with HTTP 403 and x-amzn-errortype: AccessDeniedException; the authorizer function's CloudWatch Logs log group records the invocation and the backend function's log group records none.
Actual: [mismatch] apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation — "Error: Check timed out after 60.0s". The check never reached its assertion, so no status, error code or log evidence was produced.

## Steps to Reproduce
1. Create a Lambda authorizer function that returns a Deny policy document, and a backend Lambda that logs every invocation.
2. CreateRestApi, CreateResource, CreateAuthorizer(type=TOKEN, identitySource=method.request.header.Authorization), PutMethod(authorizationType=CUSTOM, authorizerId=<id>), PutIntegration(AWS_PROXY to the backend), AddPermission for lambda:InvokeFunction on both functions, CreateDeployment(stageName=<s>).
3. GET the deployed stage URL with the deny-triggering Authorization header value.
4. Read both functions' CloudWatch Logs log groups.
5. Observe the request never resolves to a 403 refusal and the log evidence is never obtainable; the check is killed at the 60 s cap.
