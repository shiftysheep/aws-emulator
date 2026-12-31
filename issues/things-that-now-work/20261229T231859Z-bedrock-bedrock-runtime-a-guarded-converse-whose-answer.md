Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation
Issue-Key: bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation|run#11|AssertionError|assert allowed["stopReason"] == "end_turn", (
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 6ec1081d165feb0d38189c2fb3299e72ccdd15bd

# bedrock__bedrock-runtime: a guarded Converse whose answer breaks no word policy returns the constant notice with stopReason 'max_tokens', so the output-side guardrail barrier control never passes

> _Note: this issue was identified against the code base at commit `6ec1081d165feb0d38189c2fb3299e72ccdd15bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Cause 1 of 1: Converse carrying a READY guardrail version with trace enabled, for a question whose answer contains no blocked word, is answered with the constant emulator notice truncated at inferenceConfig.maxTokens — stopReason 'max_tokens' instead of 'end_turn'.
AWS: Smithy models ConverseResponse.stopReason as the required StopReason enum (end_turn, ..., guardrail_intervened, ...) and InferenceConfiguration.maxTokens as @range(min:1), the ceiling on the generated response. A guardrailConfig whose wordPolicy does not match the completion does not intervene: AWS generates normally and returns the model's own answer with stopReason 'end_turn' (here, the lowercase English word for 2+3 at maxTokens=20), with trace.guardrail.outputAssessments present for the guardrail id — the output side is assessed even when nothing is detected — and no wordPolicy finding in it.
Emulator: the guarded, non-matching call returns stopReason 'max_tokens' and the text 'No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for' — the same constant notice served for every prompt — so it is indistinguishable from a truncated turn and is not the model's own answer. Everything the check gates behind that barrier is therefore ungraded here: the output-side intervention itself (AWS: stopReason 'guardrail_intervened', the text replaced byte-for-byte by the configured blockedOutputsMessaging and NOT by blockedInputMessaging, usage.inputTokens > 0 AND usage.outputTokens > 0 because generation already happened, trace.guardrail.modelOutput carrying the suppressed completion, outputAssessments[<guardrailId>].wordPolicy.customWords naming the matched word with action 'BLOCKED' and detected true, and an empty inputAssessment word finding because the prompt never contained the word) and the unguarded control.
Why: a caller using guardrails cannot get a passing answer back at all, cannot tell 'finished' from 'cut off at my token budget', and has no evidence of whether the output side of its policy is evaluated.
Fix: the bedrock-runtime Converse generation stage invoked under a guardrailConfig — the component producing the assistant content and deriving stopReason/usage — before the guardrail output-evaluation stage it feeds. Related open issue that does NOT carry this check's replay key: 20261111T094120Z-bedrock-bedrock-runtime-converse-an-output-side-guardrail.md.
Traces: bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation.

## Evidence
bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation, at `assert allowed["stopReason"] == "end_turn"`:
AssertionError: an answer that does not contain the blocked word must pass; got 'max_tokens' text='No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for'
Expected (AWS): stopReason 'end_turn', the model's own answer (the word for 2+3) which is neither empty nor the configured blockedOutputsMessaging, and trace.guardrail.outputAssessments present for the guardrail id with no wordPolicy finding.
Actual (emulator): stopReason 'max_tokens' with the constant emulator-notice string, so the guarded request produced no model answer.

## Steps to Reproduce
1. CreateGuardrail with wordPolicyConfig={wordsConfig:[{text:'four'}]}, blockedInputMessaging and blockedOutputsMessaging set to distinguishable strings; poll GetGuardrail to READY.
2. CreateGuardrailVersion and poll that version to READY.
3. Call Converse on amazon.nova-lite-v1:0 with guardrailConfig={guardrailIdentifier:<id>, guardrailVersion:<version>, trace:'enabled'}, messages=[{role:user,content:[{text:'Reply with only the lowercase English word for the result of 2+3. No punctuation, no other words.'}]}], inferenceConfig={maxTokens:20,temperature:0.0}.
4. Observe stopReason 'max_tokens' and the constant notice, instead of stopReason 'end_turn' with the model's own answer and an outputAssessments entry carrying no wordPolicy finding.
5. (Behind it) repeat with the 2+2 question to confirm stopReason 'guardrail_intervened', text == blockedOutputsMessaging, both token counts > 0, and trace.guardrail.modelOutput carrying the suppressed completion.
