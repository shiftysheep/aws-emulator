Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-http-target-request-interceptor-input-is-http-version-1-0 bedrock-agentcore__lambda.gateway-http-target-response-interceptor-body-null-under-response-body-filter
Issue-Key: bedrock-agentcore__lambda.gateway-http-target-request-interceptor-input-is-http-version-1-0|run#40|AssertionError|assert seen.get("version") == "1.0", (
Issue-Key: bedrock-agentcore__lambda.gateway-http-target-response-interceptor-body-null-under-response-body-filter|run#40|AssertionError|assert seen.get("statusCode") == 200, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 8f1ae46ad69754419a57d693bb9f5069bd7d679e

# bedrock-agentcore__lambda: the gateway's HTTP-target interceptor input omits interceptorInputVersion and the buffered response's statusCode (2 causes)

> _Note: this issue was identified against the code base at commit `8f1ae46ad69754419a57d693bb9f5069bd7d679e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeGatewayHttpTarget (gateway HTTP passthrough, interceptor Lambda Invoke)

## Description
The gateway's non-MCP HTTP passthrough path now serves these calls and the configured interceptor Lambda IS invoked (both checks got HTTP 200 and parsed the interceptor's own JSON answer), so they are past the 404 that open issue 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md (cause 1) describes and past its recorded replay keys for these two checks; what remains are two fields the interceptor input event does not carry. That issue does not cover these two causes — name it when fixing, but close these separately.

Cause 1 of 2: the HTTP-flavour interceptor input event carries no top-level `interceptorInputVersion`.
AWS: recorded behavior only — when a gateway invokes a REQUEST interceptor for an HTTP/openapi passthrough target, the event handed to the interceptor Lambda carries the contract version at the top level as `interceptorInputVersion` with the value `"1.0"`, beside exactly one section member (`http`) holding `gatewayRequest` with `path`, `httpMethod`, the base64 `body`, and `headers` only when the interceptor's `inputConfiguration.passRequestHeaders` is true. Smithy (bedrock-agentcore-control): `InterceptorInputConfiguration.passRequestHeaders` is a required Boolean and `payloadFilter.exclude` (`InterceptorPayloadFilter`, @length min 1 max 1) selects what the input omits — the version member itself is contract, not modeled, hence recorded behavior only. The interceptor's own answer is version-stamped symmetrically (`interceptorOutputVersion`), which the emulator does require.
Emulator: the event has no `interceptorInputVersion` member at all — the interceptor read `None` where the recording shows `"1.0"`. The check fails at that first assertion, so the sibling assertions in the same leg (`sections == ["http"]`, `gatewayRequest.path`, `httpMethod`, absent `headers` under `passRequestHeaders` false, the decoded body, and the same version after an UpdateGateway that flips `passRequestHeaders` to true) were never reached and are not claimed here either way.
Why: AWS documents the version member as the field an interceptor switches on, so a handler that validates or branches on `interceptorInputVersion` either rejects every event as malformed or silently takes its unversioned/default branch; a handler cannot tell an HTTP-flavour 1.0 input from a future revision of the contract.
Fix: the interceptor-input construction in the gateway data plane's interceptor pipeline (the `http` flavour of the contract, alongside the existing `mcp` one) must stamp the top-level version member before invoking the interceptor Lambda.
Traces: bedrock-agentcore__lambda.gateway-http-target-request-interceptor-input-is-http-version-1-0.

Cause 2 of 2: the RESPONSE interceptor's `http.gatewayResponse` omits the target's `statusCode`.
AWS: recorded behavior only — a RESPONSE interceptor for an HTTP passthrough target is handed the buffered target response under `http.gatewayResponse`, carrying the target's HTTP `statusCode` (200 for a target that answered 200) and its base64 `body`; when `inputConfiguration.payloadFilter.exclude` names the response body selector, the `body` is withheld (null) while the `statusCode` is still present — the filter excludes the payload, not the status. Smithy: `InterceptorPayloadFilter.exclude` is the only input-narrowing control and it selects payload fields.
Emulator: with the response-body filter configured, the interceptor saw `statusCode` `None` (`bodyIsNull` being true is correct); the status of the response it is interceding on is simply not placed in `gatewayResponse`. The leg that follows it in the same check — the interceptor returning `statusCode: 202` with a null `body`, which must answer HTTP 202 while keeping the target's body, and then the same call after the filter is removed, which must deliver the real body — was not reached.
Why: a response interceptor exists to branch on the target's outcome (alarm or rewrite on 5xx, pass 2xx through, strip a body on an error). With no status it cannot distinguish success from failure and every such interceptor takes its fallback branch.
Fix: copy the buffered target response's HTTP status into the `gatewayResponse` section of the interceptor input, independently of the payload filter, in the same interceptor-input construction as cause 1.
Traces: bedrock-agentcore__lambda.gateway-http-target-response-interceptor-body-null-under-response-body-filter.

## Evidence
Cause 1 — check bedrock-agentcore__lambda.gateway-http-target-request-interceptor-input-is-http-version-1-0, at run() line 349:
  AssertionError: interceptorInputVersion was None, expected '1.0'
The interceptor (a Lambda whose handler echoes `event.get("interceptorInputVersion")` and the sorted set of the event's other members back as the body) was invoked and its answer was served with HTTP 200, so the event reached it; the version member was absent from it. Expected: `interceptorInputVersion == "1.0"` at the top level of the event.

Cause 2 — check bedrock-agentcore__lambda.gateway-http-target-response-interceptor-body-null-under-response-body-filter, at run() line 354:
  AssertionError: the interceptor saw target status None, expected 200
The interceptor reported `http.gatewayResponse` with `bodyIsNull` true (correct under the response-body exclusion) and `statusCode` None. Expected: `statusCode` 200, the status the HTTP target answered.

Both values are contract fields, not per-run values: `"1.0"` is fixed text and the status is the target's own response status, so neither varies with host, port, generated name or clock.

## Steps to Reproduce
Common setup: CreateGateway (AWS_IAM authorizer) with an `interceptorConfigurations` entry whose `lambda` names an interceptor function and whose `inputConfiguration` sets `passRequestHeaders` false; add an HTTP/openapi passthrough target over an IAM-auth Lambda function URL that echoes the body it received; wait for gateway and target READY and take `gatewayUrl`.

Cause 1: have the interceptor return, as the transformed gateway request body, a summary of the event it was handed (`event["interceptorInputVersion"]`, the sorted other member names, `http.gatewayRequest.path/httpMethod/headers`, the decoded body). SigV4-sign a POST to `<gatewayUrl host>/<target>/echo` for bedrock-agentcore and read the summary the target echoes back: `interceptorInputVersion` is null, expected "1.0". Repeat after UpdateGateway with `passRequestHeaders` true — the version must still be "1.0".

Cause 2: configure the same interceptor as a RESPONSE interceptor with `inputConfiguration.payloadFilter.exclude` naming the response-body selector, and have it replace the response with a summary of `http.gatewayResponse` (`bodyIsNull`, decoded `bodyText`, `statusCode`). POST through the gateway to the target and read the summary: `statusCode` is null, expected the target's 200, while `bodyIsNull` is correctly true. Then have the interceptor return `{"statusCode": 202, "body": null}` — the call must answer HTTP 202 with the target's body preserved — and remove the filter, after which the interceptor must receive the target's real body.
