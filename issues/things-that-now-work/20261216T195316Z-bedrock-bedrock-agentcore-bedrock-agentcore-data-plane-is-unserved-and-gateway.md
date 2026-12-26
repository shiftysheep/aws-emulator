Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected
Issue-Key: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock|run#11|AssertionError|assert listed.status_code == 200, f"GET /v1/models answered {listed.status_code}: {listed.text[:300]!r}"
Issue-Key: bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected|run#10|AssertionError|assert (denied.status_code, kind) == (403, "AccessDeniedException"), (
Issue-Key: bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock|_ready_gateway#9|AssertionError|assert (published.scheme, published.path) == ("https", "/mcp") and len(labels) > 5 and (
Issue-Key: bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected|_ready_gateway#8|AssertionError|assert (published.scheme, published.path) == ("https", "/mcp") and len(labels) > 5 and (
Issue-Key: bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected|_ready_gateway#8|AssertionError|assert (published.scheme, published.path) == ("https", "/mcp") and len(labels) > 5 and (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore data plane is unserved and gateway URLs have the wrong shape (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGateway

## Description
Two net-new root causes behind the agentcore gateway checks. Both must be closed before submitting.

Cause 1 of 2: no emulated service answers for bedrock-agentcore, so the gateway data plane 404s.
AWS: once a gateway with an inference target is READY, HTTP requests to its published URL (GET /v1/models, POST /v1/chat/completions, the MCP endpoint) are served by the bedrock-agentcore data plane, which forwards to Bedrock; a caller whose role lacks bedrock:InvokeModel is refused with HTTP 403 and AccessDeniedException.
Emulator: those requests answer HTTP 404 with body {"__type":"UnknownService","message":"no emulated service is registered for 'bedrock-agentcore'"} - the service is not registered at all, so both the success path and the 403 authorization refusal are unreachable.
Why: a client cannot invoke anything through an agentcore gateway, and a 404/UnknownService is indistinguishable from a wrong URL, so it cannot even diagnose the failure; authorization behaviour (403 vs 200) cannot be relied on.
Fix: register and serve the bedrock-agentcore data-plane endpoint (gateway invoke routing), including its authorization check.
Traces: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock, bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected

Cause 2 of 2: the gateway URL does not have the published form.
AWS: a READY gateway's URL is https://<gatewayId>.gateway.bedrock-agentcore.<region>.<domain>/mcp - scheme https, path /mcp, and a host of more than five dot-separated labels whose second label is "gateway" and third "bedrock-agentcore". The gateway id and region are the variable parts.
Emulator: GetGateway/CreateGateway publish a 99-character URL that does not match that form (wrong scheme/path/host labels).
Why: clients derive the MCP endpoint from the gateway URL (and some construct it themselves from the id and region); a differently shaped URL breaks both, and SDK/MCP clients that validate the host reject it.
Fix: the CreateGateway/GetGateway serializer that mints gatewayUrl in the agentcore-control handler.
Traces: bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock, bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected, bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected

## Evidence
Cause 1: "GET /v1/models answered 404: '{\"__type\":\"UnknownService\",\"message\":\"no emulated service is registered for 'bedrock-agentcore'\"}'" and "without bedrock:InvokeModel the call answered 404 'UnknownService', expected 403 'AccessDeniedException'".
Cause 2: "the gateway URL (99 characters) is not https://<id>.gateway.bedrock-agentcore.<region>.<domain>/mcp" in all three mantle-target checks; the assertion requires (scheme, path) == ('https', '/mcp') with more than five host labels and labels[1]=='gateway', labels[2]=='bedrock-agentcore'.

## Steps to Reproduce
1. CreateGateway (bedrock-agentcore-control) with a role allowing bedrock:InvokeModel and wait for READY; read its URL - AWS publishes https://<id>.gateway.bedrock-agentcore.<region>.amazonaws.com/mcp, the emulator publishes a differently shaped 99-character URL.
2. Create an inference/mantle target on the gateway.
3. GET <gatewayHost>/v1/models and POST <gatewayHost>/v1/chat/completions: AWS serves the models/completions; the emulator answers 404 UnknownService for 'bedrock-agentcore'.
4. Repeat step 3 with a role lacking bedrock:InvokeModel: AWS answers 403 AccessDeniedException.
