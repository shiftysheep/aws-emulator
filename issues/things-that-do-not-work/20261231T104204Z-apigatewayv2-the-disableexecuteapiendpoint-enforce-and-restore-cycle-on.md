Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore|_wait_status#24|Timeout|status = _http("GET", url)[0]
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# apigatewayv2: the DisableExecuteApiEndpoint enforce-and-restore cycle on an HTTP API's default execute-api endpoint still reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Cause 1 of 1: UpdateApi(DisableExecuteApiEndpoint=true) on an HTTP API, and the later restore with DisableExecuteApiEndpoint=false, produce no observable answer on the API's default execute-api endpoint — the whole enforce/restore scenario is cut off at the harness cap with no graded response. Failing check: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore.

AWS: Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2) UpdateApi is PATCH /v2/apis/{ApiId} and accepts the input member DisableExecuteApiEndpoint (__boolean, jsonName `disableExecuteApiEndpoint`); UpdateApi and GetApi (GET /v2/apis/{ApiId}) both echo DisableExecuteApiEndpoint on the Api output. Modeled errors: BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429. While the flag is true, EVERY request to any stage of that API's own default execute-api endpoint is refused by the gateway itself with HTTP 404 and body exactly {"message":"Not Found"} — the JSON member name `message` and the text `Not Found` are the fixed template, nothing is interpolated from the request — and the request is NEVER forwarded to the integration, so the backend records no invocation for it. The refusal is scoped to that single API: a twin API with the flag unset, fronting the same Lambda integration, keeps answering 200 with the integration's response in the same instant. Clearing the flag restores the same invoke URL to 200 with the integration's response, and that request IS delivered to the integration. Reference: AWS's http-api-disable-default-endpoint developer guide.

Emulator: no verdict at all. The replay detail is the bare `Error: Check timed out after 60.0s` — none of the three required wire answers is produced: the target's 404 {"message":"Not Found"} refusal, the twin's concurrent 200 with the backend marker, or the post-restore 200. Because nothing is served, the non-delivery guarantee (a refused request must leave no invocation record in the backend's log group) cannot be observed either. Hypothesis: the execute-api front door never converges on the disabled (or re-enabled) state after UpdateApi, so the status poll — which requires a continuous run of the wanted status — never completes and the run budget is burned; the replay reports nothing beyond the timeout.

Why: DisableExecuteApiEndpoint is the control a client uses to take the default execute-api endpoint out of service once a custom domain fronts the API. A client gets no 404 where AWS refuses, cannot confirm that the default endpoint is actually closed, cannot confirm a refused request never reached the backend, and cannot confirm the re-enable — so an API the client believes is private stays reachable, and both directions of the flag are unverifiable.

Fix: the apigatewayv2 execute-api front door's request-resolution step — it must consult the resolved API's DisableExecuteApiEndpoint flag BEFORE route selection and integration dispatch and answer the gateway's 404 {"message":"Not Found"} envelope without invoking the integration — together with the api state UpdateApi writes and GetApi echoes, so the flag's effect appears promptly and stably on the wire in both directions (and stays scoped to the one API, leaving a twin API serving).

Cross-reference: open issue 20261226T173919Z-apigatewayv2-updateapi-disableexecuteapiendpoint-is-still-unobservable-on-an.md describes this same check, and 20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404.md (its cause 1) the same scenario; 20261129T213240Z-..., 20261220T130532Z-..., 20261110T153046Z-... and 20261112T190000Z-... cover the flag on the apigatewayv2__iam__lambda__logs__sts family. The replay report marks this check as neither ALREADY FILED nor OWNED by any of them (its replay key has moved again), so it is filed here and those issues are named for cross-reference only.

Traces: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore.

## Evidence
Check apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore — verdict [mismatch], detail: `Error: Check timed out after 60.0s`.

Expected (AWS): after UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=True), GetApi reports the flag True on the target API ONLY and False on the twin; every GET on the target's $default invoke URL answers HTTP 404 with body exactly {"message": "Not Found"} (fixed text, no values interpolated from the request), carries none of the integration's response body, and leaves no invocation record for those requests in the backend's log group; in the same instant every GET on the twin's invoke URL answers 200 with the backend's marker and IS recorded; after UpdateApi(..., DisableExecuteApiEndpoint=False), GetApi reports False and the same target URL answers 200 with the backend's marker again and that request IS recorded.

Actual (emulator): no post-disable status, no refusal body, no twin answer and no post-restore status is produced at all — the scenario spins until the 60 s cap, so the status the poll waits for never arrives, or never stays long enough to be a settled state.

## Steps to Reproduce
1. CreateFunction (python3.12) returning 200 text/plain with a fixed marker from its MARKER env var and printing the request's x-sim2real-nonce header to its log group /aws/lambda/<fn>.
2. Twice (roles "target" and "twin"): CreateApi ProtocolType=HTTP; CreateIntegration AWS_PROXY onto that function (IntegrationMethod=POST, PayloadFormatVersion=2.0); CreateRoute `GET /hit` onto the integration; CreateStage $default with AutoDeploy=True; lambda AddPermission for apigateway.amazonaws.com on arn:aws:execute-api:<region>:<account>:<apiId>/*/*.
3. Positive control: GET <invoke url>/hit on both APIs must answer 200 with the marker.
4. UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=True); GetApi must report True for the target and False for the twin.
5. Poll the target's invoke URL until it answers 404 continuously; then three times, GET the target with a unique nonce header (expect 404 and body {"message":"Not Found"}, no marker) and GET the twin with a unique nonce header (expect 200 + marker).
6. In the backend log group, every twin nonce must appear and no target nonce ever may.
7. UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=False); GetApi reports False; poll the target URL back to 200 and confirm one more GET returns the marker and is recorded.
Observed: the run never completes — it is cut off at the 60 s cap with no graded answer from the data plane.
