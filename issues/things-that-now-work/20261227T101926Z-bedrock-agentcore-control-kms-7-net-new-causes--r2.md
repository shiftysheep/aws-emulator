Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.update-payment-manager-second-cmk-rejected bedrock-agentcore-control__kms.update-payment-manager-second-key-rejected bedrock-agentcore-control__kms.create-payment-manager-key-not-granted-to-role-rejected bedrock-agentcore-control__kms.create-dataset-caller-without-generate-data-key-rejected-until-granted bedrock-agentcore-control__kms.get-cmk-evaluator-all-data-without-caller-decrypt-denied bedrock-agentcore-control__kms.policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete bedrock-agentcore-control__kms.policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete bedrock-agentcore-control__kms.policy-engine-customer-key-grant-retired-on-delete bedrock-agentcore-control__kms.get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role bedrock-agentcore-control__kms.update-policy-malformed-statement-in-customer-key-engine-rejected
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-second-cmk-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was accepted: {answer!r}")
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-second-key-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: bedrock-agentcore-control__kms.create-payment-manager-key-not-granted-to-role-rejected|_create_expecting_refusal#14|AssertionError|raise AssertionError(f"the create was expected to be refused but succeeded: {made!r}")
Issue-Key: bedrock-agentcore-control__kms.create-dataset-caller-without-generate-data-key-rejected-until-granted|_refusal#28|AssertionError|raise AssertionError(f"the request was expected to be refused but created dataset {made.get('datasetId')!r}")
Issue-Key: bedrock-agentcore-control__kms.get-cmk-evaluator-all-data-without-caller-decrypt-denied|run#19|AssertionError|assert "instructions" not in shown, "METADATA_ONLY returned the encrypted instructions"
Issue-Key: bedrock-agentcore-control__kms.policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete|_grants_covering#14|Timeout|time.sleep(2)
Issue-Key: bedrock-agentcore-control__kms.policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete|_wait#13|Timeout|time.sleep(2)
Issue-Key: bedrock-agentcore-control__kms.policy-engine-customer-key-grant-retired-on-delete|run#22|AssertionError|assert unscoped == [], (
Issue-Key: bedrock-agentcore-control__kms.get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role|_converged#26|Timeout|got = read()
Issue-Key: bedrock-agentcore-control__kms.update-policy-malformed-statement-in-customer-key-engine-rejected|run#24|AssertionError|raise AssertionError(f"UpdatePolicy accepted an unclosed Cedar statement, answering {made.get('status')!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: 950c744759884d531fedc428da4d427cc07697e8

# bedrock-agentcore-control__kms: 7 net-new causes — key-authorization and key-plumbing are not enforced (kmsKeyArn change accepted, role/caller key grants unchecked, engine grants unbound, masked fields served in clear, malformed Cedar accepted)

> _Note: this issue was identified against the code base at commit `950c744759884d531fedc428da4d427cc07697e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePaymentManager

## Description
SEVEN net-new root causes under this service heading, each a request the emulator admits (or a key-side effect it never performs) where AWS refuses or masks. Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol): all operations below model AccessDeniedException (403) and ValidationException (400); CreatePaymentManager/UpdatePaymentManager/CreateDataset/UpdatePolicy answer HTTP 202 on success.

Cause 1 of 7 — UpdatePaymentManager accepts a kmsKeyArn change. Failing checks: update-payment-manager-second-cmk-rejected, update-payment-manager-second-key-rejected.
AWS: ValidationException (400) with fixed text "Changing kmsKeyArn is not supported. Once a KMS key is configured on a payment manager, it cannot be changed. To use a different key, delete and recreate the payment manager." — no variable part; the manager keeps the key it was created with, and an update that names the SAME key is still accepted.
Emulator: HTTP 202 with status 'UPDATING' and the new kmsKeyArn echoed in the response, so the manager silently moves to the second key.
Why: a caller believes a key rotation it asked for was accepted; existing material stays under the first key while reads report the second, and the immutability guarantee the service documents is gone.
Fix: UpdatePaymentManager's kmsKeyArn handling in the payments handler (compare against the stored key before applying the patch).
Traces: the two checks above.

Cause 2 of 7 — CreatePaymentManager does not check that the execution role may use the key. Failing check: create-payment-manager-key-not-granted-to-role-rejected.
AWS: ValidationException (400) with fixed text "The roleArn does not have kms:GenerateDataKey/kms:Decrypt permission on the KMS key. Ensure the role's policy grants these actions on <key ARN>" (<key ARN> is the request's kmsKeyArn), nothing is created, and the identical create succeeds once the role's policy grants those actions.
Emulator: HTTP 202, status 'CREATING', a manager with that kmsKeyArn and a workload identity are created.
Why: the misconfiguration surfaces later as an unusable manager instead of at the call that caused it, and a caller cannot learn that the role, not the key, is what needs fixing.
Fix: CreatePaymentManager's pre-create authorization check on roleArn against the key.
Traces: the check above.

Cause 3 of 7 — CreateDataset does not check the CALLER's own key permissions. Failing check: create-dataset-caller-without-generate-data-key-rejected-until-granted.
AWS: AccessDeniedException (403) with message "The caller does not have permission to use the KMS key: <key ARN>. User: <session ARN> is not authorized to perform: kms:GenerateDataKey on resource: <key ARN> because no identity-based policy allows the kms:GenerateDataKey action" — fixed wording with the request's kmsKeyArn and the caller's own session ARN; no dataset is left with that name, and the same call succeeds once kms:GenerateDataKey is granted.
Emulator: the dataset is created and returns a datasetId for a caller holding only kms:Decrypt and kms:DescribeKey on the key.
Why: a caller with deliberately narrow KMS rights gets an encrypted dataset it was not entitled to create, and the permission boundary the service documents is not enforced.
Fix: CreateDataset's caller-side KMS authorization check in the datasets handler.
Traces: the check above.

Cause 4 of 7 — GetEvaluator with includedData=METADATA_ONLY returns the encrypted instructions. Failing check: get-cmk-evaluator-all-data-without-caller-decrypt-denied.
AWS: METADATA_ONLY omits the key-protected members — evaluatorConfig.llmAsAJudge carries no 'instructions' member at all — while ALL_DATA for a caller without kms:Decrypt is refused with AccessDeniedException. Smithy: GetEvaluator takes includedData as an httpQuery enum and returns evaluatorConfig.
Emulator: the METADATA_ONLY response carries evaluatorConfig.llmAsAJudge.instructions.
Why: a caller that cannot decrypt the evaluator's key is served the very field the key protects — a confidentiality break, not just a shape difference.
Fix: GetEvaluator's includedData projection in the evaluator handler.
Traces: the check above.

Cause 5 of 7 — a policy engine's grants on its customer managed key are not bound to the engine, and there is one grant where AWS makes two. Failing checks: policy-engine-customer-key-grant-retired-on-delete, policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete, policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete.
AWS: CreatePolicyEngine with encryptionKeyArn creates grants to bedrock-agentcore.amazonaws.com on that key, each constrained by Constraints.EncryptionContextSubset == {"aws:bedrock-agentcore-policy:policy-engine-arn": <policyEngineArn>} and nothing else; two such grants exist, every one allows Decrypt, at least one allows Encrypt, Decrypt and GenerateDataKey (the single-grant check additionally needs Decrypt, GenerateDataKey and DescribeKey), and DeletePolicyEngine retires them so ListGrants on the key returns empty.
Emulator: exactly one grant to bedrock-agentcore.amazonaws.com exists and it carries no EncryptionContextSubset naming the engine, so no grant is engine-scoped at all; the two checks that poll for engine-bound grants make no progress and are killed at the suite's 60 s budget.
Why: the key's use is not scoped to the engine that was created with it — any caller that can reach the service principal can use the key outside that engine's encryption context, and an operator auditing ListGrants cannot tell which engine a grant belongs to or confirm it was retired with the engine.
Fix: CreatePolicyEngine's grant creation (and DeletePolicyEngine's retirement) in the policy-engine handler.
Traces: the three checks above.

Cause 6 of 7 — GetPaymentConnector and ListPaymentConnectors do not mask key-protected fields while the key denies the execution role. Failing check: get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role.
AWS: while the key policy denies the payment manager's execution role kms:Decrypt, GetPaymentConnector still answers 200 with status READY and the key-protected name and description read as the fixed placeholder "[UNAVAILABLE]", and the ListPaymentConnectors row shows that connector id with name "[UNAVAILABLE]" and status READY; lifting the deny makes both read in clear again.
Emulator: the masked reads never appear — the check polls GetPaymentConnector and ListPaymentConnectors for the placeholder and is killed at the suite's 60 s budget, so the emulator keeps answering with whatever it held rather than converging on the masked representation.
Why: the representation AWS uses to say "this field exists but its key is unreachable" is never produced, so a client cannot distinguish an undecryptable field from a missing one, and nothing signals the key-policy problem.
Fix: the payment-connector read path (GetPaymentConnector / ListPaymentConnectors) must consult the execution role's access to the manager's key and substitute the [UNAVAILABLE] placeholder for the fields it cannot decrypt.
Traces: the check above.

Cause 7 of 7 — UpdatePolicy accepts an unparseable Cedar statement. Failing check: update-policy-malformed-statement-in-customer-key-engine-rejected.
AWS: ValidationException (400) with fixed text "When parsing the policy statement, the following errors occurred:\n* unexpected end of input" for a statement missing its closing parenthesis (here 'permit(principal, action, resource is AgentCore::Gateway'), the stored statement stays ACTIVE and unchanged, and a well-formed neighbouring statement still applies.
Emulator: HTTP 202 with status 'UPDATING' — the malformed statement is accepted, replacing the stored definition.
Why: an engine is left holding a policy that cannot be parsed, and the caller is told its authorization change succeeded.
Fix: UpdatePolicy's Cedar statement parsing/validation in the policy handler, ahead of the state write.
Traces: the check above.

## Evidence
Cause 1 — expected ('ValidationException', 'Changing kmsKeyArn is not supported. Once a KMS key is configured on a payment manager, it cannot be changed. To use a different key, delete and recreate the payment manager.'); actual:
  AssertionError: the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'status': 'UPDATING', 'kmsKeyArn': 'arn:aws:kms:<region>:<account>:key/<second-key-id>'}
  AssertionError: the call was expected to be refused but succeeded: {... 'HTTPStatusCode': 202 ..., 'status': 'UPDATING', 'kmsKeyArn': '<second key>'}

Cause 2 — expected ('ValidationException', "The roleArn does not have kms:GenerateDataKey/kms:Decrypt permission on the KMS key. Ensure the role's policy grants these actions on <key arn>"); actual:
  AssertionError: the create was expected to be refused but succeeded: {... 'HTTPStatusCode': 202 ..., 'status': 'CREATING', 'kmsKeyArn': 'arn:aws:kms:<region>:<account>:key/<id>'}

Cause 3 — expected ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key arn>. User: <session arn> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> because no identity-based policy allows the kms:GenerateDataKey action'); actual:
  AssertionError: the request was expected to be refused but created dataset 'sim2real_dskeyed<...>'

Cause 4 — expected: the METADATA_ONLY response has no 'instructions' under evaluatorConfig.llmAsAJudge; actual:
  AssertionError: METADATA_ONLY returned the encrypted instructions

Cause 5 — expected: two grants to bedrock-agentcore.amazonaws.com, each with Constraints.EncryptionContextSubset == {'aws:bedrock-agentcore-policy:policy-engine-arn': <policyEngineArn>}, all allowing Decrypt and one allowing Encrypt/Decrypt/GenerateDataKey, all retired after DeletePolicyEngine; actual:
  AssertionError: 1 of 1 grant(s) to bedrock-agentcore.amazonaws.com are not constrained to the engine's encryption context
  Error: Check timed out after 60.0s   (policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete, polling for engine-bound grants)
  Error: Check timed out after 60.0s   (policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete, polling for two engine-scoped grants)

Cause 6 — expected: (status, name, description) == ('READY', '[UNAVAILABLE]', '[UNAVAILABLE]') from GetPaymentConnector and name '[UNAVAILABLE]' in the ListPaymentConnectors row while the deny is in force; actual:
  Error: Check timed out after 60.0s   (the masked read never converges)

Cause 7 — expected ('ValidationException', 'When parsing the policy statement, the following errors occurred:\n* unexpected end of input'); actual:
  AssertionError: UpdatePolicy accepted an unclosed Cedar statement, answering 'UPDATING'

Ids, ARNs and timestamps above are per-run values; the statuses, codes and message wording are the requirement.

## Steps to Reproduce
Cause 1: CreatePaymentManager with key A, wait for READY, then UpdatePaymentManager with kmsKeyArn = key B — it answers 202/UPDATING instead of ValidationException, and GetPaymentManager reports key B.
Cause 2: create a role whose policy does NOT grant kms:GenerateDataKey/kms:Decrypt on key K, then CreatePaymentManager(roleArn=that role, kmsKeyArn=K) — it is accepted.
Cause 3: assume a role holding only kms:Decrypt and kms:DescribeKey on key K and call CreateDataset(kmsKeyArn=K) — a dataset is created.
Cause 4: create an evaluator with llmAsAJudge instructions under a customer key, then GetEvaluator(includedData='METADATA_ONLY') as a caller without kms:Decrypt — the instructions are returned.
Cause 5: CreatePolicyEngine(encryptionKeyArn=K) on a fresh key, wait for ACTIVE, then ListGrants on K — one grant to bedrock-agentcore.amazonaws.com with no EncryptionContextSubset naming the engine ARN.
Cause 6: create a payment manager + connector under key K, then put a key policy denying the manager's execution role kms:Decrypt, and poll GetPaymentConnector/ListPaymentConnectors — the fields never read '[UNAVAILABLE]'.
Cause 7: UpdatePolicy(definition={'cedar': {'statement': 'permit(principal, action, resource is AgentCore::Gateway'}}, validationMode='IGNORE_ALL_FINDINGS') — answered 202/UPDATING.
