Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected
Issue-Key: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected|run#39|AssertionError|assert detail == {"errorType": "UnknownError", "errorMessage": REASON, "statusCode": 400,
Issue-Finder-Service: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 9d25d24a3bf21a7ad72aaa7e730b9d1a7538d3c3

# Managed knowledge-base connector Retrieve refusal reports fully-qualified member paths instead of AWS's "rerankingConfiguration is required when rerankingModelType is CUSTOM."

> _Note: this issue was identified against the code base at commit `9d25d24a3bf21a7ad72aaa7e730b9d1a7538d3c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Retrieve

## Description
Cause 1 of 1: the per-call refusal text an AgentCore gateway's managed knowledge-base connector (connectorId bedrock-knowledge-bases) surfaces for a Retrieve tool pinned to CUSTOM reranking with no rerankingConfiguration is worded with fully-qualified member paths and no terminating period, where AWS words it with bare member names and a period. Failing check: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected.

AWS: Smithy (bedrock-agent-runtime) models Retrieve.retrievalConfiguration as KnowledgeBaseRetrievalConfiguration with member managedSearchConfiguration -> ManagedSearchConfiguration, whose members rerankingModelType (enum RerankingModelType, documented "Use CUSTOM to specify a model, MANAGED to use the service default, or NONE to disable reranking") and rerankingConfiguration (ManagedSearchRerankingConfiguration) are both optional at the wire level; the model states no error text for the CUSTOM-without-configuration combination, so this is recorded behavior only. The recording shows the combination is accepted by CreateGatewayTarget (the target settles READY) and refused by Retrieve at call time. The gateway renders that refusal as an MCP tool result with isError true whose single content text is `DependencyFailedException - ` followed by a JSON object exactly {"errorType": "UnknownError", "errorMessage": "rerankingConfiguration is required when rerankingModelType is CUSTOM.", "statusCode": 400, "service": "bedrock", "operation": "Retrieve"} and no retrievalResults. In that message every character is fixed text except the two member names, which are the leaf (unqualified) names of the members at fault — `rerankingConfiguration` and `rerankingModelType` — and the enum value `CUSTOM`, which is the rejected rerankingModelType value from the request; the sentence ends with a period.

Emulator: the envelope, errorType, statusCode, service and operation all match, but the errorMessage is "retrievalConfiguration.managedSearchConfiguration.rerankingConfiguration is required when retrievalConfiguration.managedSearchConfiguration.rerankingModelType is CUSTOM" — each member name is prefixed with its full request path (`retrievalConfiguration.managedSearchConfiguration.`) and the trailing period is missing. The check asserts the whole detail object and fails with: AssertionError: refusal detail: {'errorType': 'UnknownError', 'errorMessage': 'retrievalConfiguration.managedSearchConfiguration.rerankingConfiguration is required when retrievalConfiguration.managedSearchConfiguration.rerankingModelType is CUSTOM', 'statusCode': 400, 'service': 'bedrock', 'operation': 'Retrieve'}.

Why: the message is the only machine-readable description of the fault a gateway client receives — the tool error carries no structured field naming the offending member, so callers and agents parse or display this string. A client matching AWS's text, or an agent prompted to repair the tool configuration from it, sees a different sentence than production and either fails to match the condition or repairs a member path AWS never names. Error wording is part of the contract, so this diverges for every managed-KB connector call made with CUSTOM reranking and no configuration.

Fix: belongs in the bedrock-agent-runtime Retrieve request validation for ManagedSearchConfiguration — the rule that pairs rerankingModelType=CUSTOM with a required rerankingConfiguration should render leaf member names, not the fully-qualified request path, and terminate the sentence with a period. The gateway connector path that wraps the bedrock refusal into the DependencyFailedException tool result already matches and needs no change.

Traces: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected (the positive control with rerankingModelType NONE passes and returns {"retrievalResults": []}, so only the refusal wording diverges).

## Evidence
Expected (AWS, from the recording): tool result isError=true, single content text `DependencyFailedException - {"errorType": "UnknownError", "errorMessage": "rerankingConfiguration is required when rerankingModelType is CUSTOM.", "statusCode": 400, "service": "bedrock", "operation": "Retrieve"}`.
Actual (emulator): same envelope and same errorType/statusCode/service/operation, but errorMessage = "retrievalConfiguration.managedSearchConfiguration.rerankingConfiguration is required when retrievalConfiguration.managedSearchConfiguration.rerankingModelType is CUSTOM" (member names fully qualified, no trailing period).
Assertion: check_bedrock_agent__bedrock_agentcore_kb_connector_custom_reranking_without_configuration_rejected.py line 255 — `assert detail == {"errorType": "UnknownError", "errorMessage": REASON, "statusCode": 400, "service": "bedrock", "operation": "Retrieve"}` with REASON = "rerankingConfiguration is required when rerankingModelType is CUSTOM."

## Steps to Reproduce
1. Create an IAM role assumable by bedrock.amazonaws.com and a MANAGED knowledge base (knowledgeBaseConfiguration {type: MANAGED, managedKnowledgeBaseConfiguration: {embeddingModelType: MANAGED}}); wait for ACTIVE.
2. Create an IAM role assumable by bedrock-agentcore.amazonaws.com allowing bedrock:GetKnowledgeBase and bedrock:Retrieve on that knowledge base, then CreateGateway (protocolType MCP, authorizerType AWS_IAM) and wait for READY.
3. CreateGatewayTarget with targetConfiguration.mcp.connector.source.connectorId = "bedrock-knowledge-bases" and one configuration {name: "Retrieve", parameterValues: {knowledgeBaseId: <kb>, retrievalConfiguration: {managedSearchConfiguration: {rerankingModelType: "CUSTOM"}}}}; wait for READY (the incomplete setting is accepted here).
4. SigV4-sign (service bedrock-agentcore) an MCP JSON-RPC POST to the gateway's /mcp endpoint calling tools/call with name "<target>___Retrieve" and arguments {"retrievalQuery": {"text": "office hours"}}.
5. Read result.content[0].text: it is `DependencyFailedException - <json>`; the json's errorMessage carries fully-qualified member paths and no trailing period instead of "rerankingConfiguration is required when rerankingModelType is CUSTOM."
