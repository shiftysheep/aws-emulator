Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected
Issue-Key: bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected|run#17|AssertionError|assert (unrouted.status_code, unrouted.json()) == (
Issue-Key: bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock|_ready_gateway#9|AssertionError|assert (published.scheme, published.path) == ("https", "/mcp") and len(labels) > 5 and (
Issue-Key: bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected|_ready_gateway#8|AssertionError|assert (published.scheme, published.path) == ("https", "/mcp") and len(labels) > 5 and (
Issue-Key: bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected|_ready_gateway#8|AssertionError|assert (published.scheme, published.path) == ("https", "/mcp") and len(labels) > 5 and (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 1e18cfedaabbf3317b8255b8856a4d6925d0f165

# bedrock__bedrock-agentcore: 2 net-new causes — a gateway inference path answers an unserved model id 400 ValidationException instead of 404 ResourceNotFoundException, and CreateGateway's gatewayUrl does not name the gateway in its host

> _Note: this issue was identified against the code base at commit `1e18cfedaabbf3317b8255b8856a4d6925d0f165`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGateway

## Description
Two root causes on the AgentCore gateway inference surface, both grounded in failing checks listed under the suite's `### bedrock__bedrock-agentcore` heading. Neither is marked ALREADY FILED or OWNED. Related but NOT covering them: open issue 20261224T024835Z-bedrock-agentcore-lambda-3-net-new-gateway-representation.md carries the same gatewayUrl symptom for the bedrock-agentcore__lambda checks; the causes here are filed separately because they are grounded in different checks and a different service heading.

Cause 1 of 2: a POST to a gateway's inference path for a model id no target serves is refused as a 400 ValidationException instead of AWS's 404 ResourceNotFoundException. Failing check: bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected.
AWS: recorded behavior only (the gateway data plane is served over the gateway's own endpoint, not through a modeled AgentCore operation) — POST /inference/model/<url-encoded modelId>/invoke on a gateway that has a bedrock-runtime connector target, for a model id none of its inference targets serves, answers HTTP 404 with header x-amzn-errortype: ResourceNotFoundException and the body {"message": "Model '<modelId>' not found on any target."}. Fixed text: "Model '" … "' not found on any target."; variable part: the modelId taken from the request path. (The same check's earlier assertions pass, so the 403 AccessDeniedException path and its message are already right.)
Emulator: answers HTTP 400 with body {"__type":"ValidationException","message":"This completion request cannot be forwarded: the model <modelId> is not one this gateway's inference targets serve"} — the wrong status (400 vs 404), the wrong error type (ValidationException vs ResourceNotFoundException), an emulator-authored sentence, and a body keyed "__type"/"message" rather than "message" alone.
Why: a client that retries or falls back on 404/ResourceNotFoundException ("this gateway does not serve that model") instead sees a non-retryable 400 validation failure, and anything reading x-amzn-errortype routes the failure to the wrong handler.
Fix: the gateway inference-path router's model-resolution refusal in the bedrock-agentcore gateway data plane — the status, the error type it announces and the body it serializes for a model no target serves.
Traces: bedrock__bedrock-agentcore.gateway-inference-target-without-invoke-permission-rejected.

Cause 2 of 2: CreateGateway's gatewayUrl puts the gateway id in a path prefix instead of in the host, so the published URL is not the per-gateway endpoint form. Failing checks: bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock, bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected, bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected.
AWS: recorded behavior only — CreateGateway answers a gatewayUrl whose scheme is https, whose path is exactly /mcp, and whose host begins with the labels <gatewayId>.gateway.bedrock-agentcore.<region> followed by the environment's domain (more than five labels in total). The gateway id as the leading host label and the /mcp path are the requirement; the trailing domain, the host's address and any port are environment-specific and are not.
Emulator: serves a gatewayUrl of the form https://<host>:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp — the gateway id appears in a path prefix, the host names no gateway, and the path is not /mcp. (Observed verbatim on the same surface as 'https://127.0.0.1:43115/_aws/bedrock-agentcore-gateway/ctxgw08ba9482d07a-dtkl814qlx/mcp'; the address and port there are per-run values, the SHAPE is the defect.) Every check that derives the gateway's host from gatewayUrl stops here, so the Mantle connector target behind it is never exercised at all.
Why: a client builds its MCP endpoint, its Host header and its SigV4 signing scope from gatewayUrl; with the id in the path rather than the host, per-gateway host routing, virtual-host based clients and anything parsing the published endpoint address the wrong gateway (or no gateway).
Fix: the gatewayUrl composition in the AgentCore control plane's CreateGateway/GetGateway/ListGateways output (the published per-gateway endpoint form) and the gateway data plane's routing that must accept requests on that form.
Traces: bedrock__bedrock-agentcore.gateway-mantle-connector-routes-chat-completions-to-bedrock; bedrock__bedrock-agentcore.gateway-mantle-target-unserved-model-rejected; bedrock__bedrock-agentcore.gateway-mantle-target-without-create-inference-rejected.

## Evidence
Cause 1 — expected (AWS): (404, {"message": "Model '<modelId>' not found on any target."}) with header x-amzn-errortype: ResourceNotFoundException. Actual (emulator): 400 with body '{"__type":"ValidationException","message":"This completion request cannot be forwarded: the model amazon.nova-none-v9:0 is not one this gateway\'s inference targets serve"}' (amazon.nova-none-v9:0 is the model id the request named — the variable part). Check assertion: AssertionError: an unserved model id answered 400: '{"__type":"ValidationException",...}'.

Cause 2 — expected (AWS): urlparse(gatewayUrl) gives scheme 'https', path '/mcp' and a hostname whose first four labels are [<gatewayId>, 'gateway', 'bedrock-agentcore', <region>] with more than five labels in all. Actual (emulator): a 99-character URL of the form https://<host>:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp — assertion "the gateway URL (99 characters) is not https://<id>.gateway.bedrock-agentcore.<region>.<domain>/mcp" in all three mantle checks; the same shape is visible verbatim elsewhere in the replay as 'https://127.0.0.1:43115/_aws/bedrock-agentcore-gateway/ctxgw08ba9482d07a-dtkl814qlx/mcp'.

## Steps to Reproduce
Cause 1: create an IAM role trusted by bedrock-agentcore.amazonaws.com with bedrock:List*/bedrock:Get*; CreateGateway(roleArn=<that role>, protocolType='MCP', authorizerType='AWS_IAM'); CreateGatewayTarget with targetConfiguration={inference:{connector:{source:{connectorId:'bedrock-runtime'}}}} and credentialProviderConfigurations=[{credentialProviderType:'GATEWAY_IAM_ROLE'}]; wait for READY; send a SigV4-signed POST to <gatewayHost>/inference/model/amazon.nova-none-v9%3A0/invoke with a Converse-style body. Observe 400 ValidationException instead of 404 ResourceNotFoundException {"message": "Model 'amazon.nova-none-v9:0' not found on any target."}.

Cause 2: CreateGateway(name=<name>, roleArn=<assumable role>, protocolType='MCP', authorizerType='AWS_IAM') and read gatewayUrl. Observe the gateway id appears in the path (/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp) and not as the leading label of the host, and that the path is not /mcp.
