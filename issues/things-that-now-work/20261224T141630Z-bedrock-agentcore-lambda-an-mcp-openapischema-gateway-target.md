Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role
Issue-Key: bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role|run#41|AssertionError|assert caller.startswith(prefix), (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: a797f995f9c4d913f538f9ccc38e91d51b428ad6

# bedrock-agentcore__lambda: an MCP openApiSchema gateway target configured with GATEWAY_IAM_ROLE is called with the CALLER's identity instead of a session of the gateway role (1 cause)

> _Note: this issue was identified against the code base at commit `a797f995f9c4d913f538f9ccc38e91d51b428ad6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
One root cause, grounded in one failing check of this service. The open issue 20261223T060241Z-bedrock-agentcore-lambda-4-net-new-gateway-interceptor.md describes the same credential-isolation defect as its Cause 4, but over an http.passthrough target, and it carries only that check's replay key (bedrock-agentcore__lambda.gateway-passthrough-targets-reach-each-iam-auth-function-url-signed-by-the-gateway-role); the check below — the MCP openApiSchema tool-call path — is not owned by it, so it is filed here and that issue is named for cross-reference rather than assumed to cover it.

Cause 1 of 1: a gateway target created with targetConfiguration.mcp.openApiSchema and credentialProviderConfigurations=[{credentialProviderType: 'GATEWAY_IAM_ROLE', credentialProvider.iamCredentialProvider.service='lambda'}] reaches its AWS_IAM-protected endpoint signed with the END CALLER's credentials instead of credentials obtained by assuming the gateway's own roleArn.
AWS: Smithy (com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl) — CredentialProviderConfiguration.credentialProviderType is required and documented "The type of credential provider. This field specifies which authentication method the gateway uses"; CredentialProviderType is an enum whose values include both GATEWAY_IAM_ROLE and, separately, CALLER_IAM_CREDENTIALS, so the two are distinct contracts and GATEWAY_IAM_ROLE must not present the caller's principal. Recorded behavior: a tools/call through the gateway's MCP endpoint reaches the function URL with SigV4 credentials of the gateway's roleArn, so the function URL's IAM authorizer reports requestContext.authorizer.iam.userArn as an assumed-role session of that role — arn:<partition>:sts::<account>:assumed-role/<gateway role name>/<session name>, where the partition comes from the role ARN, the account is the caller's own account and the role name is the roleArn the gateway was created with. The caller's own principal is never presented to the target.
Emulator: the function URL authenticates the end caller instead — the echoed iam.userArn is an IAM user ARN of the form arn:<partition>:iam::<account>:user/<caller> (recorded here as 'arn:aws:iam::000000000000:user/emulator'; the account and user name are per-run values, the diverging shape is `:iam::<account>:user/...` where AWS reports `:sts::<account>:assumed-role/<gateway role>/<session>`). Everything up to that point behaves: the gateway and target both settle READY with ids inside their modeled grammars, tools/list advertises <targetName>___echoCaller, the tool call answers isError false with one text block, and the function echoes back the sent note and the rawPath '/echo' — only the authenticated principal is wrong.
Why: the gateway's credential-isolation contract is inverted. A target whose resource policy, function-URL auth or authorizer trusts only the gateway role is reached by the caller's principal, so authorization outcomes in the emulator are the opposite of AWS's: calls AWS permits can be denied and calls AWS denies can succeed, and the caller's credentials are leaked to a downstream endpoint that AWS would never show them to. It also makes GATEWAY_IAM_ROLE and CALLER_IAM_CREDENTIALS indistinguishable, so a misconfigured gateway cannot be detected against the emulator.
Fix: the gateway target invocation path's credential provider — for credentialProviderType GATEWAY_IAM_ROLE, assume the gateway's roleArn and sign the outbound request to the target endpoint with that session, for the MCP openApiSchema target path as well as the http.passthrough one.
Traces: bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role.

## Evidence
Replay of bedrock-agentcore__lambda.gateway-openapi-target-signs-function-url-as-gateway-role:

  File "check_bedrock_agentcore__lambda_gateway_openapi_target_signs_function_url_as_gateway_role.py", line 405, in run
    assert caller.startswith(prefix), (
  AssertionError: the function URL authenticated caller 'arn:aws:iam::000000000000:user/emulator', expected a session of the gateway role (31-character name) in this account

The assertion is reached only after the whole flow succeeded: CreateGateway (protocolType MCP, authorizerType AWS_IAM, roleArn granting lambda:InvokeFunctionUrl/lambda:InvokeFunction on the function) returned a gatewayId inside ([0-9a-z]-?){1,100}-[0-9a-z]{10} and settled READY; CreateGatewayTarget with targetConfiguration.mcp.openApiSchema.inlinePayload and credentialProviderConfigurations=[{credentialProviderType:'GATEWAY_IAM_ROLE', credentialProvider:{iamCredentialProvider:{service:'lambda'}}}] returned a 10-character targetId and settled READY; tools/list advertised <targetName>___echoCaller; tools/call answered isError false with exactly one text block whose JSON echoed the sent note and path '/echo'.

Expected (AWS): answer['caller'] — the function URL's requestContext.authorizer.iam.userArn — starts with arn:<partition>:sts::<account>:assumed-role/<the gateway's role name>/, i.e. a session of the role the gateway was created with. Actual (emulator): an IAM user ARN of the end caller, 'arn:aws:iam::000000000000:user/emulator'. The account id, user name, role name, gateway/target ids and the note value are per-run values; the requirement is the principal CLASS — an sts assumed-role session of the gateway's roleArn, never the invoking caller's own principal.

## Steps to Reproduce
1. Create a Lambda function whose handler echoes ((event['requestContext'] or {})['authorizer'] or {})['iam']['userArn'] together with the request body and rawPath, and give it a function URL with AuthType AWS_IAM.
2. Create an IAM role trusted by bedrock-agentcore (condition aws:SourceAccount = the caller's account) with an inline policy allowing lambda:InvokeFunctionUrl and lambda:InvokeFunction on that function ARN.
3. CreateGateway(name=..., roleArn=<that role>, protocolType='MCP', authorizerType='AWS_IAM') and wait for status READY.
4. CreateGatewayTarget(gatewayIdentifier=<gw>, targetConfiguration={'mcp': {'openApiSchema': {'inlinePayload': <schema whose server is the function URL and whose POST /echo operationId is echoCaller>}}}, credentialProviderConfigurations=[{'credentialProviderType': 'GATEWAY_IAM_ROLE', 'credentialProvider': {'iamCredentialProvider': {'service': 'lambda'}}}]) and wait for status READY.
5. SigV4-sign an MCP tools/call to <gatewayUrl>/mcp for tool '<targetName>___echoCaller' with a note argument.
6. Read the 'caller' field the function echoed: AWS reports arn:aws:sts::<account>:assumed-role/<gateway role name>/<session>; the emulator reports the invoking caller's own IAM user ARN (arn:aws:iam::<account>:user/<caller>).
