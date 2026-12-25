Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 94b85f328a492d75ad73508963f1cd29ddec3a52

# apigateway__lambda__logs: a TOKEN Lambda authorizer's Deny decision reaches no verdict at the deployed stage — neither the 403 explicit-deny refusal nor the "backend never ran" evidence is ever produced

> _Note: this issue was identified against the code base at commit `94b85f328a492d75ad73508963f1cd29ddec3a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, TOKEN authorizer CUSTOM method)

## Description
Cause 1 of 1: the scenario that proves a Lambda TOKEN authorizer's Deny decision refuses the request at the stage and keeps the backend integration from running never reaches a verdict against this emulator — the check is consumed by the whole per-check budget (`Check timed out after 60.0s`) with none of its assertions ever evaluated. Failing check: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

NOTE: the open issue 20261107T191316Z-apigateway-lambda-logs-the-lambda-authorizer-deny-check.md describes the same scenario, but the replay report does not mark this check as owned by it (its recorded replay key no longer matches this failure), so the check is re-filed here rather than left uncovered. It is NOT a reopened fix — nothing has been reported fixed for it.

AWS: for a method with authorizationType=CUSTOM gated by a TOKEN authorizer whose returned policy document carries Effect=Deny for the invoked methodArn, API Gateway refuses the request at the stage with HTTP 403 and the ACCESS_DENIED gateway response: header `x-amzn-ErrorType: AccessDeniedException` and a JSON body whose fixed text is `User is not authorized to access this resource with an explicit deny` (carried in the `Message`/`message` member — the only variable part of this response class is the per-request `x-amzn-RequestId`). The integration is never dispatched, which AWS makes observable as the permanent absence of any invocation record for that request in the backend function's `/aws/lambda/<function-name>` log group, while an allowing token yields 200 from the integration and a corresponding log record. The access log for the denied request is written with the stage's configured format, so `$context.status` resolves to `403`, `$context.path` resolves to the stage-qualified `/<stage>/<resource>` and `$context.requestId` is bound to the request's id. Smithy: the execute-api data plane is not in the API Gateway control-plane model, so the refusal shape above is AWS's documented ACCESS_DENIED gateway response plus recorded behavior only; the control-plane calls the scenario builds on (CreateAuthorizer type=TOKEN/identitySource, PutMethod authorizationType=CUSTOM, PutIntegration AWS_PROXY, CreateDeployment, UpdateStage accessLogSettings) all succeed.

Emulator: the check produces no response at all for the deny leg within its budget — it is killed at the 60 s cap with no status, no error code and no log evidence, so the emulator never shows whether the authorizer decision was honoured, whether the backend was dispatched anyway, or whether the 403 access-log record was written. Related open issues report the same shape for other API Gateway stage scenarios (20261023T210711Z-apigateway-lambda-four-integration-authorizer-behaviour-checks-hang.md, 20261027T030000Z-apigateway-a-token-lambda-authorizer-allow-decision-is-never-obtained.md), i.e. the deployed execute-api endpoint does not settle an authorizer-gated request.

Why: a client cannot verify the single most important property of a custom authorizer — that an explicit Deny stops the request before the backend runs. A caller gets neither the 403 AccessDeniedException it must handle nor a 200; a hang is worse than a wrong status because no terminal answer is produced, and any client or test that distinguishes "authorizer denied" from "authorizer ignored" by the backend's absence of log output can reach no conclusion.

Fix: the execute-api data-plane request path for a CUSTOM-authorized method — the authorizer invocation, policy-document evaluation and the ACCESS_DENIED gateway-response serializer — must reach a terminal decision promptly: 403 with `x-amzn-ErrorType: AccessDeniedException` and the explicit-deny message on Deny, without dispatching the integration, and 200 from the integration on Allow; the stage access-log emitter must then write the denied request's record with `$context.status`, stage-qualified `$context.path` and a bound `$context.requestId`.

Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

## Evidence
Expected (AWS): the deny-triggering request to the deployed stage answers 403 with `x-amzn-ErrorType: AccessDeniedException` and a body containing the fixed text `User is not authorized to access this resource with an explicit deny`; the backend function's `/aws/lambda/<backend-name>` log group never records an invocation for it; the stage access log holds a record parsing as the configured JSON format with status `403`, path `/<stage>/secure` and a non-empty requestId; the allowing token then answers 200 with the backend's body and its log record appears.
Actual (emulator): `Error: Check timed out after 60.0s` — the check is killed with no HTTP status, no error code, no body and no log evidence for either the deny leg or the allow control, so the authorizer decision is never observable.

## Resolution

Cause 1 of 1 — FIXED as far as the emulator owns it, and now pinned at the one level nothing had
pinned: the NARROWED log reads a watching client makes.

The rule: a request to a deployed method whose `authorizationType` is `CUSTOM` is decided, BEFORE
its integration is dispatched, by the policy the Lambda function of its `Authorizer` returned for
the value the request presented at the authorizer's `identitySource`, evaluated against the ARN of
the method addressed — an explicit `Deny` is refused `403` with API Gateway's explicit-deny
sentence and `AccessDeniedException` in `x-amzn-ErrorType`, a document that allows the method
nowhere `403` with the no-matching-allow sentence, and a request carrying nothing at the identity
source `401` `Unauthorized` — and the method's integration is never performed for a refused
request, so the backing function's own log group holds one run per ADMITTED request and does not
exist at all while nothing has been admitted, while the AUTHORIZER's own function leaves one run
per PRESENTED value for an authorizer whose `authorizerResultTtlInSeconds` is `0`. Whichever way
the request was answered, the stage writes exactly ONE access-log record for it into the
destination its `accessLogSettings` name, carrying the id the answer reported, that answer's
status and the stage-qualified path.

The gate is `src/service/invoke.rs` (`authorization_refusal` ->
`invoke/custom_authorizer.rs::{obtained,decided}`), the refusal's wire form is
`invoke/gateway_refusal.rs`, the admitted path `invoke/lambda_proxy.rs`, the stage's own record
`invoke/stage_logs.rs` over `services/common/src/api_gateway_access_logs.rs`, and each function's
run reaches CloudWatch Logs through the Lambda crate's `state/execution/log_delivery.rs`. The root
cause the earlier reports of this replay key named — no authorizer evaluation on the `execute-api`
path, so a gated request never settled — is gone: the whole scenario (two archived Python
functions, the api, the `TOKEN` authorizer with caching disabled, the deployment, the stage's
access-log settings, six served invokes and every log read) completes in 2.2 s in process.

Added for this report:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_authorizer_evidence_through_a_filtered_log_read.rs`
— the neighbouring suites read each group WHOLE, while a client proving "the refused request never
reached the backend" asks CloudWatch Logs for the events MATCHING the line it is looking for, and
believes an absence only because that same query is what finds an admitted run. Six beats over one
wiring span what the rule generalises over (an explicit deny before anything has ever run, nothing
at the identity source, a policy allowing another method, the admitted call that brings the
backend's group into being, the same deny once that group holds another request's line, and a
second admitted call reached with the endpoint carried in the path), and each beat asserts the
answer, the stage's record found BY THE ID the answer reported, the backend's own line found by the
marker that request carried, the authorizer's own run count, and a negative-control term no handler
prints — so a selection that answered events it was not asked for, or none whatever ran, fails the
suite. Every read is also made narrowed by a `startTime` opened before the request, which is how a
watching client bounds its window.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose failure site the replay key records as the check's fixed-window absence watch
(`_stays_absent`, at `time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator
answers, reached only after the refusal ahead of it has been served (an assertion that failed would
be reported as one, not as a timeout). The earlier reports carrying this same replay key are
`20261107T153156Z`, `20261113T100050Z`, `20261117T115022Z`, `20261124T223818Z`, `20261130T024358Z`,
`20261130T221842Z`, `20261205T191423Z` and `20261208T053524Z`.

## Steps to Reproduce
1. Create a Lambda authorizer function returning a policy with Effect=Deny unless the token is the allowing value, and a backend Lambda that prints a unique marker on each invocation.
2. CreateRestApi + CreateResource(pathPart=secure) + CreateAuthorizer(type=TOKEN, identitySource=method.request.header.Authorization, authorizerResultTtlInSeconds=0); PutMethod(httpMethod=GET, authorizationType=CUSTOM, authorizerId=<id>); PutIntegration(type=AWS_PROXY to the backend); lambda AddPermission for apigateway.amazonaws.com on both functions; set the account cloudwatchRoleArn; CreateDeployment(stageName=test) and UpdateStage with accessLogSettings naming a log group and a format containing $context.requestId, $context.status and $context.path.
3. GET https://<api-id>.execute-api.<region>.amazonaws.com/test/secure with `Authorization: deny-me`.
4. Expect 403 with the explicit-deny message; then read the backend function's log group and expect no marker line, and read the access-log group and expect the 403 record naming /test/secure. Observe instead that the request never settles and the check is killed at its 60 s budget.
