Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__lambda.metrics-lambda-function-url-invoke-meters-the-same-as-the-invoke-api
Issue-Key: cloudwatch__lambda.metrics-lambda-function-url-invoke-meters-the-same-as-the-invoke-api|_create_url#5|AssertionError|assert not (p := ctx.published_url_mismatch(cfg["FunctionUrl"])), p
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# cloudwatch__lambda: REOPENS — the function-URL address CreateFunctionUrlConfig publishes is still not served, so function-URL invokes can never be metered against the Invoke API

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunctionUrlConfig

## Description
REOPENS 20261205T191423Z-cloudwatch-lambda-the-function-url-address-createfunctionurlconfig-publishes.md: its fix left the call refused. That issue claimed this exact cause for this exact service and is marked fixed, yet the check aborts again at the same gate. It is not a new defect; it is the same announcement defect, now in its host-label form. The open sibling 20261221T182558Z-cloudfront-lambda-reopens-the-published-lambda-functionurl-again.md carries only the cloudfront__lambda replay keys.

Cause 1 of 1: the FunctionUrl published by CreateFunctionUrlConfig names an authority the emulator neither binds nor resolves, so a function-URL invocation can never be made and therefore never metered.
AWS: Smithy (com.amazonaws.lambda#AWSGirApiService) documents CreateFunctionUrlConfigResponse$FunctionUrl as "The HTTP URL endpoint for your function." — the address the caller requests. On AWS it is https://<url-id>.lambda-url.<region>.on.aws/, the url id being the first host label; an invoke through it is metered into AWS/Lambda Invocations and Duration for that function exactly as an Invoke API call is (recorded behavior for the metering equivalence).
Emulator: FunctionUrl is published as https://<32-hex url id>.lambda-url.<region>.localhost:<port>/ — a vanity host under .localhost the emulator does not listen on, on a port other than the one it serves: `AssertionError: the emulator published https://<url-id>.lambda-url.us-west-2.localhost:<port>/: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<served port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The url id and ports are per-run values; the announced authority shape and the fact that nothing serves it are the defect.
Why: a client that reads FunctionUrl and requests it has no reachable target, so the differential this check exists for — a function-URL invoke publishing the same AWS/Lambda Invocations/Duration series as an Invoke API call — cannot be observed at all, no matter how correct the metric pipeline behind it is.
Fix: the function-URL published-address construction behind CreateFunctionUrlConfig/GetFunctionUrlConfig in the lambda handler and its state, plus listener/Host admission for the announced per-resource host and the function-URL router that resolves the url id from the first host label, and the metric emission on that data-plane path.
Traces: cloudwatch__lambda.metrics-lambda-function-url-invoke-meters-the-same-as-the-invoke-api.

## Evidence
Expected (AWS): CreateFunctionUrlConfig returns a FunctionUrl whose first host label is the url id and whose second is `lambda-url`, on an authority that answers; a request to it invokes the function and is metered into AWS/Lambda Invocations and Duration for that function, matching an Invoke API call.

Actual (emulator):
  cloudwatch__lambda.metrics-lambda-function-url-invoke-meters-the-same-as-the-invoke-api ->
    AssertionError: the emulator published https://c71902f8c7804d82b90e6170098d3a57.lambda-url.us-west-2.localhost:41897/: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37985/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The hex url id and the ports are per-run values; the divergence is the announced authority and the fact that nothing serves it.

## Steps to Reproduce
1. Create an execution role and a Lambda function; wait for State=Active.
2. CreateFunctionUrlConfig on the function and read FunctionUrl.
3. Request that URL once, and Invoke the same function once through the Lambda API.
4. GetMetricData/GetMetricStatistics for AWS/Lambda Invocations and Duration on that function.
5. Observe step 3 cannot even be attempted: the announced authority is <32-hex url id>.lambda-url.<region>.localhost:<port> — a host nothing resolves and the emulator does not bind, on a port other than its served port.
