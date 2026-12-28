Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-runtime-count-tokens-input-forms-agree
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-runtime-count-tokens-input-forms-agree
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime|CountTokens|2xx->2xx|$.inputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.inputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.totalTokens
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: a3fa80b779fa3781386864b46583eeb3103558d7

# bedrock-runtime input-token accounting undercounts the submitted prompt on CountTokens and Converse

> _Note: this issue was identified against the code base at commit `a3fa80b779fa3781386864b46583eeb3103558d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CountTokens

## Description
2 causes, one shared fault: the Bedrock Runtime emulator's single input-token accounting path reports a materially SMALLER input-token count than Amazon Bedrock does for the same request. Both surfaces that publish that count (CountTokens' `inputTokens` and Converse's `usage.inputTokens`/`usage.totalTokens`) answer HTTP 200 with a well-formed body, so nothing fails loudly: only the numbers are wrong, and they are wrong in the same direction and from the same source. The emulator's own counts agree with each other across the three CountTokens input forms (that invariant holds); what does not hold is agreement with the model's tokenization, which is what the count MEANS.

Cause 1 of 2 — CountTokens.inputTokens is far below the model's count for the same input (fixture bedrock-runtime-count-tokens-input-forms-agree, step task#1; same cause also at task#2 and task#3).
AWS: Smithy: CountTokens -> POST /model/{modelId}/count-tokens, 200, output member `inputTokens` (Integer, required). The model documents it as "The number of tokens in the provided input according to the specified model's tokenization rules", and the operation doc states "The token count returned by this operation will match the token count that would be charged if the same input were sent to the model in an InvokeModel or Converse request." `input` is the `CountTokensInput` union (`invokeModel` | `converse`), and the doc requires "The input format must be compatible with the model specified in the modelId parameter" — i.e. the count is the named model's, over the WHOLE input (system content, messages and tool configuration for the converse form; the request body for the invokeModel form). Recorded behavior: for this fixture's input Bedrock answers 200 with inputTokens = 33, for all three input forms the fixture submits.
Emulator: answers 200 with inputTokens = 10 for the same input, on each of the three steps (replay detail: "$.inputTokens: value_mismatch (expected 33, got 10)"). The three forms agree with one another at 10, so this is one shared counting rule answering low, not a per-form bug.
Why: CountTokens exists so a client can budget, meter and cost-estimate BEFORE inference. A client that sizes a prompt against this emulator's count believes an input costs roughly a third of what Bedrock charges, so it packs prompts that AWS refuses as exceeding the context window, under-provisions token quotas, and computes cost estimates that are wrong by the same factor. Because the emulator's context-window refusal is driven from the same count, an over-long input is also accepted here that AWS rejects.
Fix: the shared input-token accounting in this service's state — `crate::state::converse_input_tokens` / `crate::state::body_input_tokens` and the prompt-text collection they fold over (`converse_prompt_segments` / `converse_prompt_pieces`, `prompt_text_pieces_of_body`), plus the tokenizer `count_text_tokens` those call. The handler itself only resolves the model and delegates, so the correction belongs in state, not in the operation. Either the prompt-text collection is dropping pieces of the submitted input that Bedrock counts, or the vocabulary the count is measured with is not the one the named model tokenizes with; whichever it is, the published invariant "CountTokens equals what Converse/InvokeModel charge for the same input" must be preserved while the magnitude is corrected.
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#1 (representative), #task#2, #task#3. Emulator code: services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/src/ops/count_tokens.rs:231-259 (delegation) and services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/src/state.rs:2133-2167 (tokenizer), :2255-2351 (prompt pieces), :2626-2636 and :3730-3736 (the two counts).

Cause 2 of 2 — Converse's usage.inputTokens and usage.totalTokens undercount the turn's input (fixture bedrock-runtime-count-tokens-input-forms-agree, step task#5).
AWS: Smithy: Converse -> POST /model/{modelId}/converse, 200, output member `usage` (TokenUsage, required) whose members `inputTokens` ("The number of tokens sent in the request to the model"), `outputTokens` and `totalTokens` ("The total of input tokens and tokens generated by the model") are all required Integers with @range min 0. Recorded behavior: for this turn Bedrock answers 200 with usage.inputTokens = 17 and usage.totalTokens = 18 — i.e. inputTokens counted over the request's whole submitted prompt, and totalTokens = inputTokens + outputTokens.
Emulator: answers 200 with usage.inputTokens = 10 and usage.totalTokens = 11 (replay detail: "$.usage.inputTokens: value_mismatch (expected 17, got 10)" / "$.usage.totalTokens: value_mismatch (expected 18, got 11)"). The outputTokens component and the totalTokens = input + output relation are intact; the whole divergence is carried in by the input count, which is the SAME accounting Cause 1 reports — so the two must be fixed together or the count the two surfaces publish stops agreeing.
Why: `usage` is the billing and metering record of an inference call, and clients reconcile it against CountTokens estimates and against CloudWatch. An understated inputTokens makes every per-call cost, every token-budget check and every rate-limit projection a client computes from a Converse response wrong, and makes an emulator-side reconciliation of CountTokens against Converse usage pass for the wrong reason (both low by the same rule).
Fix: the same component — `crate::state::converse_input_tokens` and the prompt-text collection behind it, reached from the Converse turn composition (`crate::state::turn_composition::compose_converse_turn`), which both counts and charges the turn from that single value.
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#5. Emulator code: services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/src/state/turn_composition.rs:122-152.

No open issue covers either cause: no filed issue names bedrock-runtime token counting (checked with list_existing_issues for 'bedrockruntime' and 'token').

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 96 steps, 92 passed, 4 mismatched, 0 errored, 0 blocked, score 95.8%. Both divergence clusters are bedrock-runtime and both are 200 -> 200 value mismatches.

Cause 1 — fixture bedrock-runtime-count-tokens-input-forms-agree, step task#1, operation CountTokens, verdict mismatch, expected_status 200, actual_status 200:
  detail: "$.inputTokens: value_mismatch (expected 33, got 10)"
  divergence_key: service=bedrock-runtime|CountTokens|status=200->200|keys=$.inputTokens
  affected (3): bedrock-runtime-count-tokens-input-forms-agree#task#1, #task#2, #task#3 — every input form the fixture submits answers 10 where AWS answered 33.
  Expected (AWS, recorded): HTTP 200, body {"inputTokens": <tokens of the whole submitted input under the named model's tokenization>} = 33 for this input.
  Actual (emulator): HTTP 200, body {"inputTokens": 10}.

Cause 2 — fixture bedrock-runtime-count-tokens-input-forms-agree, step task#5, operation Converse, verdict mismatch, expected_status 200, actual_status 200:
  detail: "$.usage.inputTokens: value_mismatch (expected 17, got 10)" and "$.usage.totalTokens: value_mismatch (expected 18, got 11)"
  divergence_key: service=bedrock-runtime|Converse|status=200->200|keys=$.usage.inputTokens,$.usage.totalTokens
  affected (1): bedrock-runtime-count-tokens-input-forms-agree#task#5.
  Expected (AWS, recorded): usage.inputTokens 17, usage.totalTokens 18 (= inputTokens + outputTokens, outputTokens 1).
  Actual (emulator): usage.inputTokens 10, usage.totalTokens 11 (outputTokens 1 — correct; the whole error is the input count).

No status, error code or error message diverges in either cause: both responses are 200 with the modeled shape, so the defect is purely the value of the required token-count members. The magnitudes quoted (33, 17, 18, 10, 11) are this recording's values filling the rule; the requirement is that the count equals the named model's tokenization of the whole submitted input and that CountTokens and Converse report the same count for the same input.

Model references used: smithy_query(query="operation", operation="CountTokens,Converse") and smithy_query(query="shape", shape="TokenUsage,CountTokensInput,CountTokensResponse") on services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout (the replay harness does this automatically).
2. Call replay_wire_corpus() for trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture bedrock-runtime-count-tokens-input-forms-agree, step task#1 (and task#2, task#3) — POST /model/{modelId}/count-tokens with the fixture's CountTokensInput. Compare $.inputTokens against the recorded response: the emulator answers 200 with 10 where AWS answered 33.
4. Cause 2: replay the same fixture's step task#5 — POST /model/{modelId}/converse with the fixture's messages/system/toolConfig. Compare $.usage.inputTokens and $.usage.totalTokens: the emulator answers 200 with 10/11 where AWS answered 17/18.
5. After a fix, re-replay all four steps (task#1, task#2, task#3, task#5) and confirm both that each count matches the recording and that CountTokens' count still equals the count Converse charges for identical input.
