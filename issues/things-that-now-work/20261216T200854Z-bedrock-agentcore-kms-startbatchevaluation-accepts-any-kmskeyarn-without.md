Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__kms.start-batch-evaluation-with-disabled-key-rejected bedrock-agentcore__kms.start-batch-evaluation-disabled-key-rejected-keyless-twin-accepted bedrock-agentcore__kms.start-batch-evaluation-cmk-without-service-principal-grant-rejected bedrock-agentcore__kms.start-batch-evaluation-key-without-service-principal-rejected bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-encryption-context-rejected bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-source-arn-rejected bedrock-agentcore__kms.start-batch-evaluation-caller-denied-key-use-rejected bedrock-agentcore__kms.get-batch-evaluation-after-caller-loses-decrypt-denied bedrock-agentcore__kms.get-batch-evaluation-caller-decrypt-denied-by-key-policy-rejected bedrock-agentcore__kms.batch-evaluation-data-keys-generated-under-own-key-with-job-context bedrock-agentcore__kms.start-recommendation-with-disabled-key-rejected
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-with-disabled-key-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-disabled-key-rejected-keyless-twin-accepted|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {got!r}")
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-cmk-without-service-principal-grant-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it was accepted: {result!r}")
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-key-without-service-principal-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {got!r}")
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-encryption-context-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it was accepted: {result!r}")
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-source-arn-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it was accepted: {result!r}")
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-caller-denied-key-use-rejected|run#17|Timeout|time.sleep(min(2 ** attempt, 8))
Issue-Key: bedrock-agentcore__kms.get-batch-evaluation-after-caller-loses-decrypt-denied|run#18|Timeout|time.sleep(min(2 ** attempt, 8))
Issue-Key: bedrock-agentcore__kms.get-batch-evaluation-caller-decrypt-denied-by-key-policy-rejected|_converge#19|Timeout|time.sleep(delay)
Issue-Key: bedrock-agentcore__kms.batch-evaluation-data-keys-generated-under-own-key-with-job-context|run#22|Timeout|time.sleep(pause)
Issue-Key: bedrock-agentcore__kms.start-recommendation-with-disabled-key-rejected|run#18|AssertionError|assert got == want, f"a disabled key gave {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.kms#TrentService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__kms: StartBatchEvaluation accepts any kmsKeyArn without checking key state or grants, GetBatchEvaluation never re-checks the caller's Decrypt, no data key is generated, and StartRecommendation's disabled-key refusal is a timestamp-parser error (4 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Four independent root causes in the KMS-backed encryption of evaluation and recommendation jobs.

Cause 1 of 4: StartBatchEvaluation accepts a customer key it cannot legitimately use.
AWS: Smithy — StartBatchEvaluation.kmsKeyArn is a key ARN and the operation models ValidationException (400) and AccessDeniedException (403). Recorded behavior: the start is refused when the key is Disabled, when the caller is denied kms:GenerateDataKey/Encrypt on it by the key policy, when the key carries no grant for the Regional bedrock-agentcore service principal, and when the service grant is scoped to a different encryption context or a different source ARN than this job's; a request with no kmsKeyArn is accepted in each of those cases.
Emulator: HTTP 202 with status 'PENDING' in every one of those cases — the key state, the key policy and the grant constraints are never consulted. One of the same checks is additionally killed at its 60 s budget.
Why: a job is started under a key that cannot encrypt its results; against real AWS the same call is refused, so the caller's key-permission setup is never validated here. This is a security-relevant divergence.
Fix: StartBatchEvaluation's KMS key validation (DescribeKey state + grant/key-policy evaluation for the service principal and the job's encryption context/source ARN).
Traces: bedrock-agentcore__kms.start-batch-evaluation-with-disabled-key-rejected, bedrock-agentcore__kms.start-batch-evaluation-disabled-key-rejected-keyless-twin-accepted, bedrock-agentcore__kms.start-batch-evaluation-cmk-without-service-principal-grant-rejected, bedrock-agentcore__kms.start-batch-evaluation-key-without-service-principal-rejected, bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-encryption-context-rejected, bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-source-arn-rejected, bedrock-agentcore__kms.start-batch-evaluation-caller-denied-key-use-rejected.

Cause 2 of 4: GetBatchEvaluation does not re-check the caller's kms:Decrypt on the job's key.
AWS: recorded behavior only — reading an encrypted job requires the caller to still hold kms:Decrypt on its key; once the key policy denies it, the read is refused.
Emulator: the checks are killed at their 60 s budget with nothing graded — the encrypted-job read path never settles, so the denial is never observed.
Why: a caller that has lost key access keeps reading encrypted job output, and a client waiting on the read hangs.
Fix: the GetBatchEvaluation read path's decrypt authorization.
Traces: bedrock-agentcore__kms.get-batch-evaluation-after-caller-loses-decrypt-denied, bedrock-agentcore__kms.get-batch-evaluation-caller-decrypt-denied-by-key-policy-rejected.

Cause 3 of 4: no data key is generated under the job's key with the job's encryption context.
AWS: recorded behavior only — a batch evaluation with a customer key calls GenerateDataKey on that key with an encryption context naming the job, visible in the key's usage.
Emulator: the check is killed at its 60 s budget — the job never progresses far enough to generate a data key.
Why: a client auditing key usage or encryption context sees nothing.
Fix: the batch-evaluation job's envelope encryption (GenerateDataKey call with the job's encryption context).
Traces: bedrock-agentcore__kms.batch-evaluation-data-keys-generated-under-own-key-with-job-context.

Cause 4 of 4: StartRecommendation with a disabled key answers a timestamp-parser failure instead of the KMS not-enabled refusal.
AWS: recorded behavior only — the refusal is ValidationException "The KMS key '<keyArn>' is not enabled (current state: Disabled). Provide an enabled KMS key." — fixed text with the key ARN from the request and the key's current state from KMS.
Emulator: ValidationException 'invalid timestamp: failed to parse int' — the request is rejected by the timestamp deserializer before the key is ever examined. (The open issue 20261029T215145Z-bedrock-agentcore-startrecommendation-rejects-rfc3339-timestamps-modeled-as-timestampformat-date.md describes that parser defect for other StartRecommendation checks; this check is not marked as owned by it and needs the KMS refusal as well.)
Why: the caller is told its timestamp is unparseable instead of that its key is disabled, so it fixes the wrong thing.
Fix: the StartRecommendation timestamp deserializer, then its KMS key-state refusal and message.
Traces: bedrock-agentcore__kms.start-recommendation-with-disabled-key-rejected.

## Evidence
Cause 1 — "expected the call to be refused, but it was accepted: {'HTTPStatusCode': 202, ..., 'status': 'PENDING', 'kmsKeyArn': 'arn:aws:kms:...:key/...'}" (disabled key, no service-principal grant, grant scoped to another encryption context, grant scoped to another source ARN); one such check reports "Error: Check timed out after 60.0s".
Cause 2 — Error: Check timed out after 60.0s (both checks).
Cause 3 — Error: Check timed out after 60.0s.
Cause 4 — "a disabled key gave ('ValidationException', 'invalid timestamp: failed to parse int'), expected ('ValidationException', \"The KMS key '<keyArn>' is not enabled (current state: Disabled). Provide an enabled KMS key.\")".

## Steps to Reproduce
1. CreateKey, DisableKey, StartBatchEvaluation with kmsKeyArn set to it — accepted instead of refused; repeat with a key whose policy denies the caller, with no service-principal grant, and with a grant scoped to another encryption context / source ARN (cause 1).
2. Start an encrypted job, revoke the caller's kms:Decrypt, then GetBatchEvaluation (cause 2).
3. Start an encrypted job and inspect GenerateDataKey usage/encryption context on the key (cause 3).
4. StartRecommendation with a disabled kmsKeyArn (cause 4).
