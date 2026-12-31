Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock
Issue-Key: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock|_usage#20|AssertionError|assert answer["stopReason"] == "max_tokens", (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 13ff10aa4b0ef200ee0ba3fded07dcf35e4df0e6

# bedrock__bedrock-agentcore: a target-qualified gateway inference InvokeModel ignores inferenceConfig.maxTokens — the capped turn answers stopReason 'end_turn' instead of 'max_tokens'

> _Note: this issue was identified against the code base at commit `13ff10aa4b0ef200ee0ba3fded07dcf35e4df0e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeModel

## Description
One root cause, grounded in the single failing check listed under the suite's `### bedrock__bedrock-agentcore` heading that is marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: an InvokeModel sent through a gateway's inference path by its TARGET-QUALIFIED model id (`<targetName>/<modelId>`) does not apply the request's `inferenceConfig.maxTokens`, so a generation that exceeds the cap is reported as a complete turn. Failing check: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock.

AWS: the gateway inference data plane is served over the gateway's own published endpoint rather than through a modeled AgentCore operation, so for the route itself this is recorded behavior only; the envelope it carries is the Bedrock Runtime one. Smithy (services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json): StopReason is an enum whose values include `end_turn`, `max_tokens` and `stop_sequence`, and TokenUsage.outputTokens (required, @range min 0) is documented 'The number of tokens that the model generated for the request.' The rule the recording shows is that a POST to /inference/model/<url-encoded id>/invoke with `inferenceConfig.maxTokens = N` on a prompt whose answer is longer than N tokens answers HTTP 200 with `stopReason = "max_tokens"` and `usage.outputTokens = N`, and that the plain model id and the `<targetName>/<modelId>` form name ONE model and must therefore behave identically (the same check also requires the two ids to count the same `usage.inputTokens` for one prompt, and a longer prompt to count more input tokens than a shorter one — assertions the check never reaches).

Emulator: the SAME check's earlier call, the plain model id `amazon.nova-lite-v1:0` with maxTokens=5 on the same prompt, does honour the cap (it passes, returning stopReason 'max_tokens' with outputTokens equal to the cap). The immediately following call, the target-qualified id `<targetName>/amazon.nova-lite-v1:0` with maxTokens=9 on the same prompt, answers 200 with `stopReason = "end_turn"`. So the cap is applied on one id form of one model and not on the other: the qualified-id route either drops `inferenceConfig.maxTokens` when it rewrites the request for the bedrock-runtime connector, or computes stopReason before the cap is applied, and the turn is presented as a naturally completed generation.

Why: a client caps output to bound cost and latency and then continues generation when it sees `stopReason = max_tokens`; with 'end_turn' it treats the truncated answer as the model's final, complete reply and never continues, and the usage it bills/accounts from `outputTokens` does not reflect the cap it asked for. Because the divergence depends on WHICH id form was used, a client that lists models from the gateway (which returns only target-qualified ids) and invokes exactly what it listed gets the wrong behaviour, while a client hard-coding the bare id gets the right one.

Fix: the gateway inference-path invoke handler in the bedrock-agentcore gateway data plane — specifically the request rewriting that resolves a `<targetName>/<modelId>` id onto the bedrock-runtime connector; `inferenceConfig` (at minimum `maxTokens`) must be carried through unchanged, and the stopReason/usage the response reports must be the capped turn's (`max_tokens` with `outputTokens` equal to the cap) for both id forms. Related but NOT covering this: open issue 20261230T073923Z-bedrock-bedrock-agentcore-2-net-new-causes-a.md covers the unserved-model refusal and the gatewayUrl shape on this same surface, and 20261028T194707Z-bedrock-runtime-generation-stage-serves-a-constant-emulator.md covers the CONTENT of generated text; neither describes maxTokens being dropped on the qualified route, and that issue's own trace list does not carry this check's key.

Traces: bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock.

## Evidence
Check bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock, [mismatch]:
  File "check_bedrock__bedrock_agentcore_gateway_inference_target_routes_invoke_model_to_bedrock.py", line 65, in run
    qualified = _usage(ctx, base, creds, f"{target}/{_MODEL}", _SHORT, 9)
  File "...", line 86, in _usage
    assert answer["stopReason"] == "max_tokens"
  AssertionError: a 9-token cap on a long answer stopped as 'end_turn', expected 'max_tokens'

Expected (AWS): POST /inference/model/<urlencoded <targetName>/amazon.nova-lite-v1:0>/invoke with body {"messages":[{"role":"user","content":[{"text":"Count from one to fifty in English words."}]}],"inferenceConfig":{"maxTokens":9}} -> 200, output.message.role 'assistant' with text content, stopReason 'max_tokens', usage.outputTokens 9.
Actual (emulator): 200 with an assistant text reply but stopReason 'end_turn' (so usage.outputTokens is not the cap either).
Control inside the same check that PASSES: the identical prompt sent by the plain id 'amazon.nova-lite-v1:0' with maxTokens=5 returns stopReason 'max_tokens' with outputTokens 5 — the cap works on the unqualified id and not on the target-qualified one. The target name, the account, the host and the port are per-run values; the divergence is the id form, not those values.
Model evidence: StopReason enum = [end_turn, tool_use, max_tokens, stop_sequence, guardrail_intervened, content_filtered, malformed_model_output, malformed_tool_use, model_context_window_exceeded]; TokenUsage.outputTokens required.

## Steps to Reproduce
1. git_clone the repo and let the behavioral suite build and boot the emulator.
2. Create an IAM role trusted by bedrock-agentcore.amazonaws.com (and by the account root, so the trust can be observed taking effect) with an inline policy allowing bedrock:List*/bedrock:Get* on * plus bedrock:InvokeModel on the modelArn of amazon.nova-lite-v1:0.
3. CreateGateway(name=<name>, roleArn=<that role>, protocolType='MCP', authorizerType='AWS_IAM'); wait for status READY.
4. CreateGatewayTarget(gatewayIdentifier=<id>, name=<target>, targetConfiguration={"inference":{"connector":{"source":{"connectorId":"bedrock-runtime"}}}}, credentialProviderConfigurations=[{"credentialProviderType":"GATEWAY_IAM_ROLE"}]); wait for status READY.
5. SigV4-sign (service 'bedrock-agentcore') a POST to <gatewayHost>/inference/model/amazon.nova-lite-v1%3A0/invoke with body {"messages":[{"role":"user","content":[{"text":"Count from one to fifty in English words."}]}],"inferenceConfig":{"maxTokens":5}}. Observe stopReason 'max_tokens' and usage.outputTokens 5 (correct).
6. Repeat step 5 against /inference/model/<urlencoded "<target>/amazon.nova-lite-v1:0">/invoke with "maxTokens": 9. Observe stopReason 'end_turn' instead of 'max_tokens', and usage.outputTokens not equal to 9.
7. Re-replay bedrock__bedrock-agentcore.gateway-inference-target-routes-invoke-model-to-bedrock to confirm the fix.
