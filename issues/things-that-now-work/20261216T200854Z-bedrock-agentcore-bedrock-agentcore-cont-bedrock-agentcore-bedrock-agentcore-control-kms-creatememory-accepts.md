Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-asymmetric-key-rejected bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-disabled-customer-key-rejected-until-enabled bedrock-agentcore__bedrock-agentcore-control__kms.customer-key-memory-events-grouped-by-session
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-asymmetric-key-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-disabled-customer-key-rejected-until-enabled|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__kms.customer-key-memory-events-grouped-by-session|run#31|AssertionError|assert len(own) == 1, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__bedrock-agentcore-control__kms: CreateMemory accepts an asymmetric or disabled customer key and creates no KMS grant for the service principal (3 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMemory

## Description
Three independent root causes in CreateMemory's customer-managed-key handling.

Cause 1 of 3: an asymmetric KMS key is accepted as a memory's encryptionKeyArn.
AWS: recorded behavior only — AgentCore memory encryption requires a symmetric encryption key; CreateMemory with an asymmetric key is refused (ValidationException, 400) and no memory is created.
Emulator: HTTP 202 with the memory in status 'CREATING' and encryptionKeyArn echoed back.
Why: a caller believes the memory is encrypted under a key that cannot perform the service's Encrypt/GenerateDataKey calls; every later write would fail against real AWS while succeeding here.
Fix: CreateMemory's KMS key validation (key spec / key usage lookup).
Traces: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-asymmetric-key-rejected.

Cause 2 of 3: a disabled KMS key is accepted.
AWS: recorded behavior only — CreateMemory against a key whose state is Disabled is refused and succeeds only after the key is enabled.
Emulator: HTTP 202, memory 'CREATING', regardless of key state.
Why: the enable/disable gate disappears — a client cannot observe the refusal that protects it from writing under an unusable key.
Fix: CreateMemory's KMS key-state check.
Traces: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-disabled-customer-key-rejected-until-enabled.

Cause 3 of 3: no KMS grant is created for the memory and the Regional service principal.
AWS: recorded behavior only — a memory created with a customer key carries a KMS grant naming the memory and the Regional bedrock-agentcore service principal, visible through ListGrants on the key.
Emulator: the key carries 0 grants (grantees seen: []).
Why: a client auditing which principals may use its key sees nothing, and any flow that depends on the grant (service-side encrypt of session-grouped events) cannot be reproduced.
Fix: CreateMemory's grant creation against the customer key.
Traces: bedrock-agentcore__bedrock-agentcore-control__kms.customer-key-memory-events-grouped-by-session.

## Evidence
Causes 1 and 2 — "expected a refusal, the call succeeded: {'HTTPStatusCode': 202, 'memory': {'encryptionKeyArn': 'arn:aws:kms:...:key/...', 'status': 'CREATING', ...}}".
Cause 3 — "0 grant(s) on the key name the memory and the Regional service principal; grantees seen: []".

## Steps to Reproduce
1. CreateKey with an asymmetric key spec, then CreateMemory with it as encryptionKeyArn (cause 1).
2. CreateKey, DisableKey, then CreateMemory with it; enable the key and retry (cause 2).
3. CreateMemory with a symmetric customer key, then ListGrants on that key (cause 3).
