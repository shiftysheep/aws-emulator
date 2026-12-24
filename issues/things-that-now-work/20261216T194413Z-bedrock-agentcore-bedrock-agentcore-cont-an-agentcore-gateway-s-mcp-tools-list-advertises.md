Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__bedrock-runtime__iam.gateway-tool-name-over-tool-spec-limit-refused-by-converse
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__bedrock-runtime__iam.gateway-tool-name-over-tool-spec-limit-refused-by-converse|run#19|AssertionError|assert sorted(advertised) == sorted([short_tool, long_tool]), (
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.bedrockruntime#AmazonBedrockFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# An AgentCore gateway's MCP tools/list advertises no tools at all, although both OpenAPI gateway targets settle READY

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
One net-new root cause.

Cause 1 of 1: a READY MCP gateway whose targets carry an inline OpenAPI schema advertises an empty tool list over MCP tools/list, so no target's operations are ever translated into tool descriptors.

AWS: the AgentCore gateway model exposes CreateGatewayTarget with targetConfiguration.mcp.openApiSchema.inlinePayload and a per-target status that settles READY; the Smithy model does not describe the MCP wire surface itself, so recorded behavior only: once both targets are READY, a signed MCP tools/list on the gateway's gatewayUrl advertises one tool per target operation, named '<target>___<operationId>' — here 'visits___logVisit' and 'visit-ledger-rrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrr___logVisit' — each advertising exactly the operation's schema properties ('visitor_note'). The fixed part of the name is the '___' separator; the variable parts are the target name and the OpenAPI operationId. Converse then accepts the short-named tool spec and refuses the over-64-character one with HTTP 400 ValidationException '1 validation error detected: Value '<tool name>' at 'toolConfig.tools.1.member.toolSpec.name' failed to satisfy constraint: Member must have length less than or equal to 64' (bedrock-runtime Smithy: ToolSpecification.name is ToolName with @length min 1 max 64 and pattern ^[a-zA-Z0-9_-]+$) — fixed text apart from the rejected name and the member path, both taken from the request.

Emulator: after CreateGateway settles READY and both CreateGatewayTarget calls settle READY, tools/list on the published gatewayUrl advertises [] — an empty list. Nothing downstream can run: the Converse control turn and the tool-name-length refusal are unreachable.

Why: a client that builds its Converse toolConfig from the gateway's advertised tools gets no tools and silently sends a toolless request; the gateway looks healthy (READY targets, a published URL) while being functionally empty, and the tool-name length limit that AWS enforces at the gateway/Converse boundary is never exercised.

Fix: the AgentCore gateway's MCP front end (the tools/list handler) together with the CreateGatewayTarget state that should materialize an OpenAPI inlinePayload into per-operation tool descriptors; a target that reports READY must have its operations advertised, named '<target>___<operationId>' with the operation's schema properties. Related open issues 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md and 20261025T022656Z-bedrock-agentcore-lambda-s3-an-agentcore-gateway-mcp.md touch the gateway tool surface but do not cover this empty-tools/list case for IAM-authorized OpenAPI targets.

Traces: bedrock-agentcore__bedrock-agentcore-control__bedrock-runtime__iam.gateway-tool-name-over-tool-spec-limit-refused-by-converse.

## Evidence
Check bedrock-agentcore__bedrock-agentcore-control__bedrock-runtime__iam.gateway-tool-name-over-tool-spec-limit-refused-by-converse, assertion at line 223:
AssertionError: tools/list advertised [], expected ['visit-ledger-rrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrr___logVisit', 'visits___logVisit']
Both CreateGatewayTarget calls had already been asserted READY and the gateway itself asserted READY, so the empty list is not a settling artifact. The specific target names and the generated gateway id are per-run values; the requirement is that each READY OpenAPI target's operations appear as '<target>___<operationId>'.

## Steps to Reproduce
1. Create an IAM role trusted by bedrock-agentcore.amazonaws.com.
2. bedrock-agentcore-control CreateGateway with authorizerType='AWS_IAM', protocolType='MCP'; poll GetGateway until status READY.
3. CreateGatewayTarget twice on that gateway, each with targetConfiguration={'mcp': {'openApiSchema': {'inlinePayload': <an OpenAPI document declaring operationId logVisit with a visitor_note property>}}} and a GATEWAY_IAM_ROLE credential provider — one target named 'visits', one named 'visit-ledger-' + 'r'*47; poll GetGatewayTarget until each is READY.
4. Issue a SigV4-signed MCP tools/list to the gateway's gatewayUrl.
5. Observe the emulator advertises an empty tool list; AWS advertises 'visits___logVisit' and 'visit-ledger-…___logVisit', each with properties ['visitor_note'].
