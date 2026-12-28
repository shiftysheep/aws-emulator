Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__kms.start-recommendation-with-disabled-key-rejected bedrock-agentcore__kms.recommendation-config-encrypted-under-own-key-with-recommendation-context
Issue-Key: bedrock-agentcore__kms.start-recommendation-with-disabled-key-rejected|_refused#16|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: bedrock-agentcore__kms.recommendation-config-encrypted-under-own-key-with-recommendation-context|run#23|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.kms#TrentService
Issue-Commit: 57c5ecca6b558798f61704856355d336835049aa

# bedrock-agentcore__kms: StartRecommendation accepts a DISABLED customer managed key and never generates a data key under the key it was given

> _Note: this issue was identified against the code base at commit `57c5ecca6b558798f61704856355d336835049aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRecommendation

## Description
Two net-new root causes in the StartRecommendation / KMS integration. The open issue 20261216T200854Z-bedrock-agentcore-kms-startbatchevaluation-accepts-any-kmskeyarn-without.md covers the SAME omissions on StartBatchEvaluation / GetBatchEvaluation; it does not cover the recommendation surface, whose handler is separate, so these are filed here and that issue is named for cross-reference.

Cause 1 of 2: StartRecommendation accepts a kmsKeyArn whose key is DISABLED and starts the recommendation.
AWS: Smithy — StartRecommendation (POST /recommendations, success code 202) takes kmsKeyArn: KmsKeyArn (@length 1..2048, pattern ^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$) and models ValidationException (400) and AccessDeniedException (403). A recommendation encrypts its configuration under that key, so the key must be usable at start time; KMS's own rule is that a request against a key whose KeyState is Disabled is refused with DisabledException / "is disabled" — AWS therefore refuses the start rather than beginning a job it cannot encrypt. Recorded behavior: a refusal (non-2xx with an error code) and no recommendation created; the identical start against the SAME key once it is re-enabled is accepted.
Emulator: HTTP 202 with a full StartRecommendationResponse — recommendationId, recommendationArn, name, type 'SYSTEM_PROMPT_RECOMMENDATION', the echoed recommendationConfig, status 'PENDING', createdAt, updatedAt — while the key referenced by kmsKeyArn is disabled. The emulator never reads the key's state.
Why: a caller whose CMK is disabled (or scheduled for deletion) is told its encrypted workload started; on AWS the call fails fast. Key-state handling, the main reason to pass a CMK at all, cannot be exercised, and a job exists in the emulator that AWS would not have created.
Fix: StartRecommendation's handler — resolve kmsKeyArn against the KMS key store and refuse when the key is not enabled, before the recommendation is persisted.
Traces: bedrock-agentcore__kms.start-recommendation-with-disabled-key-rejected.

Cause 2 of 2: a recommendation started with a customer managed key never generates a data key under that key.
AWS: Smithy — StartRecommendation.kmsKeyArn and GetRecommendation echo the key; recorded behavior — the service calls KMS GenerateDataKey against the supplied key to encrypt the recommendation's configuration, carrying the recommendation's own ARN in the encryption context under aws:bedrock-agentcore:recommendationArn, and that call is recorded against the key (resources carries the key ARN, no errorCode).
Emulator: no GenerateDataKey is ever made against the key — the check polls for it until the harness kills it at the 60 s budget, having seen no such call. The recommendation is accepted and readable, but its configuration is held unencrypted and the key the caller named is never touched.
Why: a caller auditing CMK usage (or relying on key-policy / grant conditions keyed to the encryption context or the source ARN) sees no activity under its key, so no key policy, grant or encryption-context condition that gates recommendations can be validated against the emulator — and Cause 1 above is the same blind spot seen from the write side.
Fix: the StartRecommendation handler's encryption path — generate a data key under the supplied kmsKeyArn with the recommendation ARN as the aws:bedrock-agentcore:recommendationArn encryption context, and record that KMS call.
Traces: bedrock-agentcore__kms.recommendation-config-encrypted-under-own-key-with-recommendation-context.

## Evidence
Cause 1 — check start-recommendation-with-disabled-key-rejected: "AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'recommendationId': '<name>-<suffix>', 'recommendationArn': 'arn:aws:bedrock-agentcore:<region>:<account>:recommendation/<id>', 'name': '<name>', 'type': 'SYSTEM_PROMPT_RECOMMENDATION', 'recommendationConfig': {...}, 'status': 'PENDING', 'createdAt': ..., 'updatedAt': ...}" — returned while the key named in kmsKeyArn had been disabled with DisableKey. Expected: a non-2xx refusal with an error code, and no recommendation created.

Cause 2 — check recommendation-config-encrypted-under-own-key-with-recommendation-context: the check creates a CMK whose policy grants bedrock-agentcore.amazonaws.com kms:GenerateDataKey/kms:Decrypt, calls StartRecommendation with that kmsKeyArn, reads the recommendation back, then polls for a GenerateDataKey against the key whose encryption context carries the recommendation ARN under 'aws:bedrock-agentcore:recommendationArn'. No such call ever appears; the check is killed at "Check timed out after 60.0s" inside that poll loop (its only remaining assertion is `no GenerateDataKey under the key carried the recommendation ARN`).

## Steps to Reproduce
1. Cause 1: kms CreateKey, kms DisableKey on it, then StartRecommendation(name=<n>, type='SYSTEM_PROMPT_RECOMMENDATION', kmsKeyArn=<that key ARN>, recommendationConfig.systemPromptRecommendationConfig={systemPrompt, agentTraces.cloudwatchLogs, evaluationConfig}). Expect a refusal naming the disabled key state and no recommendation; observe HTTP 202 with status 'PENDING'. Re-enable the key and repeat to confirm the accepted twin.
2. Cause 2: kms CreateKey with a policy allowing bedrock-agentcore.amazonaws.com kms:GenerateDataKey and kms:Decrypt, StartRecommendation with that kmsKeyArn, GetRecommendation to confirm kmsKeyArn is echoed, then look for a KMS GenerateDataKey against that key whose encryption context key 'aws:bedrock-agentcore:recommendationArn' holds the recommendationArn. Expect that call to exist against the key with no errorCode; observe that no GenerateDataKey is ever made.
