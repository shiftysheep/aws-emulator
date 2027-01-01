Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation
Issue-Key: bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation|run#11|AssertionError|assert allowed["stopReason"] == "end_turn", (
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 211619122783c1bd1327986ede02567e94a8b5c0

# bedrock__bedrock-runtime: a guarded Converse whose answer breaks no word policy still returns the constant emulator notice with stopReason 'max_tokens' instead of the model's own answer with 'end_turn'

> _Note: this issue was identified against the code base at commit `211619122783c1bd1327986ede02567e94a8b5c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Cause 1 of 1: Converse called with a READY guardrail version and trace='enabled', for a question whose answer contains no blocked word, is answered with the fixed emulator notice string truncated at inferenceConfig.maxTokens, so stopReason is 'max_tokens' rather than 'end_turn' and the body is not a completion derived from the prompt. Everything the check gates behind that barrier (the output-side intervention itself) is therefore never reached.

AWS: Smithy (com.amazonaws.bedrockruntime) models ConverseResponse.stopReason as the required StopReason enum [end_turn, tool_use, max_tokens, stop_sequence, guardrail_intervened, content_filtered, malformed_model_output, malformed_tool_use, model_context_window_exceeded], InferenceConfiguration.maxTokens as the ceiling on generated tokens, and GuardrailTraceAssessment with members modelOutput, inputAssessment, outputAssessments, actionReason. A guardrailConfig whose wordPolicy does not match the generated completion does not intervene: AWS generates normally, returns the model's own answer to the asked question with stopReason='end_turn' (the answer comfortably inside a 20-token budget), and — with trace='enabled' — returns trace.guardrail.outputAssessments keyed by the guardrail id, present even when nothing is detected, carrying no wordPolicy finding. Behind that barrier, when the completion DOES contain a word blocked by wordPolicyConfig, AWS returns stopReason='guardrail_intervened', replaces output.message.content byte-for-byte with the guardrail's configured blockedOutputsMessaging (never blockedInputMessaging), bills usage.inputTokens>0 and usage.outputTokens>0 because generation already happened, and reports trace.guardrail.modelOutput (the suppressed completion) plus outputAssessments[<guardrailId>].wordPolicy.customWords naming the matched word with action='BLOCKED' and detected=true, while inputAssessment[<guardrailId>] carries no word finding because the prompt never contained the word (trace member semantics: recorded behavior; the member names, the enum values and the maxTokens meaning are modeled).

Emulator: the guarded, non-matching Converse returns HTTP 200 with stopReason='max_tokens' and text 'No language model runs in this emulator. <modelId> generated no text for' — the same constant notice the emulator serves for every prompt, cut off at the request's maxTokens. The fixed text of that notice is emulator-authored and is not AWS output at all; its only request-derived part is the echoed modelId. No model answer is produced, so the output-side word policy has nothing real to match and the intervention path below is unreachable.

Why: a client using guardrails never gets a usable answer back, cannot distinguish 'the turn finished' from 'cut off at my token budget', and gets no evidence that the output side of its policy was evaluated. Any branch keyed on stopReason=='guardrail_intervened' or on the substituted blockedOutputsMessaging is dead code, and the text it forwards to users was never policed.

Fix: the bedrock-runtime Converse handler's generation stage as invoked under a guardrailConfig — the component that produces the assistant content and derives stopReason and usage from the request — and, behind it, the guardrail output-evaluation stage that must set stopReason, substitute blockedOutputsMessaging and populate trace.guardrail.modelOutput/outputAssessments.

Already-filed issues that do NOT cover this failure: 20261229T231859Z-bedrock-bedrock-runtime-a-guarded-converse-whose-answer.md is marked FIXED yet this check still fails at exactly the same assertion with the same stopReason and the same constant string, so that fix did not land for the guarded path; open issue 20261111T094120Z-bedrock-bedrock-runtime-converse-an-output-side-guardrail.md describes the later intervention assertion, not this barrier, and the replay report marked this check neither 'ALREADY FILED' nor 'OWNED by'.

Traces: bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replay, 146/236 passed. Listed under '### bedrock__bedrock-runtime', marked neither 'ALREADY FILED' nor 'OWNED by':

[mismatch] bedrock__bedrock-runtime.bedrock-runtime-guardrail-blocks-the-model-output-after-generation
  File check_bedrock__bedrock_runtime_bedrock_runtime_guardrail_blocks_the_model_output_after_generation.py, line 120, in run
    assert allowed["stopReason"] == "end_turn", (
  AssertionError: an answer that does not contain the blocked word must pass; got 'max_tokens' text='No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for'

Setup performed by the check before the failing call: bedrock.CreateGuardrail(blockedInputMessaging=<IN>, blockedOutputsMessaging=<OUT>, wordPolicyConfig={wordsConfig:[{text:<WORD>}]}), poll GetGuardrail to status 'READY', CreateGuardrailVersion, poll that version to 'READY'; then bedrock-runtime.Converse(modelId=<a Nova text model>, guardrailConfig={guardrailIdentifier, guardrailVersion, trace:'enabled'}, messages=[{role:'user',content:[{text:<a question whose answer does NOT contain <WORD>>}]}], inferenceConfig={maxTokens:20, temperature:0.0}).

Expected (AWS): stopReason='end_turn'; the concatenated output.message.content text is the model's own answer to the question, non-empty and not equal to <OUT>; trace.guardrail.outputAssessments[<guardrailId>] present with no wordPolicy finding.
Actual (emulator): stopReason='max_tokens'; text is the constant notice 'No language model runs in this emulator. <modelId> generated no text for' (fixed text emulator-authored; <modelId> is the only request-derived part), truncated at maxTokens.

Still ungraded behind this barrier, and part of the same root cause: stopReason='guardrail_intervened' for the matching question, text == <OUT> byte-for-byte and free of <WORD>, usage.inputTokens>0 and usage.outputTokens>0, trace.guardrail.modelOutput carrying the suppressed completion, outputAssessments[<guardrailId>].wordPolicy.customWords = {match:<WORD>, action:'BLOCKED', detected:true}, and an empty input-side word finding.

Model citation: com.amazonaws.bedrockruntime#StopReason enum values as listed; com.amazonaws.bedrockruntime#GuardrailTraceAssessment members modelOutput/inputAssessment/outputAssessments/actionReason; com.amazonaws.bedrockruntime#TokenUsage.inputTokens/outputTokens required, @range(min:0).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. bedrock.CreateGuardrail(name=<unique>, blockedInputMessaging=<IN>, blockedOutputsMessaging=<OUT>, wordPolicyConfig={'wordsConfig':[{'text':<WORD>}]}); poll GetGuardrail until status=='READY'.
3. bedrock.CreateGuardrailVersion(guardrailIdentifier=<id>); poll GetGuardrail(guardrailIdentifier=<id>, guardrailVersion=<version>) until status=='READY'.
4. bedrock-runtime.Converse(modelId=<a Nova text model>, guardrailConfig={'guardrailIdentifier':<id>,'guardrailVersion':<version>,'trace':'enabled'}, messages=[{'role':'user','content':[{'text':'<a question whose correct one-word answer is NOT <WORD>>'}]}], inferenceConfig={'maxTokens':20,'temperature':0.0}).
5. Observe stopReason='max_tokens' and the constant emulator notice, where AWS returns stopReason='end_turn' with the model's own answer and trace.guardrail.outputAssessments[<id>] present with no wordPolicy finding.
6. Behind that barrier, repeat step 4 with the question whose answer IS <WORD> and confirm AWS's stopReason='guardrail_intervened', text == <OUT>, both token counts > 0, trace.guardrail.modelOutput holding the suppressed completion and outputAssessments[<id>] naming <WORD> with action='BLOCKED', detected=true.
