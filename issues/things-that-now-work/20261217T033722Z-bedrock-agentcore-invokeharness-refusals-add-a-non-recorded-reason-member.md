Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-invoke-harness-arn-and-qualifier-pattern-forms
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-invoke-harness-arn-and-qualifier-pattern-forms bedrock-agentcore-invoke-harness-session-id-and-traceparent-length-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|InvokeHarness|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|InvokeHarness|4xx->4xx|$.reason
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# InvokeHarness refusals add a non-recorded reason member and reword their messages

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeHarness

## Description
3 causes, all on InvokeHarness refusal bodies. The statuses are correct; the body shape and the message text are not.

Cause 1 of 3: a malformed harnessArn is refused with the generic constraint template plus an extra `reason` member.
  AWS: Smithy: InvokeHarness.harnessArn httpQuery harnessArn, required, @pattern ^arn:([^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:harness/[a-zA-Z][a-zA-Z0-9_]{0,39}-[a-zA-Z0-9]{10}$; error ValidationException httpError 400. Recorded response: HTTP 400 with message 'Invalid harness ARN format.' — wholly fixed text — and a body carrying `message` ONLY, with no `reason` key. (The ValidationException shape models `reason` as required, but the recording of this operation shows AWS not emitting it; the recording is the wire requirement here.)
  Emulator: HTTP 400 with "1 validation error detected: Value at 'harnessArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:harness/[a-zA-Z][a-zA-Z0-9_]{0,39}-[a-zA-Z0-9]{10}" and an additional "reason": "FieldValidationFailed".
  Why: clients matching AWS's short message never match, and strict deserializers see an unexpected enum member in the error body.
  Fix: InvokeHarness validation + its error serializer — emit the operation's own message and omit `reason` on this path.
  Traces: bedrock-agentcore-invoke-harness-arn-and-qualifier-pattern-forms#task#1 (cluster also covers #task#2).

Cause 2 of 3: the not-found refusal discloses the harness ARN.
  AWS: Smithy: InvokeHarness error ResourceNotFoundException httpError 404. Recorded response: HTTP 404 with message 'Harness not found.' — fixed text with NO variable part; AWS does not echo the requested ARN.
  Emulator: HTTP 404 with 'Harness <harness arn> not found.', interpolating the requested ARN.
  Why: assertions on AWS's constant message fail, and the emulator leaks the requested identifier into the message where AWS deliberately does not.
  Fix: InvokeHarness handler's not-found path — emit the constant message.
  Traces: bedrock-agentcore-invoke-harness-arn-and-qualifier-pattern-forms#task#3.

Cause 3 of 3: header length-bound refusals also carry the non-recorded `reason` member.
  AWS: Smithy: InvokeHarness.runtimeSessionId (header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id) @length 33..100, traceParent @length 0..1024; ValidationException 400. Recorded response: HTTP 400 whose body has `message` only — the message text itself matches the emulator here, so the sole divergence is the extra key.
  Emulator: adds "reason": "FieldValidationFailed" to the 400 body.
  Why: a client deserializing the error with a strict/closed schema fails, and consumers that branch on `reason` see a value AWS never sends for this operation.
  Fix: the InvokeHarness ValidationException serializer — do not populate `reason` for this operation.
  Traces: bedrock-agentcore-invoke-harness-session-id-and-traceparent-length-bounds#task#5 (cluster also covers #task#7).

## Evidence
task#1: expected message 'Invalid harness ARN format.' and no $.reason; got "1 validation error detected: Value at 'harnessArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:harness/[a-zA-Z][a-zA-Z0-9_]{0,39}-[a-zA-Z0-9]{10}" plus $.reason='FieldValidationFailed'.
task#3: expected 404 'Harness not found.'; got 404 'Harness arn:aws:bedrock-agentcore:<region>:<account>:harness/<name> not found.'.
session-id/traceparent bounds task#5 and task#7: expected $.reason absent; got $.reason='FieldValidationFailed' (status 400 and message match).

## Steps to Reproduce
1. Replay bedrock-agentcore-invoke-harness-arn-and-qualifier-pattern-forms, steps task#1 and task#3.
2. Replay bedrock-agentcore-invoke-harness-session-id-and-traceparent-length-bounds, step task#5.
3. Compare the refusal body keys and message text with the recording.
