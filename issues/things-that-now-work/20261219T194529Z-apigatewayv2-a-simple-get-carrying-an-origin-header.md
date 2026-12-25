Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys|run#37|AssertionError|assert status == 200 and json.loads(text).get("marker") == marker, (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cdbd9ca9281abf719ce2c7cff156083b5a742b08

# apigatewayv2: a simple GET carrying an Origin header to an HTTP API's invoke URL is answered 500 AmbiguousService by the front door instead of the $default route's integration response

> _Note: this issue was identified against the code base at commit `cdbd9ca9281abf719ce2c7cff156083b5a742b08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api HTTP data plane, $default route)

## Description
One net-new root cause on the apigatewayv2 execute-api HTTP data plane, grounded in the single failing behavioral check of this run that the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1 — a data-plane request on an HTTP API's published invoke address is not resolved to the execute-api data plane: the emulator's front door answers it with its own 500 AmbiguousService document instead of dispatching it to the API's $default route.

AWS: recorded behavior only for the data plane — Smithy com.amazonaws.apigatewayv2#ApiGatewayV2 (version 2018-11-29, protocol restJson1, endpointPrefix/arnNamespace "apigateway", sigv4Name "apigateway", common_errors: [TooManyRequestsException]) models the control plane only; it declares no data-plane invoke operation and no error shape named AmbiguousService. In the recording, an HTTP API created with CorsConfiguration {AllowOrigins: [<allowed origin>], AllowMethods: [GET]} and a $default route bound to a Lambda AWS_PROXY integration, served from a $default stage with AutoDeploy=true, answers `GET /` on its published invoke URL (the same ApiEndpoint GetApi publishes) with HTTP 200 and the function's own body, and — when the request carries an `Origin` header whose value is in AllowOrigins — adds `access-control-allow-origin: <the request's Origin>`. No AWS error code is involved on this path.

Emulator: the same `GET /`, differing from the immediately preceding request only in carrying the `Origin` header, is answered HTTP 500 with body `{"__type":"AmbiguousService","message":"2 emulated services all claim requests for '<unresolved>': apigateway, ec2; the request is rejected rather than served by an arbitrary one"}`. In that message the whole text is the emulator's own — AWS has no `AmbiguousService` `__type` and never names emulated services — and its variable parts (the claim count `2`, the service list `apigateway, ec2`, and the `<unresolved>` host placeholder) are internal routing state, not anything derived from the request. Note that in the same check the preceding `GET /` to the identical URL without an `Origin` header was answered 200 with exactly the integration's body ({"marker": ..., "path": "/", "method": "GET"}), so the front door does bind this address to the execute-api data plane on some requests and fails to resolve the very same host on others: the resolution is not a stable function of the request address.

Why: a client calling the invoke address AWS published for its API gets an unparseable non-AWS 5xx where AWS served the integration's 200. Because the failure is triggered by a plain `Origin` header, every browser-originated call to the API fails while a curl-style call succeeds, so a CORS-dependent front end is broken outright even though the API, stage, route, integration and CorsConfiguration are all correct; the response also carries no `access-control-allow-origin`, so the browser additionally reports a CORS error rather than the 500.

Fix: the emulator's front-door request routing / service resolution for execute-api data-plane addresses — a request on an API's published invoke address must be resolved to the apigatewayv2 execute-api data plane deterministically, from the address alone and regardless of request headers, and must never be handed to the control-plane service matcher (which cannot disambiguate the shared `apigateway` endpoint prefix from the other claimant and so rejects the request). The CORS-header decoration on simple (non-preflight) requests belongs in the same data-plane path once the request is routed.

Related but NOT covering: open issue 20261213T184451Z-apigatewayv2-2-net-new-causes-four-execute-api.md lists this check id and describes the same AmbiguousService front-door refusal, but its replay key binds the OPTIONS-preflight assertion of the check (run#37 / line 194), whereas this run fails earlier, at the simple `GET /` with an allowed Origin (line 181); the replay report therefore reports this failure as unowned.

Traces: apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 439/496 passed (88.5%); service heading `### apigatewayv2` 238/263 (90%), 25 failed, of which 24 are reported OWNED by existing issues and excluded here.

  [mismatch] apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys
    File "check_apigatewayv2_deploy_apigatewayv2_3_cdk_http_api_cors_lambda_default_route_serves_then_destroys.py", line 181, in run
      assert status == 200 and json.loads(text).get("marker") == marker, (
    AssertionError: GET / with an allowed Origin answered 500 '{"__type":"AmbiguousService","message":"2 emulated services all claim requests for \'<unresolved>\': apigateway, ec2; the request is rejected rather than served by an arbitrary one"}'

Expected (AWS, per the recording): HTTP 200 with the Lambda proxy integration's JSON body and header `access-control-allow-origin: <the request's Origin>`, because that Origin is in the API's CorsConfiguration.AllowOrigins.
Actual (emulator): HTTP 500 with the emulator's `AmbiguousService` document; the request never reaches the $default route.

Context from the same check, immediately before the failing step: the identical URL, requested with no `Origin` header, was answered 200 with the integration's body, and the stack's ApiEndpoint output equalled GetApi's ApiEndpoint, and GetStages showed only `$default` with AutoDeploy=true — so the API, stage, route and endpoint publication are all correct and only the front-door resolution of the request diverges. The claim count, the named emulated services and the `<unresolved>` placeholder in the message are per-run internal routing state; the requirement being violated is the 200 integration response, and the divergence is the 500 status plus the non-AWS `AmbiguousService` type.

## Steps to Reproduce
1. Build and boot the emulator, then replay apigatewayv2.deploy-apigatewayv2-3-cdk-http-api-cors-lambda-default-route-serves-then-destroys.

By hand:
1. Create an HTTP API (apigatewayv2 CreateApi, ProtocolType=HTTP) with CorsConfiguration {AllowOrigins: ["https://example.test"], AllowMethods: ["GET"]}, a Lambda AWS_PROXY integration bound to the `$default` route, and a `$default` stage with AutoDeploy=true; grant apigateway.amazonaws.com lambda:InvokeFunction on the function.
2. GET the API's published invoke URL (`<GetApi.ApiEndpoint>/`) with NO Origin header.
   Observed: 200 with the function's body (this already works).
3. Repeat the same GET with header `Origin: https://example.test`.
   Expected: 200 with the function's body and `access-control-allow-origin: https://example.test`.
   Actual: 500 `{"__type":"AmbiguousService","message":"2 emulated services all claim requests for '<unresolved>': apigateway, ec2; the request is rejected rather than served by an arbitrary one"}` — the request is rejected by the front door's service matcher and never reaches the route.
