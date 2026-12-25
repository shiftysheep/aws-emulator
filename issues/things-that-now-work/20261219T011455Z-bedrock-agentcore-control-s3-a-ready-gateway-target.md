Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded
Issue-Key: bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded|run#26|AssertionError|assert tools == expected, f"tools/list advertised {tools!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.s3#AmazonS3
Issue-Commit: cc5d4f46ba22439b606391c5bfd2d0ab79c55121

# bedrock-agentcore-control__s3: a READY gateway target whose MCP OpenAPI schema is read from an S3 object advertises no tools on the gateway's MCP endpoint

> _Note: this issue was identified against the code base at commit `cc5d4f46ba22439b606391c5bfd2d0ab79c55121`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Cause 1 of 1: a gateway target whose MCP OpenAPI schema is named by an S3 URI is refused while the object is absent and accepted and settled READY once it exists, but the gateway's MCP endpoint then advertises NO tools for that target. Failing check id for this cause: bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol) models CreateGatewayTarget as POST /gateways/{gatewayIdentifier}/targets/ with success code 202, required input targetConfiguration (here mcp.openApiSchema.s3 {uri, bucketOwnerAccountId}) and credentialProviderConfigurations, answering gatewayArn/targetId/status (TargetStatus enum)/statusReasons/targetConfiguration; GetGatewayTarget (GET /gateways/{gatewayIdentifier}/targets/{targetId}/, 200) reads the same projection back. Errors modeled on CreateGatewayTarget are ValidationException (400), ResourceNotFoundException (404), AccessDeniedException (403), ConflictException (409), ServiceQuotaExceededException (402), ThrottlingException (429), InternalServerException (500). What the gateway serves on its MCP endpoint is not in the model, so it is recorded behavior only: once the target's status is READY, a SigV4-signed JSON-RPC `tools/list` (MCP-Protocol-Version 2025-03-26) on the gateway's own gatewayUrl answers HTTP 200 with one tool per operation of the referenced OpenAPI document, each named `<target name>___<operationId>`. For a document declaring operationIds listItems and getItem under a target named `catalog`, that result is exactly ['catalog___getItem', 'catalog___listItems'] (sorted).

Emulator: the control-plane legs behave — CreateGatewayTarget is refused with ValidationException while the schema object is absent, the identical call is accepted after the object is uploaded, and GetGatewayTarget reports status READY with the requested s3.uri echoed back — but the data plane serves nothing: `tools/list` on the gateway URL answers HTTP 200 whose result.tools is the EMPTY list. The replay fails with `AssertionError: tools/list advertised [], expected ['catalog___getItem', 'catalog___listItems']`. The S3-held OpenAPI document is never fetched or projected into tools, so a target can be READY while advertising no operations at all.

Why: a client relying on AWS's behavior discovers a gateway's capabilities exclusively through tools/list. Against the emulator it sees an empty tool set for a target the control plane reports as READY with no statusReasons, so it cannot invoke any operation of the schema it just registered and cannot distinguish 'the schema has no operations', 'synchronization has not finished' and 'the target is broken'. Every MCP agent built on an OpenAPI gateway target is silently tool-less.

Fix: the gateway MCP data-plane handler that builds the tools/list result from a READY target — it must read the object named by targetConfiguration.mcp.openApiSchema.s3.uri (under bucketOwnerAccountId), parse its paths/operationIds, and advertise one `<target name>___<operationId>` tool per operation; the target's READY status must not be reported before that projection exists.

Traces: bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded (the only failing check of this cause; open bedrock-agentcore-control issues such as 20261216T200854Z-bedrock-agentcore-bedrock-agentcore-cont-bedrock-agentcore-bedrock-agentcore-control-s3-5-net.md and 20261216T200854Z-bedrock-agentcore-stepfunctions-a-gateway-target-pinning-one.md concern other gateway causes and do not carry this check's replay key).

## Evidence
Expected (AWS, recorded): after CreateGatewayTarget with targetConfiguration.mcp.openApiSchema.s3.uri = s3://<bucket>/schemas/catalog.json is accepted and GetGatewayTarget reports status 'READY', a SigV4-signed POST of {"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}} to the gateway's gatewayUrl answers HTTP 200 and result.tools lists exactly the two tools derived from the document's operationIds: ['catalog___getItem', 'catalog___listItems'] (the `catalog` segment is the target name from the request and getItem/listItems are the operationIds of the uploaded OpenAPI document; the bucket, gateway id and target id are per-run values).

Actual (emulator): the same tools/list call answers HTTP 200 with result.tools == [] — `AssertionError: tools/list advertised [], expected ['catalog___getItem', 'catalog___listItems']` (check_bedrock_agentcore_control__s3_gateway_target_openapi_schema_from_s3_object_rejected_until_uploaded.py line 100). The preceding assertions all passed: the absent-object create was refused ValidationException, no target was left behind, the post-upload create was accepted, and GetGatewayTarget reported READY with the requested s3 uri.

## Steps to Reproduce
1. Boot the emulator from this checkout; create an S3 bucket and an IAM role the gateway can assume with read access to it.
2. CreateGateway(protocolType='MCP', authorizerType='AWS_IAM') and poll GetGateway until it is READY; note gatewayUrl.
3. CreateGatewayTarget(gatewayIdentifier=<id>, name='catalog', targetConfiguration={'mcp': {'openApiSchema': {'s3': {'uri': 's3://<bucket>/schemas/catalog.json', 'bucketOwnerAccountId': <account>}}}}, credentialProviderConfigurations=[{'credentialProviderType':'GATEWAY_IAM_ROLE', ...}]) BEFORE uploading the object — expect ValidationException 'The provided S3 URI s3://<bucket>/schemas/catalog.json does not exist' and no target.
4. PutObject that key with an OpenAPI 3.0.3 document declaring operationIds listItems (GET /items) and getItem (GET /items/{itemId}).
5. Repeat the identical CreateGatewayTarget; poll GetGatewayTarget until status is READY.
6. SigV4-sign (service bedrock-agentcore) and POST {"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}} to gatewayUrl with MCP-Protocol-Version 2025-03-26.
Expected: result.tools == ['catalog___getItem','catalog___listItems']. Observed: result.tools == [].
7. Re-replay bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded to confirm.
