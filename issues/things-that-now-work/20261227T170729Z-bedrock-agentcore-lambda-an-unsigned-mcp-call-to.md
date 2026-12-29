Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-authenticate-only-defers-to-request-interceptor-denial-rejected
Issue-Key: bedrock-agentcore__lambda.gateway-authenticate-only-defers-to-request-interceptor-denial-rejected|run#56|AssertionError|assert bare == {
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 688c9d6ce53680c716d43ea9ddbe59fdce9569c3

# bedrock-agentcore__lambda: an unsigned MCP call to an AUTHENTICATE_ONLY gateway is refused with an AWS-JSON UnauthorizedException envelope instead of the JSON-RPC -32001 authentication error

> _Note: this issue was identified against the code base at commit `688c9d6ce53680c716d43ea9ddbe59fdce9569c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeGateway

## Description
Cause 1 of 1 — the gateway MCP endpoint's authentication refusal is serialized in the wrong envelope (check: bedrock-agentcore__lambda.gateway-authenticate-only-defers-to-request-interceptor-denial-rejected).
AWS: recorded behavior only — the gateway's MCP endpoint is not a modelled Smithy operation, so the model says nothing about its body. An unsigned tools/call request to a gateway whose authorizer is AUTHENTICATE_ONLY is refused at the door with HTTP 401 and a JSON-RPC 2.0 body: {"jsonrpc": "2.0", "id": <the id echoed from the request>, "error": {"code": -32001, "message": "Authentication error - Invalid credentials"}}. The fixed parts are the jsonrpc version, the error code -32001 and the message text "Authentication error - Invalid credentials"; the only variable part is the request's own id, copied from the request.
Emulator: the HTTP status is right (401), but the body is an AWS-JSON error envelope — {"__type": "UnauthorizedException", "message": "Unauthorized"} — with no jsonrpc member, no id and no JSON-RPC error object, so neither the code nor the message AWS returns is present.
Why: an MCP client parses the JSON-RPC envelope: it cannot correlate the refusal with the request it sent (no id), cannot distinguish an authentication failure (-32001) from a tool or protocol error, and typically reports a malformed/unparseable response instead of 'invalid credentials'. Interceptor-level refusals on the same endpoint are JSON-RPC (code -32003), so the two refusal classes are not even mutually comparable.
Fix: the error serializer of the gateway data-plane (MCP front door) handler — the unauthenticated path must emit the JSON-RPC error envelope the endpoint speaks, not the control-plane AWS-JSON envelope. Related open issue 20261224T024835Z-bedrock-agentcore-lambda-3-net-new-gateway-representation.md covers gateway URL/target routing but does not carry this check's replay key.
Traces: the failing check below.

## Evidence
Expected (AWS): HTTP 401 with body {"jsonrpc": "2.0", "id": 3, "error": {"code": -32001, "message": "Authentication error - Invalid credentials"}} (id echoed from the request).
Actual (emulator): HTTP 401 with body {'__type': 'UnauthorizedException', 'message': 'Unauthorized'}.
Replay detail: check_bedrock_agentcore__lambda_gateway_authenticate_only_defers_to_request_interceptor_denial_rejected.py line 414 — assert bare == {...} -> AssertionError: the unsigned call's body was {'__type': 'UnauthorizedException', 'message': 'Unauthorized'}.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a gateway with authorizerType AUTHENTICATE_ONLY and a Lambda tool target, and wait for it to be READY.
3. POST a JSON-RPC tools/call body ({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{...}}) to the gateway's MCP URL WITHOUT SigV4 signing.
4. Observe the response body: the emulator answers 401 with an AWS-JSON UnauthorizedException envelope instead of the JSON-RPC error object carrying code -32001 and the request's id.
