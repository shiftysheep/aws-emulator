Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__kms.start-batch-evaluation-with-disabled-key-rejected bedrock-agentcore__kms.start-batch-evaluation-disabled-key-rejected-keyless-twin-accepted bedrock-agentcore__kms.start-batch-evaluation-cmk-without-service-principal-grant-rejected bedrock-agentcore__kms.start-batch-evaluation-key-without-service-principal-rejected bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-encryption-context-rejected bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-source-arn-rejected bedrock-agentcore__kms.get-batch-evaluation-caller-decrypt-denied-by-key-policy-rejected bedrock-agentcore__kms.start-batch-evaluation-caller-denied-key-use-rejected
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-with-disabled-key-rejected|run#17|AssertionError|assert (code, message) == expected, (
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-disabled-key-rejected-keyless-twin-accepted|run#17|AssertionError|assert got == expected, (
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-cmk-without-service-principal-grant-rejected|run#15|AssertionError|assert got == expected, f"a key without the service principal grant gave {got!r}, expected {expected!r}"
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-key-without-service-principal-rejected|run#15|AssertionError|assert got == expected, (
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-encryption-context-rejected|run#17|AssertionError|assert got == expected, f"a service grant whose encryption context names evaluators gave {got!r}, expected {expected!r}"
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-source-arn-rejected|run#17|AssertionError|assert got == expected, f"a service grant whose aws:SourceArn names evaluators gave {got!r}, expected {expected!r}"
Issue-Key: bedrock-agentcore__kms.get-batch-evaluation-caller-decrypt-denied-by-key-policy-rejected|run#21|AssertionError|assert got == expected, f"GetBatchEvaluation under the caller Decrypt deny gave {got!r}, expected {expected!r}"
Issue-Key: bedrock-agentcore__kms.start-batch-evaluation-caller-denied-key-use-rejected|run#17|Timeout|time.sleep(min(2 ** attempt, 8))
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.kms#TrentService
Issue-Commit: eb2f26e857b20bc7b540c97454b77b28e192d346

# bedrock-agentcore__kms: 4 net-new causes — StartBatchEvaluation's disabled-key and service-grant KMS refusals are emulator-worded, GetBatchEvaluation's Decrypt-deny refusal appends IAM detail, and a key policy denying the caller never refuses the start

> _Note: this issue was identified against the code base at commit `eb2f26e857b20bc7b540c97454b77b28e192d346`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Four distinct root causes in the AgentCore batch-evaluation customer-managed-key path, all surfaced by the bedrock-agentcore__kms behavioral checks. All four are in the same service and the same code path (the KMS pre-flight of StartBatchEvaluation / GetBatchEvaluation), so they are bundled; each must be closed before submitting.

The open issue 20261223T060241Z-bedrock-agentcore-kms-startrecommendation-accepts-a-disabled-customer.md covers StartRecommendation's disabled-key handling only and does NOT cover these StartBatchEvaluation/GetBatchEvaluation causes; 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md covers the bedrock-agentcore-control plane, not this data-plane operation.

Cause 1 of 4: StartBatchEvaluation's refusal of a DISABLED customer managed key is worded by the emulator, not by AWS.
AWS: Smithy (com-amazonaws-bedrockagentcore) StartBatchEvaluation errors include ValidationException (httpError 400) and the input member kmsKeyArn (pattern ^arn:aws(|-cn|-us-gov):kms:...:key/...$). The model does not carry the message text, so this is recorded behavior only: a start naming a key whose KMS KeyState is not Enabled is refused 400 ValidationException with the message 'The KMS key <kmsKeyArn> is not in an enabled state (current state: <KeyState>)'. Fixed text: 'The KMS key ', ' is not in an enabled state (current state: ', ')'. Variable parts: the key ARN exactly as given in the request, and the key's current KMS state from KMS state ('Disabled' in the recording). The ARN is NOT quoted and there is no trailing sentence.
Emulator: answers ValidationException with "The KMS key '<key-arn>' is not enabled (current state: Disabled). Provide an enabled KMS key." — it single-quotes the ARN, says 'is not enabled' where AWS says 'is not in an enabled state', and appends an advisory sentence AWS does not send.
Why: a client that matches or surfaces the refusal reason (log scrapers, retry/remediation logic keyed on the 'is not in an enabled state' wording, test assertions) sees a message that never occurs in AWS, and operators are shown text AWS does not produce.
Fix: the message template in StartBatchEvaluation's KMS key-state validation for this service's handler.
Traces: bedrock-agentcore__kms.start-batch-evaluation-with-disabled-key-rejected (asserts the whole message), bedrock-agentcore__kms.start-batch-evaluation-disabled-key-rejected-keyless-twin-accepted (asserts the message contains 'is not in an enabled state'; got (code, not-enabled wording, Disabled state, names key) = ('ValidationException', False, True, True), expected ('ValidationException', True, True, True)).

Cause 2 of 4: StartBatchEvaluation's refusal of a key whose policy/grant does not let the AgentCore service principal encrypt is worded by the emulator, not by AWS.
AWS: recorded behavior only (the model carries ValidationException/400 for StartBatchEvaluation but no message text). When the key policy — or a service grant whose aws:SourceArn or kms:EncryptionContext condition does not cover this batch evaluation — withholds kms:GenerateDataKey from bedrock-agentcore.amazonaws.com, the start is refused 400 ValidationException with 'The KMS key <kmsKeyArn> key policy does not grant the service permission to encrypt. Add kms:GenerateDataKey permission for the service role.' Fixed text: 'The KMS key ', ' key policy does not grant the service permission to encrypt. Add kms:GenerateDataKey permission for the service role.'; the only variable part is the key ARN from the request (unquoted).
Emulator: answers ValidationException with "The KMS key '<key-arn>' cannot be used for encryption. Verify that the key policy or a grant on the key allows the kms:GenerateDataKey and kms:Encrypt permissions for bedrock-agentcore.amazonaws.com and for the calling principal on this resource." — an entirely different sentence (and a quoted ARN) for the same error class. The code is right, the text is not.
Why: clients and operators keyed on AWS's remediation wording ('does not grant the service permission to encrypt' / 'Add kms:GenerateDataKey permission for the service role') never match, and the emulator conflates the service-principal failure with a caller-permission failure in one text.
Fix: the message template in StartBatchEvaluation's KMS service-principal/grant authorization check.
Traces: bedrock-agentcore__kms.start-batch-evaluation-cmk-without-service-principal-grant-rejected, bedrock-agentcore__kms.start-batch-evaluation-key-without-service-principal-rejected, bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-encryption-context-rejected, bedrock-agentcore__kms.start-batch-evaluation-service-grant-scoped-to-other-source-arn-rejected.

Cause 3 of 4: GetBatchEvaluation's AccessDeniedException under a key-policy Deny of the caller's kms:Decrypt appends IAM-style authorization detail AWS does not send.
AWS: Smithy GetBatchEvaluation errors include AccessDeniedException (httpError 403). Recorded behavior only for the text: reading a CMK-encrypted batch evaluation while the key policy denies the caller kms:Decrypt under the batch's encryption context is refused 403 AccessDeniedException with exactly 'The caller does not have permission to use the KMS key: <kmsKeyArn>'. Fixed text: 'The caller does not have permission to use the KMS key: '; the only variable part is the key ARN of the batch (from state).
Emulator: returns the correct code but the message 'The caller does not have permission to use the KMS key: <key-arn>. User: arn:aws:iam::<account>:user/<caller> is not authorized to perform: kms:Decrypt on resource: <key-arn> with an explicit deny in a resource-based policy' — AgentCore's own message with KMS's authorization sentence pasted onto it.
Why: the emulator leaks the caller principal and the underlying KMS authorization reasoning into an AgentCore refusal, so a client that displays or asserts the refusal reason sees text AWS never returns (and an account/principal-specific tail).
Fix: the error-construction path for GetBatchEvaluation's KMS decrypt authorization check — it must not concatenate the KMS-layer AccessDenied detail onto the AgentCore message.
Traces: bedrock-agentcore__kms.get-batch-evaluation-caller-decrypt-denied-by-key-policy-rejected.

Cause 4 of 4: StartBatchEvaluation never refuses when the key policy denies the CALLER's own use of the key, so the start keeps being accepted.
AWS: recorded behavior only — StartBatchEvaluation validates the caller's own right to use the named key (it calls KMS as the caller, e.g. DescribeKey/GenerateDataKey); with a key policy statement denying the account caller that use, the start is refused 403 AccessDeniedException with a message stating the caller 'does not have permission to use the KMS key' and naming the key id/ARN. Lifting the deny admits the identical request.
Emulator: the start keeps succeeding after the deny is put on the key — the check retries the start ten times with backoff while it is still accepted and spends its whole budget doing so (verdict: 'Check timed out after 60.0s'; the only loop that can consume the budget is the retry on an accepted start, and the check's control start before the deny succeeded). Cause 3 shows the emulator does evaluate a caller Decrypt deny on the READ path, so the gap is the caller-side key check on the START path. Hypothesis: StartBatchEvaluation checks only the service principal's access to the key, never the caller's.
Why: a request AWS refuses 403 is accepted and a batch evaluation is created bound to a key the caller may not use; callers get no signal that their own key permissions are missing, and a permission regression in a customer's key policy is invisible under the emulator.
Fix: StartBatchEvaluation's KMS pre-flight — evaluate the key policy for the calling principal as well as for bedrock-agentcore.amazonaws.com, and refuse with AccessDeniedException before any job is created.
Traces: bedrock-agentcore__kms.start-batch-evaluation-caller-denied-key-use-rejected.

## Evidence
Cause 1:
  expected ('ValidationException', 'The KMS key <key-arn> is not in an enabled state (current state: Disabled)')
  actual   ('ValidationException', "The KMS key '<key-arn>' is not enabled (current state: Disabled). Provide an enabled KMS key.")
  (second check: message contains 'is not in an enabled state' -> expected True, actual False)

Cause 2 (all four checks, identical text):
  expected ('ValidationException', 'The KMS key <key-arn> key policy does not grant the service permission to encrypt. Add kms:GenerateDataKey permission for the service role.')
  actual   ('ValidationException', "The KMS key '<key-arn>' cannot be used for encryption. Verify that the key policy or a grant on the key allows the kms:GenerateDataKey and kms:Encrypt permissions for bedrock-agentcore.amazonaws.com and for the calling principal on this resource.")

Cause 3:
  expected ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key-arn>')
  actual   ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key-arn>. User: arn:aws:iam::<account>:user/<caller> is not authorized to perform: kms:Decrypt on resource: <key-arn> with an explicit deny in a resource-based policy')

Cause 4:
  expected: the start is refused ('AccessDeniedException', message contains 'does not have permission to use the KMS key', message names the key) == ('AccessDeniedException', True, True)
  actual: the start is accepted on every one of the ten retries after the Deny is applied; the check never reaches its assertion and is reported 'Check timed out after 60.0s'.

Model facts used: Smithy com-amazonaws-bedrockagentcore — StartBatchEvaluation POST /evaluations/batch-evaluate, errors AccessDeniedException(403), ValidationException(400), ConflictException(409), ServiceQuotaExceededException(402); GetBatchEvaluation GET /evaluations/batch-evaluate/{batchEvaluationId}, errors AccessDeniedException(403), ValidationException(400), ResourceNotFoundException(404); member kmsKeyArn pattern ^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$. The model carries no message text, so the messages above are the recorded behavior.

## Steps to Reproduce
Cause 1: kms.CreateKey (SYMMETRIC_DEFAULT, ENCRYPT_DECRYPT, policy granting the account kms:* and bedrock-agentcore.amazonaws.com kms:GenerateDataKey/kms:Decrypt), kms.DisableKey, wait for KeyState=Disabled, then bedrock-agentcore.StartBatchEvaluation with batchEvaluationName, evaluators=[{evaluatorId: Builtin.Helpfulness}], dataSourceConfig.cloudWatchLogs over a created log group, and kmsKeyArn = that key. Compare the ValidationException message with 'The KMS key <arn> is not in an enabled state (current state: Disabled)'.

Cause 2: CreateKey with a policy that grants the account kms:* but does NOT grant bedrock-agentcore.amazonaws.com kms:GenerateDataKey (or grants it only under a kms:EncryptionContext / aws:SourceArn condition that names a different resource), then StartBatchEvaluation with that kmsKeyArn. Compare the ValidationException message with 'The KMS key <arn> key policy does not grant the service permission to encrypt. Add kms:GenerateDataKey permission for the service role.'

Cause 3: CreateKey with the account admin statement plus the AgentCore service grant, StartBatchEvaluation with that kmsKeyArn, wait for the batch to reach a terminal status, then PutKeyPolicy adding Deny kms:Decrypt for arn:aws:iam::<account>:root conditioned on StringLike kms:EncryptionContext:aws:bedrock-agentcore:batchEvaluationArn, and call GetBatchEvaluation(batchEvaluationId). The AccessDeniedException message must be exactly 'The caller does not have permission to use the KMS key: <key-arn>'.

Cause 4: CreateKey with a policy allowing both account and service use, StartBatchEvaluation once to confirm it is accepted, then PutKeyPolicy adding a Deny of the caller's own key use (kms:DescribeKey for arn:aws:iam::<account>:root) and call StartBatchEvaluation again with the same kmsKeyArn. AWS refuses 403 AccessDeniedException naming the key; the emulator keeps creating batch evaluations.
