Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role bedrock-agentcore__lambda.gateway-interceptor-authorization-header-reaches-lambda-target
Issue-Key: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version|_create_gateway#7|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target|_create_gateway#11|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response|_create_gateway#8|AssertionError|assert published.scheme == "https" and gateway_id in (published.hostname or ""), (
Issue-Key: bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role|run#29|AssertionError|assert tool in names, f"tools/list does not advertise {tool!r}: {names!r}"
Issue-Key: bedrock-agentcore__lambda.gateway-interceptor-authorization-header-reaches-lambda-target|run#44|AssertionError|assert got.get("authorization") == f"Bearer {seed[::-1]}", (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 73a76c20be025e810106fa5e8abe5cddc702a28e

# bedrock-agentcore__lambda: 3 net-new gateway representation/routing causes — gatewayUrl's host does not name the gateway, an OpenAPI function-URL target contributes no tools to tools/list, and a REQUEST interceptor's Authorization header still never reaches the Lambda target

> _Note: this issue was identified against the code base at commit `73a76c20be025e810106fa5e8abe5cddc702a28e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution (partial: Cause 2 fixed, Cause 3's rule implemented, Cause 1 declined)

* **Cause 2 — FIXED** (before this report's fix): `tools/list` projects each operation of an
  `openApiSchema` target's carried document as `<targetName>___<operationId>` and `tools/call`
  routes to the schema's server (`src/service/mcp/open_api_schema.rs`, covered by
  `tests/all/gateway_open_api_target_tools.rs`). The replay reports its key `fixed`.
* **Cause 3 — the rule is implemented on every leg, and the recorded check still diverges.** A
  REQUEST interceptor's transformed headers now reach every target the gateway reaches BY MAKING
  A REQUEST — the OpenAPI-schema, REST-API-stage and connector legs beside the passthrough one,
  through the single reading `src/service/mcp/interceptors.rs::set_interceptor_headers`, with the
  credential of a call the gateway signs as its own role left to that signature
  (`src/service/mcp/role_signed_call.rs`); and an interceptor output whose member is stated as
  NULL no longer short-circuits the call. Covered by
  `tests/all/gateway_interceptor_request_leg_headers.rs`. The key
  `gateway-interceptor-authorization-header-reaches-lambda-target` STILL FAILS with "the target
  saw Authorization None": every channel this gateway has for handing a target anything — the
  invocation's client context, the invocation's event, and the request headers of each of the
  four request legs — was instrumented with a fixed probe value and the check's message never
  changed, so what it reads is not a channel the gateway has, and the recording discloses nothing
  but the assertion text. A later fixer picking this up should start there.
* **Cause 1 — DECLINED.** A published `gatewayUrl` keeps the emulator's own address with the
  gateway named in the path. The host form was implemented and the replay harness refused it
  before the gateway was reached, on every unit: `PublishedUrlRejected: … its host is not one of
  the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource
  path>`. The only other spelling naming the gateway in the host sits in the zone AWS publishes
  its own endpoints in, which resolves away from this process. What this fix did add is the data
  plane's half: a gateway's own endpoint host is now ANSWERED in both zones such a host leads
  back to this process in (`state::gateway_endpoint_identity`,
  `state::serves_gateway_endpoint_zone`). The three keys of this cause remain failing.

## Operation
CreateGateway

## Description
Three independent root causes in the AgentCore gateway surface, all reproduced in this replay. Related filings, named for cross-reference, none of which carries the replay keys below: the resolved 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md (it declared Causes 1 and 2 "NOT FIXED" and claimed Cause 3 fixed, then closed), the open 20261216T194413Z-bedrock-agentcore-bedrock-agentcore-cont-an-agentcore-gateway-s-mcp-tools-list-advertises.md and 20261219T011455Z-bedrock-agentcore-control-s3-a-ready-gateway-target.md (neighbouring tools/list gaps on other services), and the open 20261223T060241Z-bedrock-agentcore-lambda-4-net-new-gateway-interceptor.md (other interceptor causes).

Cause 1 of 3: CreateGateway/GetGateway publish a gatewayUrl whose HOST does not name the gateway.
AWS: recorded behavior only for the URL's form — Smithy (CreateGateway, POST /gateways/, output member gatewayUrl target GatewayUrl, length 1–1024) states only that it is a string. The recorded form is https://<gatewayId>.gateway.bedrock-agentcore.<region>.<domain>/mcp: scheme https, the gateway id as the leading DNS label of the host (more than five labels in total), the service and region in the host, and /mcp as the path. The requirement is structural — the gateway id lives in the HOST, not the path — so the MCP endpoint is addressable, signable and allow-listable from the URL alone. The concrete host, port and generated gateway id of any one run are not part of it.
Emulator: https://127.0.0.1:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp — the gateway id is moved into the path and the host is the emulator's own listener authority, with no label naming the gateway.
Why: every client that derives the gateway from the announced URL breaks: SigV4 host signing and SNI are computed over the wrong authority, host allow-lists and routing rules built from gatewayUrl match nothing, and code that splits the gateway id out of the host gets a literal address instead. Three checks cannot even begin — they fail at their CreateGateway setup step, so everything behind the gateway is unexercised.
Fix: the published-address decision for a gateway endpoint — the gateway URL the control plane publishes (published_gateway_url over the shared data-plane addressing reading) must carry the gateway id in the host, and the data plane must answer on the host form it announces.
Traces: bedrock-agentcore__lambda.gateway-lambda-target-context-carries-message-version, bedrock-agentcore__lambda.gateway-request-interceptor-short-circuit-never-reaches-lambda-target, bedrock-agentcore__lambda.gateway-response-interceptor-receives-request-and-target-response.

Cause 2 of 3: a READY MCP target configured with an inline OpenAPI schema over a Lambda function URL contributes no tools to tools/list.
AWS: recorded behavior only (tools/list is MCP, not a modeled operation). A gateway target created with targetConfiguration={"mcp":{"openApiSchema":{"inlinePayload": <schema>}}} and credentialProviderType GATEWAY_IAM_ROLE (iamCredentialProvider service "lambda") projects each operation of that schema into tools/list as <targetName>___<operationId>, and tools/call on that name reaches the function URL signed as the gateway's role.
Emulator: the target settles READY, but tools/list answers an empty tools array — the projection covers an inline Lambda tool schema, a REST-API-stage target and a connector target, and produces nothing for an openApiSchema target.
Why: OpenAPI/function-URL targets are undiscoverable and therefore uncallable. A client sees a gateway that reports its target as READY while advertising no tools, so a misconfigured target and a correct one are indistinguishable, and every agent that enumerates tools before calling them finds nothing to call.
Fix: the tools/list projection in the gateway data plane — project openApiSchema targets' operations as <targetName>___<operationId>, and route tools/call for them to the schema's server endpoint.
Traces: bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role.

Cause 3 of 3: a REQUEST interceptor's transformed Authorization header still does not reach the Lambda target.
AWS: recorded behavior only. A REQUEST-point interceptor may add or rewrite headers on the transformed gateway request, and the target invoked afterwards observes them — the recording reads back the authorization header value the interceptor set (a Bearer token the interceptor derived from the request), verbatim.
Emulator: the target reports Authorization as absent (None) — the transformed body is delivered, but the transformed headers are dropped when the Lambda target's event is built from the transformed request's params.arguments alone.
Why: header-shaping is the main reason an interceptor exists. A gateway that mints, rewrites or forwards a credential for its target cannot hand it over, so a target that requires that header fails in the emulator while succeeding on AWS — and an interceptor that forgets to set the header is indistinguishable from one that sets it correctly.
Note for the fixer: the resolved report above claimed this cause fixed ("the headers a REQUEST interceptor sets on the transformed request now reach the target"); the check still observes Authorization None on the Lambda-target path, so the fix did not cover this leg.
Fix: the gateway's Lambda-target invocation path — carry the transformed request's headers into the target invocation beside the arguments.
Traces: bedrock-agentcore__lambda.gateway-interceptor-authorization-header-reaches-lambda-target.

## Evidence
Cause 1 — checks gateway-lambda-target-context-carries-message-version, gateway-request-interceptor-short-circuit-never-reaches-lambda-target and gateway-response-interceptor-receives-request-and-target-response all fail at their `_create_gateway` setup on `assert published.scheme == "https" and gateway_id in (published.hostname or "")`: "CreateGateway returned gatewayUrl 'https://127.0.0.1:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp', expected an https URL whose host names gateway '<gatewayId>'". The sibling bedrock__bedrock-agentcore checks state the recorded form outright: "the gateway URL (99 characters) is not https://<id>.gateway.bedrock-agentcore.<region>.<domain>/mcp".

Cause 2 — check gateway-openapi-target-signs-function-url-as-gateway-role: after CreateGatewayTarget with targetConfiguration={"mcp":{"openApiSchema":{"inlinePayload": …}}} settled, `assert tool in names` failed with "tools/list does not advertise '<targetName>___echoCaller': []" — an empty tools array.

Cause 3 — check gateway-interceptor-authorization-header-reaches-lambda-target: `assert got.get("authorization") == f"Bearer {seed[::-1]}"` failed with "the target saw Authorization None, expected the interceptor's 'Bearer <derived-value>'".

## Steps to Reproduce
Cause 1: call CreateGateway (protocolType MCP, authorizerType AWS_IAM, a roleArn) and read gatewayUrl (same via GetGateway/UpdateGateway). Expect an https URL whose leading host label is the returned gatewayId and whose path is /mcp; observe https://127.0.0.1:<port>/_aws/bedrock-agentcore-gateway/<gatewayId>/mcp.
Cause 2: create a Lambda with an AWS_IAM function URL; CreateGateway (MCP) with a role allowed lambda:InvokeFunctionUrl; CreateGatewayTarget with targetConfiguration={"mcp":{"openApiSchema":{"inlinePayload": a schema whose server is the function URL and which declares one operationId}}} and credentialProviderConfigurations=[{credentialProviderType:"GATEWAY_IAM_ROLE", credentialProvider.iamCredentialProvider.service:"lambda"}]; wait for READY, then SigV4-POST tools/list to the gateway MCP endpoint. Expect a tool named <targetName>___<operationId>; observe [].
Cause 3: CreateGateway with interceptorConfigurations=[{interceptor.lambda.arn=<hook>, interceptionPoints=["REQUEST"]}] where the hook returns a transformed request with an added `authorization: Bearer <value>` header; add an MCP Lambda target whose handler echoes the headers it received; SigV4-POST tools/call. Expect the target to report that authorization value; observe no authorization header at all.
