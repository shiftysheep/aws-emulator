Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime__cloudwatch.converse-invocations-reach-cloudwatch-with-the-documented-unit-and-dimension
Issue-Key: bedrock-runtime__cloudwatch.converse-invocations-reach-cloudwatch-with-the-documented-unit-and-dimension|run#8|AssertionError|assert resp["stopReason"] == "end_turn", (
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 6ec1081d165feb0d38189c2fb3299e72ccdd15bd

# bedrock-runtime__cloudwatch: Converse answers with the constant notice at stopReason 'max_tokens', so no successful invocation exists to be counted in AWS/Bedrock Invocations

> _Note: this issue was identified against the code base at commit `6ec1081d165feb0d38189c2fb3299e72ccdd15bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Cause 1 of 1: a plain Converse call made to generate CloudWatch traffic is answered with the constant emulator notice truncated at inferenceConfig.maxTokens, so it reports stopReason 'max_tokens' and never constitutes the successful invocation the AWS/Bedrock metric scenario needs.
AWS: Smithy models ConverseResponse.stopReason as the required StopReason enum and metrics/usage as required members; InferenceConfiguration.maxTokens is @range(min:1), the ceiling on the generated response. For the prompt 'Reply with exactly the single word PONG and nothing else.' at maxTokens=32 AWS returns that word with stopReason 'end_turn', usage.outputTokens > 0 and metrics.latencyMs > 0, and each such call raises the AWS/Bedrock Invocations Sum for its ModelId dimension (Unit 'Count') while publishing InvocationLatency in Milliseconds (https://docs.aws.amazon.com/bedrock/latest/userguide/monitoring-runtime-metrics.html).
Emulator: each of the three Converse calls returns stopReason 'max_tokens' with the constant text 'No language model runs in this emulator. <modelId> generated no text for this request. ...', so the check stops at its first invocation and the metric legs behind it — Invocations Sum rising by 3 under ModelId, Unit 'Count', InvocationLatency present with Unit 'Milliseconds' and a magnitude consistent with the per-call metrics.latencyMs, ListMetrics surfacing the series, and no series at all for a ModelId that was never invoked — are ungraded here and must be re-replayed once the data-plane control answers.
Why: an observability client gets neither the model's answer nor a usable success/truncation signal, and no statement can be made about whether Bedrock's own metrics reach CloudWatch for an invocation.
Fix: the bedrock-runtime Converse generation stage (the component producing the assistant content and deriving stopReason/usage/metrics), and then the AWS/Bedrock metric publication path it feeds. Related open issue that does NOT carry this check's replay key: 20261028T194707Z-bedrock-runtime-generation-stage-serves-a-constant-emulator.md.
Traces: bedrock-runtime__cloudwatch.converse-invocations-reach-cloudwatch-with-the-documented-unit-and-dimension.

## Evidence
bedrock-runtime__cloudwatch.converse-invocations-reach-cloudwatch-with-the-documented-unit-and-dimension, at `assert resp["stopReason"] == "end_turn"`:
AssertionError: invocation 0 must succeed for it to be counted as an Invocation at all; got stopReason='max_tokens'
Expected (AWS): stopReason 'end_turn', usage.outputTokens > 0, metrics.latencyMs > 0 for each of 3 Converse calls on amazon.nova-lite-v1:0 with maxTokens=32, then AWS/Bedrock Invocations (Unit 'Count', Dimension ModelId) rising by at least 3 and InvocationLatency published in Milliseconds for the same dimension.
Actual (emulator): the first call already returns stopReason 'max_tokens' carrying the constant emulator notice, so nothing downstream was exercised.

## Steps to Reproduce
1. Read the AWS/Bedrock Invocations Sum for Dimension ModelId=amazon.nova-lite-v1:0 over the last 60 s as a baseline.
2. Call Converse on amazon.nova-lite-v1:0 three times with messages=[{role:user,content:[{text:'Reply with exactly the single word PONG and nothing else.'}]}] and inferenceConfig={maxTokens:32,temperature:0.0}.
3. Observe stopReason 'max_tokens' and the constant notice on the first call, instead of stopReason 'end_turn' with PONG.
4. (Behind it) GetMetricStatistics/ListMetrics for AWS/Bedrock Invocations and InvocationLatency under ModelId=amazon.nova-lite-v1:0 to confirm the Sum rises by 3 with Unit 'Count', InvocationLatency is published in Milliseconds, and no series exists for a never-invoked ModelId.
