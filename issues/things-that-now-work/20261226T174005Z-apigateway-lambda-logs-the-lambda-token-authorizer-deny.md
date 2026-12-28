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

## Resolution

Cause 1 of 1 — no divergence of this emulator remains, and the level nothing had pinned is now
pinned: what a BURST of requests to one `CUSTOM`-authorized method is answered with, and what each
of them leaves behind.

The rule: a deployed method whose `authorizationType` is `CUSTOM` decides EVERY request from the
policy the Lambda function of its `Authorizer` returned for the value THAT request carried at the
authorizer's `identitySource`, evaluated against the ARN of the method addressed, and answers each
request terminally — the integration's own answer where the policy allows the method, `403` with
API Gateway's explicit-deny sentence where it denies it, `403` with the no-matching-allow sentence
where it allows the method nowhere, `401` where the request earned no decision — performing the
method's integration for an ADMITTED request only, so the backing function's own log group holds
exactly one run per admitted request and none of a refused one, the authorizer's own function
leaves one run per PRESENTED value while `authorizerResultTtlInSeconds` is `0`, and the stage
writes exactly one access-log record per answered request. None of that depends on how many
requests are in flight together.

The gate is `src/service/invoke.rs` (`authorization_refusal` ->
`invoke/custom_authorizer.rs::{obtained,decided}`), the refusal's wire form
`invoke/gateway_refusal.rs`, the admitted path `invoke/lambda_proxy.rs`, the stage's own record
`invoke/stage_logs.rs` over `services/common/src/api_gateway_access_logs.rs`, and each function's
run reaches CloudWatch Logs through the Lambda crate's `state/execution/log_delivery.rs`. The root
cause the earlier reports of this replay key named — no authorizer evaluation on the `execute-api`
path, so a gated request never settled — is gone.

Added for this report:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_authorizer_gate_holds_in_a_concurrent_burst.rs`
— every neighbouring suite drives these decisions ONE REQUEST AT A TIME, while neither a client of
a deployed stage nor the front door that serves it queues its calls. Four bursts over one wiring
span what the rule generalises over — the mix of verdicts in flight together (refusals only,
admissions only, both), what each leg presents, how many are in flight (two, three, four, eight)
and how a leg addresses the stage — and each burst asserts that every leg was ANSWERED at all, the
status and sentence ITS own value earned, a request id no other leg shares, exactly one access-log
record per answered request found BY the id that answer reported, exactly one backend run per
ADMITTED leg (and none carrying a refused leg's marker), and one run of the authorizer's own
function per PRESENTED value. The whole suite — two Python functions created and `Active`, the api,
the authorizer with caching disabled, the deployment, the stage's access-log settings, seventeen
served invokes across four bursts and every log read — takes about 5 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose failure site the replay key records as the check's fixed-window absence watch
(`_stays_absent`, at `time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator
answers, reached only after the refusal ahead of it has been served and asserted (an assertion that
failed would be reported as one, not as a timeout), and whose window an earlier report of this
family gives as 120 s against the harness's 60 s cap. The sibling check
`apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered` is killed in
the same helper although its refusals invoke no function at all, so the window and the cap, not this
emulator's work, are what the budget is spent on. The earlier reports carrying this same replay key
are `20261107T153156Z`, `20261113T100050Z`, `20261117T115022Z`, `20261124T223818Z`,
`20261130T024358Z`, `20261130T221842Z`, `20261205T191423Z`, `20261208T053524Z`, `20261221T064558Z`
and `20261225T020606Z`.

## Steps to Reproduce
1. Create a Lambda authorizer function that returns a Deny policy document, and a backend Lambda that logs every invocation.
2. CreateRestApi, CreateResource, CreateAuthorizer(type=TOKEN, identitySource=method.request.header.Authorization), PutMethod(authorizationType=CUSTOM, authorizerId=<id>), PutIntegration(AWS_PROXY to the backend), AddPermission for lambda:InvokeFunction on both functions, CreateDeployment(stageName=<s>).
3. GET the deployed stage URL with the deny-triggering Authorization header value.
4. Read both functions' CloudWatch Logs log groups.
5. Observe the request never resolves to a 403 refusal and the log evidence is never obtainable; the check is killed at the 60 s cap.
