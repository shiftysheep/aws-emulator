Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore|_http#24|Timeout|with urllib.request.urlopen(req, timeout=timeout_s) as resp:
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 2ed0416c92e868c999f414b452f3a130b414d2f9

# apigatewayv2: DisableExecuteApiEndpoint enforcement on an HTTP API's $default endpoint is unobservable — the execute-api URL produces no answer at all (1 cause)

> _Note: this issue was identified against the code base at commit `2ed0416c92e868c999f414b452f3a130b414d2f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Cause 1 of 1: UpdateApi(DisableExecuteApiEndpoint=true) on an HTTP API with an AutoDeploy $default stage must switch that API's default execute-api URL to a gateway refusal while an identically-configured twin API on the same backend keeps serving, and clearing the flag must restore the backend's 200 — in the emulator no leg of that sequence produces any response, and the check reaches no verdict inside its 60 s cap.

AWS: UpdateApi accepts DisableExecuteApiEndpoint (Smithy: UpdateApi input member DisableExecuteApiEndpoint, target __boolean, jsonName disableExecuteApiEndpoint; PATCH /v2/apis/{ApiId}; errors BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429), and GetApi echoes it back on the updated API only. With the flag set, a request to that API's default execute-api invoke URL is refused by the front door with HTTP 404 and the body {"message":"Not Found"} — fixed text, no variable parts — and the request never reaches the integration backend (no backend log line for the request). A second API with the flag unset, wired to the same Lambda integration, must answer 200 with the backend's body in the same instant. Setting the flag back to false must make the same URL answer 200 with the backend's body again. Per-node propagation delay on both edges is expected and the check tolerates it (it requires a continuous run of the wanted status, not a single probe). Reference: https://docs.aws.amazon.com/apigateway/latest/developerguide/http-api-disable-default-endpoint.html

Emulator: the check never completes — 'Error: Check timed out after 60.0s'. No 404 {"message":"Not Found"} refusal, no still-serving twin, and no restored 200 is ever produced; the enforcement and the data-plane answer behind it cannot be observed at all.

Why: a client that disables the default endpoint to force traffic through a custom domain or a private route gets no signal that the flag took effect — and no signal that re-enabling restored it. Code that treats 404 {"message":"Not Found"} as 'endpoint disabled' and anything else as 'still open' sees neither, so a deploy gate built on this flag hangs instead of deciding, and a test asserting that a refused request did not reach the backend can never run.

Fix: the apigatewayv2 execute-api front door's per-API DisableExecuteApiEndpoint enforcement for HTTP APIs on the AutoDeploy $default stage (the refusal must be emitted before the integration is invoked), the UpdateApi handler's persistence of the flag, and whatever currently prevents these HTTP-API invoke URLs from answering within the cap. The open issue 20261110T153046Z-apigatewayv2-iam-lambda-logs-sts-updateapi-disableexecuteapiendpoint-true.md carries the same flag for the apigatewayv2__iam__lambda__logs__sts family (manual stage + WebSocket twin) and the open issue 20261109T143515Z-apigatewayv2-iam-lambda-logs-sts-a-signed-websocket-handshake-to-a-manually-created.md covers a 500 handshake there; neither carries this check's replay key, so neither covers this HTTP-only $default/twin case.

Traces: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore.

## Evidence
Detail from the replay: '[mismatch] apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore — Error: Check timed out after 60.0s'.

Expected (AWS): after UpdateApi(ApiId=target, DisableExecuteApiEndpoint=True), GetApi reports DisableExecuteApiEndpoint true for the target and false for the twin; GET <target $default invoke URL>/hit answers HTTP 404 with body exactly {"message":"Not Found"} (fixed text; no request-derived values) and the backend logs no line for that request's nonce; GET <twin invoke URL>/hit answers 200 with the backend body in the same instant; after UpdateApi(..., DisableExecuteApiEndpoint=False) the target URL answers 200 with the backend body again and the backend logs that request.

Actual (emulator): no response is produced on any of these legs within the 60 s cap — the check times out before any status/body can be compared, so neither the 404 refusal envelope, the twin's 200, nor the restored 200 exists.

## Resolution

Cause 1: NOT REPRODUCIBLE as a defect of this tree, and NOT GRADED by its check. The check still
ends as `Check timed out after 60.0s` with no verdict, so it is evidence either way for nothing;
every leg it describes was driven instead against the BOOTED emulator binary, over a real TLS
socket, at BOTH addresses of the api's default endpoint — the api's own documented
`execute-api` host and the address the control plane PUBLISHES as that api's `ApiEndpoint`, which
is the value a client of the recording holds. All of them hold: two HTTP apis over one `AWS_PROXY`
Lambda integration on an `AutoDeploy` `$default` stage each answer the function's own 200;
`UpdateApi(DisableExecuteApiEndpoint=true)` persists the member and `GetApi` reports it true for
the target and false for the twin; every request to the target's default endpoint is then refused
`404` `{"message":"Not Found"}` with nothing of the integration in it and without the route's
function being invoked for it — read from the function's own CloudWatch Logs group, which holds no
line for a refused request's nonce — while the twin api over the same function answers that
function's 200 in the same instant; and clearing the member puts the same addresses back to being
served, with nothing redeployed and the restored request delivered to the backend.

That cycle is now pinned end to end on the started binary by
`core/router/tests/all/apigatewayv2_execute_api_host_disabled_endpoint.rs`, which drives it at
every spelling of the api's own endpoint host AND at the published `ApiEndpoint`, and in process
by `core/router/tests/all/apigatewayv2_refused_invoke_never_reaches_its_function.rs`. The earlier
report of this same check, `20261114T024946Z-apigatewayv2-3-net-new-causes-a-disabled-execute.md`,
reached the same conclusion for the same legs. A later reader should treat this check as ungraded
rather than as passing; the remaining `_wait_status` timeout it shares with
`20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404.md` is not a
divergence of this contract.

## Steps to Reproduce
Replay apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore: create a Lambda returning a marker body; create two HTTP APIs ('target' and 'twin'), each with an AWS_PROXY integration (PayloadFormatVersion 2.0) to that function, a route 'GET /hit', and a $default stage with AutoDeploy=True; confirm both invoke URLs serve 200 with the marker; call UpdateApi(ApiId=target, DisableExecuteApiEndpoint=True); GET the target invoke URL (expect a continuous run of 404 {"message":"Not Found"}) and the twin's (expect 200 marker); check the backend log carries the twin nonces and none of the refused nonces; call UpdateApi(ApiId=target, DisableExecuteApiEndpoint=False) and GET the target URL again (expect 200 marker and the nonce in the log).
