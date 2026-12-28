Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.create-gateway-with-disabled-key-rejected bedrock-agentcore-control__kms.create-gateway-with-pending-deletion-key-rejected bedrock-agentcore-control__kms.create-gateway-with-sign-verify-key-rejected bedrock-agentcore-control__kms.create-payment-manager-asymmetric-key-rejected bedrock-agentcore-control__kms.update-payment-manager-asymmetric-key-rejected bedrock-agentcore-control__kms.payment-manager-create-rejected-when-key-denies-caller-via-service bedrock-agentcore-control__kms.update-payment-manager-cmk-denied-via-service-rejected bedrock-agentcore-control__kms.create-policy-engine-unknown-key-rejected bedrock-agentcore-control__kms.create-policy-engine-with-asymmetric-key-rejected bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected-until-enabled bedrock-agentcore-control__kms.create-policy-engine-cmk-without-caller-kms-permission-denied bedrock-agentcore-control__kms.policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served bedrock-agentcore-control__kms.delete-policy-rejected-while-engine-key-denies-caller-until-restored bedrock-agentcore-control__kms.update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt
Issue-Key: bedrock-agentcore-control__kms.create-gateway-with-disabled-key-rejected|run#8|AssertionError|assert (code, _reason(message, key_arn)) == (
Issue-Key: bedrock-agentcore-control__kms.create-gateway-with-pending-deletion-key-rejected|run#9|AssertionError|assert (code, _reason(message, doomed_arn)) == (
Issue-Key: bedrock-agentcore-control__kms.create-gateway-with-sign-verify-key-rejected|run#8|AssertionError|assert (code, _reason(message, signing_arn)) == (
Issue-Key: bedrock-agentcore-control__kms.create-payment-manager-asymmetric-key-rejected|run#16|AssertionError|assert message == expected, f"the asymmetric key gave message {message!r}"
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-asymmetric-key-rejected|run#14|AssertionError|assert message == expected, f"the asymmetric key gave message {message!r}"
Issue-Key: bedrock-agentcore-control__kms.payment-manager-create-rejected-when-key-denies-caller-via-service|run#17|AssertionError|assert (code, message) == denied, f"the forwarded-use deny produced {(code, message)!r}"
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-cmk-denied-via-service-rejected|run#17|AssertionError|assert refused == expected, f"update with a denied key answered {refused!r}"
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-unknown-key-rejected|run#17|AssertionError|assert got == expected, f"expected {expected!r}, got {got!r}"
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-with-asymmetric-key-rejected|run#5|AssertionError|assert got == ("ValidationException", _NOT_SYMMETRIC), (
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected|run#8|AssertionError|assert (code, message) == ("ValidationException",
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected-until-enabled|run#11|AssertionError|assert got == ("ValidationException", _UNUSABLE), (
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-cmk-without-caller-kms-permission-denied|run#15|AssertionError|assert got == ("AccessDeniedException", _KMS_DENIED), (
Issue-Key: bedrock-agentcore-control__kms.policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served|run#26|AssertionError|assert engine_read == denied, f"GetPolicyEngine under the shut key answered {engine_read!r}"
Issue-Key: bedrock-agentcore-control__kms.delete-policy-rejected-while-engine-key-denies-caller-until-restored|run#22|AssertionError|assert got == denial, f"GetPolicy under the denied key answered {got!r}, expected {denial!r}"
Issue-Key: bedrock-agentcore-control__kms.update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt|run#17|AssertionError|assert (code, message.split(" User: ", 1)[0]) == ("AccessDeniedException", old_lead), (
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agentcore-control__kms: 6 net-new causes — every customer-key refusal is emulator-worded (wrong error class on CreateGateway, wrong text on the payment-manager, policy-engine and evaluator paths)

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGateway

## Description
REOPENS 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md: its fix left the call refused. That issue's fix added the missing KMS checks, so these operations now refuse where they used to accept — but each refusal carries an emulator-authored error class and/or message instead of the one AWS returns, so 15 checks still fail on the refusal they now get. Six distinct causes follow, grouped by the handler whose refusal must change.

Cause 1 of 6: CreateGateway refuses an unusable kmsKeyArn with its own ValidationException instead of relaying KMS's reason as AccessDeniedException.
AWS: Smithy (bedrock-agentcore-control) CreateGateway models AccessDeniedException (client, 403) and ValidationException (client, 400). Recorded behavior: an unusable gateway key is refused 403 AccessDeniedException whose message is the KMS reason relayed verbatim, followed by KMS's transport trailer ' (Service: Kms, ...)' which holds the per-call request id. The reason is fixed text per key class with the request's key ARN substituted: '<key ARN> is disabled.', '<key ARN> is pending deletion.', and '<key ARN> key usage is SIGN_VERIFY which is not valid for GenerateDataKey.' The gateway is not listed afterwards, and the identical request naming an enabled symmetric key succeeds.
Emulator: 400 ValidationException 'The specified KMS key is in an invalid state' for the disabled and the pending-deletion key, and 400 ValidationException 'Only symmetric KMS keys are supported' for the SIGN_VERIFY key — a different error class, a different status and none of KMS's reason text.
Why: a client that distinguishes a 403 key-authorization failure from a 400 request-validation failure (retry/alert policy, break-glass paths) takes the wrong branch, and the reason naming which key and which key property failed never reaches it.
Fix: the CreateGateway handler's KMS key validation and the error it raises.
Traces: bedrock-agentcore-control__kms.create-gateway-with-disabled-key-rejected, bedrock-agentcore-control__kms.create-gateway-with-pending-deletion-key-rejected, bedrock-agentcore-control__kms.create-gateway-with-sign-verify-key-rejected

Cause 2 of 6: the payment-manager asymmetric-key refusal does not name the key spec it found.
AWS: Smithy CreatePaymentManager / UpdatePaymentManager model AccessDeniedException (403). Recorded behavior: an asymmetric kmsKeyArn is refused 403 AccessDeniedException 'KMS key must use SYMMETRIC_DEFAULT key spec. Found: <KeySpec>' — the sentence is fixed text, '<KeySpec>' is the key's own KeySpec read from KMS state (RSA_2048, ECC_NIST_P256, ...). A refused update leaves the manager READY with no kmsKeyArn and the submitted description unwritten.
Emulator: the right code (AccessDeniedException) with the message 'Only symmetric KMS keys are supported', which states no key spec.
Why: a client cannot report or act on which key spec it supplied, and a message match in its error handling never fires.
Fix: the CreatePaymentManager / UpdatePaymentManager key-spec validation message.
Traces: bedrock-agentcore-control__kms.create-payment-manager-asymmetric-key-rejected, bedrock-agentcore-control__kms.update-payment-manager-asymmetric-key-rejected

Cause 3 of 6: the payment-manager key-policy-deny refusal relays KMS's raw IAM sentence instead of the payments wording.
AWS: recorded behavior with Smithy's AccessDeniedException (403). CreatePaymentManager under a key whose policy denies the forwarded (via-service) use is refused 403 AccessDeniedException 'Cannot access or validate KMS key: <key ARN> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access.'; UpdatePaymentManager in the same situation is refused 403 AccessDeniedException 'Caller does not have required KMS permissions on key: <key ARN> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access.' In both, everything but the key ARN is fixed text, the key ARN comes from the request; the refused manager is not listed and the refused update writes neither kmsKeyArn nor description.
Emulator: AccessDeniedException carrying KMS's own IAM sentence instead — 'The caller does not have permission to use the KMS key: <key ARN>. User: <principal> is not authorized to perform: kms:GenerateDataKey on resource: <key ARN> with an explicit deny in a resource-based policy'.
Why: the payments API's own refusal contract is replaced by a dependency's text, so a client keying on it (or redacting the principal it must not log) mis-handles the deny.
Fix: the CreatePaymentManager / UpdatePaymentManager KMS-authorization error mapping.
Traces: bedrock-agentcore-control__kms.payment-manager-create-rejected-when-key-denies-caller-via-service, bedrock-agentcore-control__kms.update-payment-manager-cmk-denied-via-service-rejected

Cause 4 of 6: CreatePolicyEngine's encryptionKeyArn validation messages are paraphrases.
AWS: Smithy CreatePolicyEngine models ValidationException (client, 400). Recorded behavior, each message wholly fixed text (no request value interpolated): an encryptionKeyArn naming no key -> 400 ValidationException 'The specified KMS key was not found. Verify the encryptionKeyArn is correct.'; an asymmetric key -> 400 ValidationException 'KMS key must be symmetric (SYMMETRIC_DEFAULT)'; a disabled key -> 400 ValidationException 'KMS key is in Disabled state, must be Enabled'. The engine is not listed afterwards and the same request on an enabled symmetric key succeeds.
Emulator: the right class with its own text — 'The KMS key was not found: <key ARN> does not exist', 'Only symmetric KMS keys are supported', 'The specified KMS key is in an invalid state' — and it interpolates the key ARN into a message AWS leaves value-free.
Fix: the CreatePolicyEngine handler's key validation messages.
Traces: bedrock-agentcore-control__kms.create-policy-engine-unknown-key-rejected, bedrock-agentcore-control__kms.create-policy-engine-with-asymmetric-key-rejected, bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected, bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected-until-enabled
Why: a client cannot tell 'no such key' from 'wrong key spec' from 'wrong key state' by the message AWS documents, and an operator reading the refusal is told a different fact than AWS states.

Cause 5 of 6: the policy-engine key-denied refusals relay KMS's IAM sentence instead of the policy-engine wording, and ListPolicies does not wrap it.
AWS: recorded behavior with Smithy's AccessDeniedException (403) on CreatePolicyEngine, GetPolicyEngine, GetPolicy, DeletePolicy and ListPolicies. While the engine's key denies the caller, each full read/write is refused 403 AccessDeniedException 'Access denied for the specified KMS key. Verify the key policy grants the required permissions.' — the whole message is fixed text, naming neither the key nor the principal — and ListPolicies wraps exactly that sentence: 'Policies in the list cannot be decrypted, because the encryption key cannot be accessed: <that message>\nUse `ListPolicySummaries` instead to omit fields which potentially contain sensitive information.'; the summary operations keep answering 200.
Emulator: AccessDeniedException whose message is KMS's raw sentence 'The caller does not have permission to use the KMS key: <key ARN>. User: <principal> is not authorized to perform: kms:Decrypt on resource: <key ARN> with an explicit deny in a resource-based policy' (and kms:CreateGrant / 'because no identity-based policy allows the kms:CreateGrant action' on the create path).
Why: the refusal leaks the key ARN and the calling principal that AWS deliberately omits here, and the documented 'use ListPolicySummaries instead' guidance never reaches the caller.
Fix: the policy-engine KMS-authorization error mapping shared by CreatePolicyEngine / GetPolicyEngine / GetPolicy / DeletePolicy, and the ListPolicies refusal wrapper.
Traces: bedrock-agentcore-control__kms.create-policy-engine-cmk-without-caller-kms-permission-denied, bedrock-agentcore-control__kms.policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served, bedrock-agentcore-control__kms.delete-policy-rejected-while-engine-key-denies-caller-until-restored

Cause 6 of 6: the UpdateEvaluator key-rotation refusal head is not AWS's sentence.
AWS: Smithy UpdateEvaluator models AccessDeniedException (403). Recorded behavior: rotating an evaluator onto a new key while the OLD key denies the caller kms:Decrypt is refused 403 AccessDeniedException whose message head — everything before ' User: ' — is exactly 'The caller does not have permission to use the KMS key: <old key ARN>.' (fixed text plus the evaluator's current key ARN taken from state), the remainder naming the calling principal and the request id; the evaluator stays ACTIVE on its old key, and once the deny is lifted the identical rotation applies.
Emulator: AccessDeniedException naming the old key, but its message head differs from that sentence.
Why: a client that matches the documented head to decide 'the old key is the blocker' cannot, and the rotation retry loop it drives never terminates.
Fix: the UpdateEvaluator key-rotation authorization error message.
Traces: bedrock-agentcore-control__kms.update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt

## Evidence
Replay output, per cause (status/code/message as served by the emulator vs AWS):
- create-gateway-with-disabled-key-rejected / create-gateway-with-pending-deletion-key-rejected: "refusal 'ValidationException': 'The specified KMS key is in an invalid state'"; AWS: ('AccessDeniedException', '<key> is disabled.' / '<key> is pending deletion.').
- create-gateway-with-sign-verify-key-rejected: "refusal 'ValidationException': 'Only symmetric KMS keys are supported'"; AWS: ('AccessDeniedException', '<key> key usage is SIGN_VERIFY which is not valid for GenerateDataKey.').
- create-payment-manager-asymmetric-key-rejected / update-payment-manager-asymmetric-key-rejected: "the asymmetric key gave message 'Only symmetric KMS keys are supported'"; AWS: 'KMS key must use SYMMETRIC_DEFAULT key spec. Found: <KeySpec>'.
- payment-manager-create-rejected-when-key-denies-caller-via-service: emulator ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key>. User: <principal> is not authorized to perform: kms:GenerateDataKey on resource: <key> with an explicit deny in a resource-based policy'); AWS ('AccessDeniedException', 'Cannot access or validate KMS key: <key> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access.').
- update-payment-manager-cmk-denied-via-service-rejected: same emulator sentence; AWS ('AccessDeniedException', 'Caller does not have required KMS permissions on key: <key> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access.').
- create-policy-engine-unknown-key-rejected: "expected ('ValidationException', 'The specified KMS key was not found. Verify the encryptionKeyArn is correct.'), got ('ValidationException', 'The KMS key was not found: <key> does not exist')".
- create-policy-engine-with-asymmetric-key-rejected: "an RSA_2048 key gave ('ValidationException', 'Only symmetric KMS keys are supported'), expected ('ValidationException', 'KMS key must be symmetric (SYMMETRIC_DEFAULT)')".
- create-policy-engine-with-disabled-key-rejected[-until-enabled]: "a disabled key gave ('ValidationException', 'The specified KMS key is in an invalid state'), expected ('ValidationException', 'KMS key is in Disabled state, must be Enabled')".
- create-policy-engine-cmk-without-caller-kms-permission-denied / policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served / delete-policy-rejected-while-engine-key-denies-caller-until-restored: emulator answers the raw KMS IAM sentence ('... is not authorized to perform: kms:CreateGrant / kms:Decrypt on resource: <key> ...'); AWS answers ('AccessDeniedException', 'Access denied for the specified KMS key. Verify the key policy grants the required permissions.').
- update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt: "rotation under the old key's deny gave 'AccessDeniedException', naming the old key" — the head before ' User: ' is not 'The caller does not have permission to use the KMS key: <old key ARN>.'

## Steps to Reproduce
1. kms:CreateKey a symmetric key, then kms:DisableKey (or kms:ScheduleKeyDeletion, or create one with KeySpec=ECC_NIST_P256/KeyUsage=SIGN_VERIFY).
2. bedrock-agentcore-control CreateGateway with roleArn + that kmsKeyArn -> emulator 400 ValidationException 'The specified KMS key is in an invalid state' / 'Only symmetric KMS keys are supported'; AWS 403 AccessDeniedException relaying KMS's reason ('<key> is disabled.' etc.).
3. CreatePaymentManager / UpdatePaymentManager naming an RSA_2048 key -> message 'Only symmetric KMS keys are supported'; AWS 'KMS key must use SYMMETRIC_DEFAULT key spec. Found: RSA_2048'.
4. kms:PutKeyPolicy denying the service's forwarded use (or the caller) of an enabled symmetric key, then CreatePaymentManager / UpdatePaymentManager on it -> emulator relays KMS's 'User: ... is not authorized to perform: kms:GenerateDataKey ...'; AWS answers the payments wording above.
5. CreatePolicyEngine with (a) an encryptionKeyArn naming no key, (b) an RSA key, (c) a disabled key -> compare each ValidationException message with AWS's three fixed sentences.
6. Create a policy engine on an enabled key, kms:PutKeyPolicy denying the caller kms:Decrypt, then GetPolicyEngine / GetPolicy / DeletePolicy / ListPolicies -> emulator relays KMS's sentence; AWS answers 'Access denied for the specified KMS key. Verify the key policy grants the required permissions.' (ListPolicies wrapping it with the ListPolicySummaries guidance).
7. Create an evaluator on key A, deny the caller kms:Decrypt on A, UpdateEvaluator(kmsKeyArn=B) -> compare the message head before ' User: ' with 'The caller does not have permission to use the KMS key: <A>.'
