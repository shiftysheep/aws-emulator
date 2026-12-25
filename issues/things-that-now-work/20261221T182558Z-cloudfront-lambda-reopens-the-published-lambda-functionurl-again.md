Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda.deep-cloudfront-2-cf-edge-enforce-allowed-methods-post-rejected cloudfront__lambda.origin-access-control-signs-lambda-url-origin-and-direct-call-denied
Issue-Key: cloudfront__lambda.deep-cloudfront-2-cf-edge-enforce-allowed-methods-post-rejected|run#57|PublishedUrlRejected|_url, _route = ctx.endpoint_route(direct_url)
Issue-Key: cloudfront__lambda.origin-access-control-signs-lambda-url-origin-and-direct-call-denied|run#42|PublishedUrlRejected|_url, _route = ctx.endpoint_route(function_url)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 476276e4cd69eaa705dda842d17a12c7792e2ab1

# cloudfront__lambda: REOPENS — the published Lambda FunctionUrl again names an unserved <url-id>.lambda-url.<region>.localhost:<port> host, so no function-URL origin can be reached

> _Note: this issue was identified against the code base at commit `476276e4cd69eaa705dda842d17a12c7792e2ab1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunctionUrlConfig

## Description
REOPENS 20261205T173226Z-cloudfront-lambda-the-published-lambda-function-url-names.md: its fix left the call refused. That issue carries both of the replay keys below and is marked fixed, but both checks abort again at exactly the same gate — the announced function-URL authority is not an address the emulator is reached on. It is not a new defect; it is the same announcement defect in its new (host-label) form.

Cause 1 of 1: the FunctionUrl a function URL config publishes announces an authority the emulator neither binds nor resolves.
AWS: Smithy (com.amazonaws.lambda#AWSGirApiService) documents CreateFunctionUrlConfigResponse$FunctionUrl / GetFunctionUrlConfigResponse$FunctionUrl as "The HTTP URL endpoint for your function." — i.e. the address the caller then requests, and the host a CloudFront distribution uses as the origin DomainName of a function-URL origin (OAC origin type `lambda`). The requirement is that the published endpoint be an address that actually answers, with path and query appended unchanged; the concrete host, port and url id are per-environment values and are not part of the contract. On AWS the form is https://<url-id>.lambda-url.<region>.on.aws/ (url id as the first host label, `lambda-url` as the second).
Emulator: FunctionUrl is published as https://<32-hex url id>.lambda-url.<region>.localhost:<port>/ — an AWS-shaped vanity host under .localhost that the emulator does not listen on, on a port that is not even the port it serves (the harness names a different loopback port in the same message). Every client is refused before a request is made: `simparity.published.PublishedUrlRejected: endpoint_url was given https://<url-id>.lambda-url.us-west-2.localhost:<port>/... (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<served port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. (The url ids, ports and nonce in the recorded messages are per-run values; the defect is the announced authority and the fact that nothing serves it.)
Note the history, so the fix does not oscillate again: the earlier fix published https://<host:port>/_aws/lambda-url/<url-id>/, which was then filed as a defect too (fixed issue 20261217T032104Z-cloudfront-lambda-logs-createfunctionurlconfig-returns-a-path-based.md: a function URL must identify itself by HOST so it can be a CloudFront origin DomainName). Both requirements hold at once: the url id must be the first host label AND the announced host:port must be an interface the emulator binds and admits (a per-resource listener is explicitly allowed by the published-URL contract), with the function-URL router taking the url id from that host label.
Why: a client that does what the contract says — read FunctionUrl and request it, or hand its host to CloudFront as an origin DomainName — has no reachable target at all, so the entire function-URL data plane is unobservable: neither the edge-enforced allowed-methods refusal (POST refused at the distribution, GET served from the function-URL origin) nor the OAC-signed-origin vs direct-call-denied differential can be exercised, no matter how correct CloudFront's own behavior is.
Fix: the function-URL published-address construction behind CreateFunctionUrlConfig/GetFunctionUrlConfig in the lambda handler and its state, together with the listener/Host admission for the announced per-resource host and the function-URL request router that must resolve the url id from the host label; the same resolution is used where CloudFront resolves a function-URL origin DomainName.
Traces: cloudfront__lambda.deep-cloudfront-2-cf-edge-enforce-allowed-methods-post-rejected, cloudfront__lambda.origin-access-control-signs-lambda-url-origin-and-direct-call-denied.

## Evidence
Expected (AWS): CreateFunctionUrlConfig/GetFunctionUrlConfig return a FunctionUrl whose first host label is the url id and whose second label is `lambda-url`, on an authority that actually answers the function's invocations (on this emulator: a per-resource listener it binds, or its own serving authority), path and query appended unchanged.

Actual (emulator):
  cloudfront__lambda.deep-cloudfront-2-cf-edge-enforce-allowed-methods-post-rejected ->
    simparity.published.PublishedUrlRejected: endpoint_url was given https://3db971802ed94b639c423e4d4519812c.lambda-url.us-west-2.localhost:37629/?nonce=p1797877222403334262 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:46715/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
  cloudfront__lambda.origin-access-control-signs-lambda-url-origin-and-direct-call-denied ->
    simparity.published.PublishedUrlRejected: endpoint_url was given https://72c627461b794dd28dd1ae48dad3e28d.lambda-url.us-west-2.localhost:36115/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37327/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The hex url ids, the ports and the nonce are per-run values. The divergence is that the announced authority (<url-id>.lambda-url.<region>.localhost:<port>) is neither resolvable nor an interface the emulator admits, and names a port other than the one it serves.

## Steps to Reproduce
1. Create an execution role and a Lambda function (a python handler returning 200 with a marker body); wait for State=Active.
2. CreateFunctionUrlConfig on the function (AuthType=NONE for the allowed-methods check, AWS_IAM for the OAC check) and read FunctionUrl (GetFunctionUrlConfig returns the same value).
3. Request that URL directly, or create a distribution whose origin DomainName is that URL's host and request the edge.
4. Observe the announced authority is <32-hex url id>.lambda-url.<region>.localhost:<port> — a host nothing resolves and the emulator does not bind, on a port other than its served port — so the request has no target and the published endpoint is refused before any invocation.
