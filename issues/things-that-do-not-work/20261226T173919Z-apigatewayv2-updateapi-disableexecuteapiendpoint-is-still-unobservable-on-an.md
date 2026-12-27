Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore|_http#24|Timeout|with urllib.request.urlopen(req, timeout=timeout_s) as resp:
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: d65b4567b508b2058828dcf3c590d02822b4dce5

# apigatewayv2: UpdateApi(DisableExecuteApiEndpoint) is still unobservable on an HTTP API's default execute-api endpoint — the disable/restore cycle reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `d65b4567b508b2058828dcf3c590d02822b4dce5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Cause 1 of 1: the enforce-then-restore cycle of UpdateApi(DisableExecuteApiEndpoint) on an HTTP API's default execute-api endpoint produces no answer at all — the scenario is cut off at the harness's 60 s cap without the emulator ever serving the post-disable refusal, the twin's concurrent success, or the post-restore success.

AWS: Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2) UpdateApi is PATCH /v2/apis/{ApiId} and accepts the input member DisableExecuteApiEndpoint (__boolean, jsonName `disableExecuteApiEndpoint`); both UpdateApi and GetApi echo DisableExecuteApiEndpoint on the Api shape (modeled errors: BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429). Once the flag is true for an API, every request to any stage of the API's own https://<api-id>.execute-api.<region>.amazonaws.com endpoint is refused by the gateway with HTTP 404 and the body {"message": "Not Found"} — the member name is `message` and the text `Not Found` is fixed, nothing is interpolated from the request — and the request is NEVER delivered to the integration, so the backend records no invocation for it. The refusal is scoped to that one API: a twin API with the flag unset, fronting the same Lambda, keeps answering 200 with the integration's response in the same instant. Setting the flag back to false restores the same URL to 200 with the integration's response and that request IS delivered. Reference: AWS's http-api-disable-default-endpoint guide.

Emulator: no verdict is reached. The replay detail is the bare `Error: Check timed out after 60.0s`, so none of the three required answers (the target's 404 refusal envelope, the twin's concurrent 200 + backend marker, the restored 200) is ever produced on the wire, and the non-delivery of a refused request cannot be checked either. Hypothesis: the execute-api front door never converges on the disabled state after UpdateApi, so the status poll (a continuous run of the wanted status) never completes and the whole window is burned; the replay gives no diagnosis beyond the timeout.

Why: DisableExecuteApiEndpoint is how a client takes the default endpoint out of service once a custom domain fronts the API. A client gets no 404 refusal where AWS gives one, cannot tell whether the default endpoint is still reachable, and cannot confirm that a refused request was not delivered to the backend — so an API the client believes is private stays open, and the re-enable cannot be confirmed either.

Fix: the apigatewayv2 execute-api front door's request-resolution step — it must consult the resolved API's DisableExecuteApiEndpoint flag BEFORE route selection and integration dispatch and return the gateway's 404 {"message":"Not Found"} envelope without invoking the integration — together with the api state that UpdateApi writes and GetApi echoes, so the flag's effect is observable on the wire promptly and stably in both directions.

Traces: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore.

Cross-reference: open issue 20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404.md describes this same scenario (its cause 1), and open issues 20261129T213240Z-..., 20261220T130532Z-..., 20261110T153046Z-... and 20261112T190000Z-... describe the same flag on the apigatewayv2__iam__lambda__logs__sts family; the replay report does not mark this check as OWNED by any of them (its replay key has moved), so it is filed here and those issues are named for cross-reference only.

## Evidence
Check: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore — verdict [mismatch], detail: `Error: Check timed out after 60.0s`.
Expected (AWS): after UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=True), GetApi reports the flag True on the target ONLY and False on the twin; every GET on the target's $default invoke URL answers 404 with body exactly {"message": "Not Found"} (fixed text, no interpolated values), carries none of the integration's response body, and the backend log shows no invocation for those requests; in the same instant every GET on the twin's invoke URL answers 200 with the backend's marker and IS logged; after UpdateApi(..., DisableExecuteApiEndpoint=False), GetApi reports False and the same target URL answers 200 with the backend's marker again and that request IS logged.
Actual (emulator): no post-disable status, no refusal body and no post-restore status is produced at all — the scenario spins until the 60 s cap, so the status the poll waits for never arrives (or never stays).

## Steps to Reproduce
1. CreateFunction (python3.12) returning 200 text/plain with a fixed marker from its MARKER env var and printing the request's x-sim2real-nonce header into its log group /aws/lambda/<fn>.
2. Twice (roles "target" and "twin"): CreateApi ProtocolType=HTTP; CreateIntegration AWS_PROXY onto that function (IntegrationMethod=POST, PayloadFormatVersion=2.0); CreateRoute `GET /hit` onto the integration; CreateStage $default with AutoDeploy=True; lambda AddPermission for apigateway.amazonaws.com on arn:aws:execute-api:<region>:<account>:<apiId>/*/*.
3. Positive control: GET <invoke url>/hit on both APIs answers 200 with the marker.
4. UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=True); GetApi must report True for the target and False for the twin.
5. Poll the target's invoke URL until it answers 404 continuously; then three times, GET the target with a unique nonce header (expect 404 and body {"message":"Not Found"}, no marker) and GET the twin with a unique nonce header (expect 200 + marker).
6. In the backend log group, every twin nonce must appear and no target nonce ever may.
7. UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=False); GetApi reports False; poll the target URL back to 200 and confirm one more GET returns the marker and is logged.
Observed: the run never completes — killed at the 60 s cap with no graded answer.
