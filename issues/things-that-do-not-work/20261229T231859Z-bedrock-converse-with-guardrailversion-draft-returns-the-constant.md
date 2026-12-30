Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.bedrock-converse-with-a-nonexistent-guardrail-version-rejected
Issue-Key: bedrock.bedrock-converse-with-a-nonexistent-guardrail-version-rejected|run#19|AssertionError|assert draft["stopReason"] == "end_turn", (
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 6ec1081d165feb0d38189c2fb3299e72ccdd15bd

# bedrock: Converse with guardrailVersion='DRAFT' returns the constant emulator notice with stopReason 'max_tokens', so the guardrail version-resolution scoping control cannot pass

> _Note: this issue was identified against the code base at commit `6ec1081d165feb0d38189c2fb3299e72ccdd15bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Cause 1 of 1: a Converse call whose guardrailConfig names an EXISTING guardrail at guardrailVersion='DRAFT' is accepted (correctly) but answered with the constant emulator notice, truncated at inferenceConfig.maxTokens, so stopReason is 'max_tokens' instead of 'end_turn'.
AWS: Smithy models ConverseResponse.stopReason as the required StopReason enum (end_turn, tool_use, max_tokens, stop_sequence, guardrail_intervened, content_filtered, malformed_model_output, malformed_tool_use, model_context_window_exceeded) and InferenceConfiguration.maxTokens as @range(min:1) — the ceiling on the generated response. guardrailVersion='DRAFT' resolves to the guardrail's working draft, so AWS runs inference normally and, for the prompt 'Name one primary colour. Answer in one word.' at maxTokens=20, returns the one-word answer with stopReason 'end_turn' and usage.outputTokens > 0. The refusal leg of this same check already behaves correctly here: a guardrailConfig naming a nonexistent version 99 is refused 400 ValidationException with 'The guardrail identifier or version provided in the request does not exist.' (fixed sentence, no variable parts), and the refusal leaves the guardrail and its published version untouched.
Emulator: the DRAFT call returns stopReason 'max_tokens' with the text 'No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for this request. The request carried ...' — the same constant notice served for every prompt (only the model id and message count come from the request). Because the notice exceeds maxTokens=20 it is cut off and reported as hitting the token ceiling.
Why: a caller cannot tell an accepted DRAFT-version guardrail inference from one that was truncated at its token budget, and gets no model answer at all — so the whole 'the refusal was about version existence, not about the shape of the version field' contract is unobservable, and the published-version positive control behind it is ungraded here (it asserts real generated text and usage.outputTokens > 0).
Fix: the bedrock-runtime generation stage reached by Converse when guardrailConfig is present — the component that produces the assistant content and derives stopReason/usage; stopReason must follow from the generated text against the request's maxTokens, not from truncating a fixed string. Related open issues that do NOT carry this check's replay key: 20261111T152000Z-bedrock-converse-serves-one-constant-notice-string-for-every-prompt.md and 20261028T194707Z-bedrock-runtime-generation-stage-serves-a-constant-emulator.md.
Traces: bedrock.bedrock-converse-with-a-nonexistent-guardrail-version-rejected.

## Evidence
bedrock.bedrock-converse-with-a-nonexistent-guardrail-version-rejected, at `assert draft["stopReason"] == "end_turn"`:
AssertionError: guardrailVersion='DRAFT' is accepted for inference on real AWS; got 'max_tokens' text='No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for'
Expected (AWS): stopReason 'end_turn' and a one-word colour answer, usage.outputTokens > 0.
Actual (emulator): stopReason 'max_tokens' and the constant notice string.
The preceding legs of the same check PASSED — the nonexistent version 99 was refused with ValidationException and the exact message 'The guardrail identifier or version provided in the request does not exist.', and no version 99 was created — so the only divergence is the accepted DRAFT inference's answer and stopReason.

## Steps to Reproduce
1. CreateGuardrail with a topicPolicyConfig DENY topic, blockedInputMessaging/blockedOutputsMessaging set; poll GetGuardrail until status READY.
2. CreateGuardrailVersion on it; poll that version to READY.
3. Call Converse on amazon.nova-lite-v1:0 with guardrailConfig={guardrailIdentifier:<id>, guardrailVersion:'DRAFT'}, messages=[{role:user,content:[{text:'Name one primary colour. Answer in one word.'}]}], inferenceConfig={maxTokens:20,temperature:0.0}.
4. Observe stopReason 'max_tokens' and the constant emulator-notice text, instead of stopReason 'end_turn' with a one-word answer and usage.outputTokens > 0.
