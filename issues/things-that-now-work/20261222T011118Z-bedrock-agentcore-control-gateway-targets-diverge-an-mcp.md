Issue-Source: trace-sweep-divergence
Issue-Trace: gateway-mcp-server-target-synchronize
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gateway-mcp-server-target-synchronize bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetGatewayTarget|2xx->2xx|$.status
Issue-Key: bedrock-agentcore-control|CreateGatewayTarget|2xx->2xx|$.targetConfiguration.http.passthrough.endpoint
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: fdf4de3321da7d6d8c9a7b64bf09c14530ff8069

# bedrock-agentcore-control gateway targets diverge: an MCP server target settles FAILED instead of READY, and a passthrough endpoint names an unserved host (2 causes)

> _Note: this issue was identified against the code base at commit `fdf4de3321da7d6d8c9a7b64bf09c14530ff8069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGatewayTarget

## Description
Two net-new divergences in how this crate settles and represents a gateway target. Both are filed together because both belong to the gateway-target create/read path of the same service.

Cause 1 of 2: a gateway target configured as an MCP server never reaches READY — it settles FAILED (fixture gateway-mcp-server-target-synchronize, step task#10; the same cluster also covers step task#13).
AWS: Smithy: GetGatewayTarget output member status -> TargetStatus, @required, enum values CREATING, UPDATING, UPDATE_UNSUCCESSFUL, DELETING, READY, FAILED, SYNCHRONIZING, SYNCHRONIZE_UNSUCCESSFUL, CREATE_PENDING_AUTH, UPDATE_PENDING_AUTH, SYNCHRONIZE_PENDING_AUTH; CreateGatewayTarget is @http 202 and the target settles asynchronously, so a reader polls GetGatewayTarget until a terminal status. McpServerTargetConfiguration.endpoint is @required @pattern ^https://.* and, with no mcpToolSchema, the target performs dynamic tool discovery/synchronization against that endpoint. Recorded behavior: the target settles READY, and a later read after a synchronize still reports READY; statusReasons is absent.
Emulator: GetGatewayTarget answers 200 with status FAILED, both on the first terminal read and after the synchronize, and the replay's poll aborts because FAILED is a fail_on state.
Why: a client that creates an MCP server target and waits for it to become usable never gets a usable target — every wait either errors out on the terminal FAILED or loops to its timeout, so nothing downstream of the target (tool discovery, tools/list, any tools/call routed through it) can be exercised at all. A FAILED terminal status is also not recoverable by retrying the poll, so the whole MCP-server-target flow is dead rather than slow.
Fix: the gateway-target settle/synchronize logic for MCP server targets (the state transition that drives TargetStatus from CREATING/SYNCHRONIZING to a terminal value, and whatever discovery step it gates on) — an MCP server target whose configuration the service accepted at 202 must settle READY, and status must return to READY after a synchronize rather than to FAILED. If a reason is recorded it belongs in statusReasons, but AWS records none here.
Related but NOT covering this: open issues 20261216T194413Z-bedrock-agentcore-bedrock-agentcore-cont-an-agentcore-gateway-s-mcp-tools-list-advertises.md and 20261219T011455Z-bedrock-agentcore-control-s3-a-ready-gateway-target.md both concern tools/list being empty on targets that DO settle READY; neither covers a target that never reaches READY, and neither carries this step's replay key.

Cause 2 of 2: CreateGatewayTarget publishes an HTTP-passthrough endpoint naming a host the emulator does not serve (fixture bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete, step setup#9).
AWS: recorded behavior only for the endpoint's host form — Smithy models targetConfiguration.http.passthrough.endpoint only as an https URL. On AWS, the Lambda function URL the scenario configures as the passthrough endpoint is a served https host, so the gateway target's echoed endpoint points at something reachable; the 202 and the rest of the CreateGatewayTarget response matched.
Emulator: the 202 response echoes the endpoint as an https URL on a <url-id>.lambda-url.<region>.localhost:<port> authority, which the emulator does not answer on — the replay classifies the endpoint key host_not_own, i.e. the emulator announced an address other than the one it is reached on.
Why: a client that reads the created target and then drives traffic to the published passthrough endpoint resolves/dials a host nothing serves, so the target is unusable as published even though its creation succeeded. The endpoint is the only contact information the response gives for the target's backend.
Fix: the component that mints/echoes the passthrough endpoint — it must publish an authority the emulator actually serves (consistently with however the Lambda function URL is published). Note the upstream value comes from the Lambda function-url publication already tracked by open issue 20261209T162038Z-lambda-function-urls-are-published-as-a-path.md (and the client-side symptom in 20261221T200409Z-apigateway-lambda-the-published-lambda-functionurl-names-an.md); those are lambda-service issues and neither carries this bedrock-agentcore-control step's replay key, so this cause is filed here and should be fixed/verified together with them.

No host, port, generated id or timestamp from the recordings above is a requirement; the requirements are the terminal status value (READY) and that the published endpoint authority is one the emulator serves.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator; both clusters verdict=mismatch with empty stub_path and empty owned_by (net-new):

Cause 1 — fixture gateway-mcp-server-target-synchronize, step task#10 (cluster also covers gateway-mcp-server-target-synchronize#task#13), operation GetGatewayTarget, expected_status 200 / actual_status 200:
  $.status: value_mismatch (expected 'READY', got 'FAILED')
  $.status: poll: 'FAILED' is in fail_on after 2 attempt(s) (expected 'READY', got 'FAILED')

Cause 2 — fixture bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete, step setup#9, operation CreateGatewayTarget, expected_status 202 / actual_status 202:
  $.targetConfiguration.http.passthrough.endpoint: host_not_own — the published endpoint is an https URL on a '<url-id>.lambda-url.<region>.localhost:<port>' authority, which is not an address the emulator answers on. (The same run's lambda CreateFunctionUrlConfig cluster, fixture bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete#setup#5, is flagged host_not_own for the identical authority and is already owned by 20261209T162038Z-lambda-function-urls-are-published-as-a-path.md; this bedrock-agentcore-control cluster is not owned by any open issue.)

Model grounding (smithy_query on com-amazonaws-bedrockagentcorecontrol): GetGatewayTarget.status -> TargetStatus @required with READY and FAILED among its values; CreateGatewayTarget @http POST /gateways/{gatewayIdentifier}/targets/ code 202; McpServerTargetConfiguration.endpoint @required @pattern ^https://.*, mcpToolSchema absent => dynamic tool discovery/synchronization.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture gateway-mcp-server-target-synchronize. At step task#10, create an MCP server gateway target (McpServerTargetConfiguration with an https endpoint and no mcpToolSchema) and poll GET /gateways/{gatewayIdentifier}/targets/{targetId}/ until terminal; the emulator answers 200 with status FAILED instead of READY. Step task#13 repeats the read after the synchronize and is also FAILED.
3. Cause 2: replay fixture bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete. At setup#9, POST /gateways/{gatewayIdentifier}/targets/ with an http passthrough targetConfiguration whose endpoint is the Lambda function URL minted at setup#5, and read $.targetConfiguration.http.passthrough.endpoint in the 202 body; it names a <url-id>.lambda-url.<region>.localhost:<port> authority the emulator does not serve. Attempt a request to that authority to confirm nothing answers.
4. Re-replay both fixtures/steps (gateway-mcp-server-target-synchronize#task#10 and bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete#setup#9) to confirm a fix.
