Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.update-payment-manager-second-cmk-rejected bedrock-agentcore-control__kms.update-payment-manager-second-key-rejected bedrock-agentcore-control__kms.create-payment-manager-key-not-granted-to-role-rejected bedrock-agentcore-control__kms.create-dataset-caller-without-generate-data-key-rejected-until-granted bedrock-agentcore-control__kms.get-cmk-evaluator-all-data-without-caller-decrypt-denied bedrock-agentcore-control__kms.get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role bedrock-agentcore-control__kms.policy-engine-customer-key-grant-retired-on-delete bedrock-agentcore-control__kms.policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete bedrock-agentcore-control__kms.policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete bedrock-agentcore-control__kms.update-policy-malformed-statement-in-customer-key-engine-rejected
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-second-cmk-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was accepted: {answer!r}")
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-second-key-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: bedrock-agentcore-control__kms.create-payment-manager-key-not-granted-to-role-rejected|_create_expecting_refusal#14|AssertionError|raise AssertionError(f"the create was expected to be refused but succeeded: {made!r}")
Issue-Key: bedrock-agentcore-control__kms.create-dataset-caller-without-generate-data-key-rejected-until-granted|_refusal#28|AssertionError|raise AssertionError(f"the request was expected to be refused but created dataset {made.get('datasetId')!r}")
Issue-Key: bedrock-agentcore-control__kms.get-cmk-evaluator-all-data-without-caller-decrypt-denied|run#19|AssertionError|assert "instructions" not in shown, "METADATA_ONLY returned the encrypted instructions"
Issue-Key: bedrock-agentcore-control__kms.get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role|_converged#26|Timeout|got = read()
Issue-Key: bedrock-agentcore-control__kms.policy-engine-customer-key-grant-retired-on-delete|run#22|AssertionError|assert unscoped == [], (
Issue-Key: bedrock-agentcore-control__kms.policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete|_grants_covering#14|Timeout|time.sleep(2)
Issue-Key: bedrock-agentcore-control__kms.policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete|_wait#13|Timeout|time.sleep(2)
Issue-Key: bedrock-agentcore-control__kms.update-policy-malformed-statement-in-customer-key-engine-rejected|run#24|AssertionError|raise AssertionError(f"UpdatePolicy accepted an unclosed Cedar statement, answering {made.get('status')!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agentcore-control__kms: 7 net-new causes — customer-key requests AWS refuses are still accepted, key-protected fields are served in clear, and the policy-engine grant is unconstrained

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePaymentManager

## Description
Seven causes where the Bedrock AgentCore control plane still does not act on a customer managed key at all: a request AWS refuses is accepted 202, a field AWS withholds is served in clear, or the KMS grant it must hold is not the grant AWS creates. These are NOT refusal-wording divergences (those are filed separately in the same sweep) and none is covered by the open issue 20261223T002948Z-bedrock-agentcore-control-kms-bedrock-agentcore-control-getconfigurationbundleversion-serves-an-earlier-version.md; causes 5 and 6 are the Get-side and grant-constraint siblings of the resolved 20261222T092033Z-bedrock-agentcore-control-kms-listpaymentconnectors-serves-a-connector.md and 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md, which did not close them.

Cause 1 of 7: UpdatePaymentManager does not enforce that kmsKeyArn is immutable.
AWS: Smithy UpdatePaymentManager models ValidationException (client, 400) and answers 202 on success. Recorded behavior: naming a kmsKeyArn other than the one the manager was created with is refused 400 ValidationException 'Changing kmsKeyArn is not supported. Once a KMS key is configured on a payment manager, it cannot be changed. To use a different key, delete and recreate the payment manager.' — the whole message is fixed text, no request value interpolated. The refused update writes nothing: the manager keeps its original kmsKeyArn and the submitted description is absent, while an update that re-states the SAME key still applies.
Emulator: 202 with status UPDATING and the second key echoed in kmsKeyArn, so the key is silently swapped.
Why: a client believes a payment manager's encryption key was rotated when AWS requires delete-and-recreate; its data stays wrapped under a key the response no longer names.
Fix: the UpdatePaymentManager handler's validation (key-change check before any state write).
Traces: bedrock-agentcore-control__kms.update-payment-manager-second-cmk-rejected, bedrock-agentcore-control__kms.update-payment-manager-second-key-rejected

Cause 2 of 7: CreatePaymentManager never checks that the roleArn may use the key.
AWS: Smithy CreatePaymentManager models ValidationException (400). Recorded behavior: a kmsKeyArn the manager's execution role holds no KMS permission on is refused 400 ValidationException 'The roleArn does not have kms:GenerateDataKey/kms:Decrypt permission on the KMS key. Ensure the role's policy grants these actions on <key ARN>' — fixed text plus the request's key ARN — and ListPaymentManagers does not list the refused name; granting the role those actions makes the identical call succeed.
Emulator: 202 with paymentManagerId and status CREATING.
Why: a manager is created whose role can never produce or unwrap a data key, so the failure surfaces later as unreadable payment data instead of at create time.
Fix: the CreatePaymentManager handler's role-to-key authorization check.
Traces: bedrock-agentcore-control__kms.create-payment-manager-key-not-granted-to-role-rejected

Cause 3 of 7: CreateDataset never checks the CALLER's own kms:GenerateDataKey on the key.
AWS: Smithy CreateDataset models AccessDeniedException (client, 403). Recorded behavior: a caller holding kms:Decrypt and kms:DescribeKey but not kms:GenerateDataKey on the key is refused 403 AccessDeniedException 'The caller does not have permission to use the KMS key: <key ARN>. User: <calling principal ARN> is not authorized to perform: kms:GenerateDataKey on resource: <key ARN> because no identity-based policy allows the kms:GenerateDataKey action' (fixed text; the key ARN comes from the request and the principal from the signed caller), no dataset with that name exists afterwards, and the identical call succeeds once the role policy adds kms:GenerateDataKey.
Emulator: 202 with a datasetId and status CREATING.
Why: datasets are created against keys the caller cannot wrap data with, and the client's documented refusal path is dead code.
Fix: the CreateDataset handler's caller-side KMS authorization.
Traces: bedrock-agentcore-control__kms.create-dataset-caller-without-generate-data-key-rejected-until-granted

Cause 4 of 7: GetEvaluator with includedData=METADATA_ONLY returns the key-encrypted members.
AWS: Smithy GetEvaluator takes includedData (enum) and models AccessDeniedException (403). Recorded behavior: under METADATA_ONLY the response carries the evaluator's identity, status and kmsKeyArn but the key-encrypted members of evaluatorConfig (llmAsAJudge.instructions) are absent; only an ALL_DATA read returns them, and ALL_DATA by a caller the key denies kms:Decrypt is refused 403.
Emulator: METADATA_ONLY returns evaluatorConfig.llmAsAJudge.instructions.
Why: the projection a caller without kms:Decrypt is allowed to read leaks the very field the customer key protects.
Fix: the GetEvaluator read projection (includedData handling).
Traces: bedrock-agentcore-control__kms.get-cmk-evaluator-all-data-without-caller-decrypt-denied

Cause 5 of 7: GetPaymentConnector and ListPaymentConnectors do not mask fields the key no longer decrypts.
AWS: Smithy GetPaymentConnector answers 200. Recorded behavior: while the key policy denies the payment manager's execution role kms:Decrypt, GetPaymentConnector still answers 200 with status READY but reports the key-protected name and description as the literal string '[UNAVAILABLE]', and the ListPaymentConnectors row reports its name the same way; lifting the deny makes both read in clear again.
Emulator: keeps serving the clear name and description, so the read never converges on the masked projection and the check exhausts its retries (reported as 'Check timed out after 60.0s').
Why: a connector's key-protected fields stay readable exactly when the key policy says they must not be, and a client that renders '[UNAVAILABLE]' to show a key problem never shows it.
Fix: the GetPaymentConnector / ListPaymentConnectors read paths (decrypt-or-mask on the key-protected members).
Traces: bedrock-agentcore-control__kms.get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role

Cause 6 of 7: a policy engine's KMS grants are not scoped to the engine's encryption context.
AWS: recorded behavior only. An ACTIVE policy engine created with encryptionKeyArn holds two grants to bedrock-agentcore.amazonaws.com on that key whose Constraints.EncryptionContextSubset is exactly {'aws:bedrock-agentcore-policy:policy-engine-arn': <policyEngineArn>} — nothing else in the subset — together allowing Encrypt, Decrypt and GenerateDataKey with every grant allowing Decrypt; DeletePolicyEngine retires all of them, and ListGrants on the key then shows none bound to that engine ARN.
Emulator: one grant to bedrock-agentcore.amazonaws.com with no EncryptionContextSubset constraint ('1 of 1 grant(s) to bedrock-agentcore.amazonaws.com are not constrained to the engine's encryption context'), so the engine-bound grant lookups find nothing and the two grant-lifecycle checks spin until the 60 s cap.
Why: the grant is broader than AWS's — it admits the service to the key for any encryption context, not just this engine — and an auditor cannot confirm an engine's access was scoped or retired.
Fix: the policy-engine KMS grant lifecycle in CreatePolicyEngine / DeletePolicyEngine state (constraint and grant set).
Traces: bedrock-agentcore-control__kms.policy-engine-customer-key-grant-retired-on-delete, bedrock-agentcore-control__kms.policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete, bedrock-agentcore-control__kms.policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete

Cause 7 of 7: UpdatePolicy accepts an unparseable Cedar statement.
AWS: Smithy UpdatePolicy models ValidationException (client, 400) and answers 202 on success. Recorded behavior: a definition.cedar.statement that does not parse (here an unclosed permit(...)) is refused 400 ValidationException 'When parsing the policy statement, the following errors occurred:\n* unexpected end of input' — fixed text for this parse-error class, the bulleted lines naming the parser's findings — even under validationMode IGNORE_ALL_FINDINGS, which waives semantic findings and not a parse failure. Nothing changes: the policy still reads ACTIVE with its previous statement and the key's grant set is unchanged, and a well-formed replacement statement then applies.
Emulator: 202 with status UPDATING, storing the unparseable statement.
Why: a syntactically broken Cedar policy is accepted into an engine that will enforce authorization with it, and the client never learns its statement is malformed.
Fix: the UpdatePolicy handler's Cedar statement parsing/validation (before the state write).
Traces: bedrock-agentcore-control__kms.update-policy-malformed-statement-in-customer-key-engine-rejected

## Evidence
Replay output, per cause:
- update-payment-manager-second-cmk-rejected / update-payment-manager-second-key-rejected: "the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'paymentManagerId': ..., 'status': 'UPDATING', 'kmsKeyArn': 'arn:aws:kms:<region>:<account>:key/<second key>'}"; AWS: 400 ValidationException 'Changing kmsKeyArn is not supported. Once a KMS key is configured on a payment manager, it cannot be changed. To use a different key, delete and recreate the payment manager.'
- create-payment-manager-key-not-granted-to-role-rejected: "the create was expected to be refused but succeeded: {... 'HTTPStatusCode': 202, 'status': 'CREATING', 'kmsKeyArn': ...}"; AWS: 400 ValidationException 'The roleArn does not have kms:GenerateDataKey/kms:Decrypt permission on the KMS key. Ensure the role's policy grants these actions on <key ARN>'.
- create-dataset-caller-without-generate-data-key-rejected-until-granted: "the request was expected to be refused but created dataset '<datasetId>'"; AWS: 403 AccessDeniedException 'The caller does not have permission to use the KMS key: <key>. User: <principal> is not authorized to perform: kms:GenerateDataKey on resource: <key> because no identity-based policy allows the kms:GenerateDataKey action'.
- get-cmk-evaluator-all-data-without-caller-decrypt-denied: 'METADATA_ONLY returned the encrypted instructions'.
- get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role: 'Check timed out after 60.0s' — the read never returns ('READY', '[UNAVAILABLE]', '[UNAVAILABLE]') for (status, name, description).
- policy-engine-customer-key-grant-retired-on-delete: '1 of 1 grant(s) to bedrock-agentcore.amazonaws.com are not constrained to the engine's encryption context'; policy-engine-cmk-grants-bound-to-engine-and-retired-on-delete and policy-engine-cmk-grants-scoped-to-engine-and-retired-on-delete: 'Check timed out after 60.0s' waiting for grants whose Constraints.EncryptionContextSubset is {'aws:bedrock-agentcore-policy:policy-engine-arn': <policyEngineArn>} (two of them, covering Encrypt/Decrypt/GenerateDataKey).
- update-policy-malformed-statement-in-customer-key-engine-rejected: "UpdatePolicy accepted an unclosed Cedar statement, answering 'UPDATING'"; AWS: 400 ValidationException 'When parsing the policy statement, the following errors occurred:\n* unexpected end of input'.

## Steps to Reproduce
1. CreatePaymentManager with kmsKeyArn=A (enabled symmetric key, role granted), wait READY, then UpdatePaymentManager(kmsKeyArn=B, description=...) -> emulator 202 UPDATING with B; AWS 400 ValidationException 'Changing kmsKeyArn is not supported. ...' and the manager keeps A with no description written.
2. Create a key whose policy lets the account's IAM govern it but whose execution role has NO kms:GenerateDataKey/kms:Decrypt, then CreatePaymentManager naming it -> emulator 202 CREATING; AWS 400 ValidationException naming the role's missing actions and the key ARN.
3. Grant a role kms:Decrypt + kms:DescribeKey (not GenerateDataKey) on a key and call CreateDataset(kmsKeyArn=that key) as that role -> emulator 202 with a datasetId; AWS 403 AccessDeniedException, no dataset.
4. CreateEvaluator with llmAsAJudge.instructions and kmsKeyArn, then GetEvaluator(includedData='METADATA_ONLY') -> the emulator's evaluatorConfig.llmAsAJudge still carries instructions; AWS omits it.
5. Create a payment manager + connector under a customer key, kms:PutKeyPolicy denying the manager's execution role kms:Decrypt, then GetPaymentConnector / ListPaymentConnectors -> emulator serves the clear name and description; AWS serves '[UNAVAILABLE]' for both with status READY.
6. CreatePolicyEngine(encryptionKeyArn=key), wait ACTIVE, kms:ListGrants on the key -> the emulator's single grant has no Constraints.EncryptionContextSubset; AWS shows two grants constrained to {'aws:bedrock-agentcore-policy:policy-engine-arn': <policyEngineArn>}, retired on DeletePolicyEngine.
7. CreatePolicy with 'permit(principal, action, resource is AgentCore::Gateway);' then UpdatePolicy with the unclosed 'permit(principal, action, resource is AgentCore::Gateway' (validationMode=IGNORE_ALL_FINDINGS) -> emulator 202 UPDATING; AWS 400 ValidationException with the Cedar parse message and an unchanged stored statement.
