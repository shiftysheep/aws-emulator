Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot apigatewayv2.deploy-apigatewayv2-1-http-api-cors-removed-in-place-then-api-replaced apigatewayv2.simple-response-authorizer-under-payload-format-1-0-fails-500 apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore|_http#24|Timeout|except urllib.error.HTTPError as exc:
Issue-Key: apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot|run#43|Timeout|pinned_samples.append(_get(pinned_url))
Issue-Key: apigatewayv2.deploy-apigatewayv2-1-http-api-cors-removed-in-place-then-api-replaced|_poll_http#65|Timeout|time.sleep(interval_s)
Issue-Key: apigatewayv2.simple-response-authorizer-under-payload-format-1-0-fails-500|_poll_http#16|Timeout|time.sleep(interval_s)
Issue-Key: apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys|run#37|AssertionError|assert status == 200, (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 5f5b88748cc2de2378ec2f69dc8f95f87089086e

# apigatewayv2: 2 net-new causes — four execute-api HTTP data-plane scenarios never settle inside the budget, and a CORS preflight to an invoke URL is answered 500 AmbiguousService by the front door

> _Note: this issue was identified against the code base at commit `5f5b88748cc2de2378ec2f69dc8f95f87089086e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane: $default route and OPTIONS preflight)

## Description
Two net-new root causes on the apigatewayv2 execute-api data plane. Both are grounded in failing behavioral checks of this run; neither is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 2 — the execute-api HTTP data plane never produces the awaited response, so four scenarios spin to the runner's 60 s cap and reach no verdict.
AWS: recorded behavior only. In the recordings an HTTP API with a deployed stage answers its execute-api invoke URL within seconds, and each check's bounded poll (it accepts the first response matching the scenario's predicate) terminates well inside the budget: the DisableExecuteApiEndpoint gate answers 404 {"message":"Not Found"} while disabled and the route's own response once restored; a manually-deployed (AutoDeploy=false) stage answers the snapshot of the deployment it was created from; an HTTP API whose CorsConfiguration is removed in place and whose API is then replaced keeps answering across both steps; and a REQUEST authorizer returning the simple-response shape ({"isAuthorized":...}) on an integration pinned to PayloadFormatVersion 1.0 makes the route answer 500 {"message":"Internal Server Error"} (AWS supports the simple response only at payload format 2.0).
Emulator: none of the four checks receives any response the predicate accepts; each is cut off with `Check timed out after 60.0s`, so no status, body or header of the scenario is ever observed.
Why: a client cannot use these behaviours at all — a waiter or CI step polling the invoke URL hangs until its own deadline instead of seeing the 404 gate, the stage snapshot, the CORS change or the 500 the bad authorizer/payload-format pairing must produce.
Fix: the execute-api HTTP data-plane front door and stage/deployment dispatch for an HTTP API (the component that binds a deployed stage to the published invoke endpoint and answers route requests), plus the authorizer-response interpretation for PayloadFormatVersion 1.0 in that same path.
Related but NOT covering (the replay reports these checks as unowned): open issue 20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404.md and open issue 20261208T172954Z-apigatewayv2-disableexecuteapiendpoint-is-unobservable-the-aws-proxy-http.md describe the same two deep-* scenarios reaching no verdict; fixed issue 20261205T172649Z-apigatewayv2-2-net-new-causes-per-route-throttling.md claimed the CFN CORS-removal / API-replacement scenario, which still times out.
Traces: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore, apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot, apigatewayv2.deploy-apigatewayv2-1-http-api-cors-removed-in-place-then-api-replaced, apigatewayv2.simple-response-authorizer-under-payload-format-1-0-fails-500.

Cause 2 of 2 — a request to an HTTP API's invoke URL is not resolved to the execute-api data plane at all: the emulator's front door answers 500 with its own AmbiguousService document.
AWS: a CORS preflight `OPTIONS /` from an allowed origin against an HTTP API that has a $default route bound to a Lambda proxy integration is forwarded to that route and answered 200 by the function (the API declares no CorsConfiguration in this scenario, so the preflight is served by the integration, not by API Gateway's CORS layer). The response is the integration's; no AWS error code is involved.
Emulator: the request is answered `500` with body `{"__type":"AmbiguousService","message":"2 emulated services all claim requests for '<unresolved>': apigateway, cognito-idp; the request is rejected rather than served by an arbitrary one"}`. The fixed text here is entirely the emulator's own — AWS has no `AmbiguousService` type and never names emulated services; the service list and the `<unresolved>` placeholder are internal routing state. The request never reaches the API's $default route.
Why: the request is dispatched by the emulator's service-identification layer instead of the execute-api data plane, so any data-plane call on that address fails with a 500 carrying a non-AWS error type. A client sees an unparseable 5xx where AWS served the integration's 200, and CORS-dependent browsers/SDKs break outright.
Fix: the emulator's front-door request routing / service resolution for execute-api data-plane addresses — a request on an API's published invoke address must be routed to the apigatewayv2 execute-api data plane and never offered to the control-plane service matcher (which cannot disambiguate `apigateway` from `cognito-idp`).
Traces: apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys (assertion at line 194 of the check).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 402/446 passed (90.1%). Service heading `### apigatewayv2`: 218/233 (94%), 15 failed; the 10 other failures under that heading are reported OWNED by existing issues and are excluded here.

Cause 1 — identical error on four checks:
  [mismatch] apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore
    Error: Check timed out after 60.0s
  [mismatch] apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot
    Error: Check timed out after 60.0s
  [mismatch] apigatewayv2.deploy-apigatewayv2-1-http-api-cors-removed-in-place-then-api-replaced
    Error: Check timed out after 60.0s
  [mismatch] apigatewayv2.simple-response-authorizer-under-payload-format-1-0-fails-500
    Error: Check timed out after 60.0s
Expected (AWS, per the recordings): each poll returns an accepted response in seconds and the check reaches a verdict. Actual (emulator): no accepted response inside 60 s, so the scenario is ungraded.

Cause 2 —
  [mismatch] apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys
    File "check_apigatewayv2_deploy_apigatewayv2_3_cdk_http_api_cors_lambda_default_route_serves_then_destroys.py", line 194, in run
      assert status == 200, (
    AssertionError: preflight OPTIONS / from the allowed origin answered 500 '{"__type":"AmbiguousService","message":"2 emulated services all claim requests for \'<unresolved>\': apigateway, cognito-idp; the request is rejected rather than served by an arbitrary one"}'; real AWS forwards it through the $default route to the Lambda and answers 200
Expected: HTTP 200 from the Lambda behind the $default route. Actual: HTTP 500 with the emulator's `AmbiguousService` document. The set of claiming services named in the message is per-run internal state; the divergence is the 500 status and the non-AWS error type in place of the integration's response.

## Steps to Reproduce
1. Build and boot the emulator, then replay the five checks listed in trace_ids.

Cause 2 by hand:
1. Create an HTTP API (apigatewayv2.create_api ProtocolType=HTTP) with a Lambda AWS_PROXY integration bound to the `$default` route and a `$default` stage with AutoDeploy=true; grant apigateway.amazonaws.com lambda:InvokeFunction.
2. Send `OPTIONS /` to the API's published invoke URL with an `Origin` header.
   Expected: 200, the Lambda's response (the API declares no CorsConfiguration, so the preflight is proxied).
   Actual: 500 `{"__type":"AmbiguousService","message":"2 emulated services all claim requests for '<unresolved>': apigateway, cognito-idp; ..."}` — the request never reaches the route.

Cause 1 by hand (any of the four):
1. Create an HTTP API with a deployed stage, then poll its execute-api invoke URL for the scenario's expected response (404 {"message":"Not Found"} with DisableExecuteApiEndpoint=true; the deployment snapshot of a manually-deployed stage; the route's response after CorsConfiguration is removed; 500 {"message":"Internal Server Error"} for a simple-response REQUEST authorizer on a PayloadFormatVersion 1.0 integration).
   Expected: an accepted response within seconds. Actual: the poll never accepts and the scenario is cut off at the 60 s cap.
