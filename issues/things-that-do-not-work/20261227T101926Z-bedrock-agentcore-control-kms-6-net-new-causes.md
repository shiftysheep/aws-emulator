Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.create-gateway-with-disabled-key-rejected bedrock-agentcore-control__kms.create-gateway-with-pending-deletion-key-rejected bedrock-agentcore-control__kms.create-gateway-with-sign-verify-key-rejected bedrock-agentcore-control__kms.create-payment-manager-asymmetric-key-rejected bedrock-agentcore-control__kms.update-payment-manager-asymmetric-key-rejected bedrock-agentcore-control__kms.create-policy-engine-unknown-key-rejected bedrock-agentcore-control__kms.create-policy-engine-with-asymmetric-key-rejected bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected-until-enabled bedrock-agentcore-control__kms.create-policy-engine-cmk-without-caller-kms-permission-denied bedrock-agentcore-control__kms.delete-policy-rejected-while-engine-key-denies-caller-until-restored bedrock-agentcore-control__kms.policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served bedrock-agentcore-control__kms.payment-manager-create-rejected-when-key-denies-caller-via-service bedrock-agentcore-control__kms.update-payment-manager-cmk-denied-via-service-rejected bedrock-agentcore-control__kms.update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt
Issue-Key: bedrock-agentcore-control__kms.create-gateway-with-disabled-key-rejected|run#8|AssertionError|assert (code, _reason(message, key_arn)) == (
Issue-Key: bedrock-agentcore-control__kms.create-gateway-with-pending-deletion-key-rejected|run#9|AssertionError|assert (code, _reason(message, doomed_arn)) == (
Issue-Key: bedrock-agentcore-control__kms.create-gateway-with-sign-verify-key-rejected|run#8|AssertionError|assert (code, _reason(message, signing_arn)) == (
Issue-Key: bedrock-agentcore-control__kms.create-payment-manager-asymmetric-key-rejected|run#16|AssertionError|assert message == expected, f"the asymmetric key gave message {message!r}"
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-asymmetric-key-rejected|run#14|AssertionError|assert message == expected, f"the asymmetric key gave message {message!r}"
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-unknown-key-rejected|run#17|AssertionError|assert got == expected, f"expected {expected!r}, got {got!r}"
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-with-asymmetric-key-rejected|run#5|AssertionError|assert got == ("ValidationException", _NOT_SYMMETRIC), (
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected|run#8|AssertionError|assert (code, message) == ("ValidationException",
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-with-disabled-key-rejected-until-enabled|run#11|AssertionError|assert got == ("ValidationException", _UNUSABLE), (
Issue-Key: bedrock-agentcore-control__kms.create-policy-engine-cmk-without-caller-kms-permission-denied|run#15|AssertionError|assert got == ("AccessDeniedException", _KMS_DENIED), (
Issue-Key: bedrock-agentcore-control__kms.delete-policy-rejected-while-engine-key-denies-caller-until-restored|run#22|AssertionError|assert got == denial, f"GetPolicy under the denied key answered {got!r}, expected {denial!r}"
Issue-Key: bedrock-agentcore-control__kms.policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served|run#26|AssertionError|assert engine_read == denied, f"GetPolicyEngine under the shut key answered {engine_read!r}"
Issue-Key: bedrock-agentcore-control__kms.payment-manager-create-rejected-when-key-denies-caller-via-service|run#17|AssertionError|assert (code, message) == denied, f"the forwarded-use deny produced {(code, message)!r}"
Issue-Key: bedrock-agentcore-control__kms.update-payment-manager-cmk-denied-via-service-rejected|run#17|AssertionError|assert refused == expected, f"update with a denied key answered {refused!r}"
Issue-Key: bedrock-agentcore-control__kms.update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt|run#17|AssertionError|assert (code, message.split(" User: ", 1)[0]) == ("AccessDeniedException", old_lead), (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: 950c744759884d531fedc428da4d427cc07697e8

# bedrock-agentcore-control__kms: 6 net-new causes — every KMS-key refusal is reported with the wrong error code or the wrong message text (CreateGateway, CreatePolicyEngine, Create/UpdatePaymentManager, UpdateEvaluator)

> _Note: this issue was identified against the code base at commit `950c744759884d531fedc428da4d427cc07697e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePolicyEngine

## Description
SIX net-new root causes under this service heading. All of them are the SAME kind of defect in different handlers — the refusal of a customer managed key carries an error code or an error message that is not the one AWS words for that class — but each handler words its own class, so each must be closed separately. Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol): every operation below models both AccessDeniedException (403) and ValidationException (400), so the code itself is a choice the handler makes.

Cause 1 of 6 — CreateGateway refuses a key KMS itself cannot use with ValidationException and a generic sentence, instead of AccessDeniedException carrying KMS's own reason naming the key. Failing checks: create-gateway-with-disabled-key-rejected, create-gateway-with-pending-deletion-key-rejected, create-gateway-with-sign-verify-key-rejected.
AWS: AccessDeniedException (403), message = the KMS reason, with the request's kmsKeyArn as the leading value and the SDK's " (Service: Kms, ...)" trailer after it: fixed text "<key ARN> is disabled." for a disabled key, "<key ARN> is pending deletion." for a key scheduled for deletion, "<key ARN> key usage is SIGN_VERIFY which is not valid for GenerateDataKey." for an asymmetric signing key (SIGN_VERIFY is that key's own KeyUsage).
Emulator: 400 ValidationException, message "The specified KMS key is in an invalid state" for the disabled and the pending-deletion key, and "Only symmetric KMS keys are supported" for the SIGN_VERIFY key — no key named, no reason given.
Why: a client branching on AccessDeniedException (a permissions/key problem to escalate) versus ValidationException (a malformed request to fix) takes the wrong branch, and an operator holding several keys cannot tell which key was refused or why.
Fix: CreateGateway's kmsKeyArn validation in the gateway handler — surface the KMS refusal as AccessDeniedException with KMS's reason rather than mapping every key fault onto one ValidationException string.
Traces: the three checks above.

Cause 2 of 6 — CreatePaymentManager and UpdatePaymentManager refuse an asymmetric key with the right code but the wrong message. Failing checks: create-payment-manager-asymmetric-key-rejected, update-payment-manager-asymmetric-key-rejected.
AWS: AccessDeniedException, message fixed text "KMS key must use SYMMETRIC_DEFAULT key spec. Found: <KeySpec>", where <KeySpec> is the named key's own KeySpec (RSA_2048 in these recordings).
Emulator: AccessDeniedException with message "Only symmetric KMS keys are supported" — the required spec and the offending spec are both missing.
Why: the message is the only place that tells a caller which key spec it supplied and which one is required; a client cannot report back what to change.
Fix: the payments handler's kmsKeyArn validation for both create and update.
Traces: the two checks above.

Cause 3 of 6 — CreatePolicyEngine's ValidationException messages for a key fault are all reworded. Failing checks: create-policy-engine-unknown-key-rejected, create-policy-engine-with-asymmetric-key-rejected, create-policy-engine-with-disabled-key-rejected, create-policy-engine-with-disabled-key-rejected-until-enabled.
AWS: ValidationException (400) with one fixed sentence per class, naming no per-run value: an encryptionKeyArn naming no key → "The specified KMS key was not found. Verify the encryptionKeyArn is correct."; an asymmetric key → "KMS key must be symmetric (SYMMETRIC_DEFAULT)"; a disabled key → "KMS key is in Disabled state, must be Enabled" (the state is the key's own KeyState).
Emulator: ValidationException with "The KMS key was not found: <key ARN> does not exist", "Only symmetric KMS keys are supported" and "The specified KMS key is in an invalid state" respectively.
Why: a client matching on the documented sentence (or showing it to a user) does not recognise the refusal, and the disabled-key text does not say which state the key is in, so the caller is not told that enabling the key makes the identical request succeed.
Fix: CreatePolicyEngine's encryptionKeyArn validation in the policy-engine handler.
Traces: the four checks above.

Cause 4 of 6 — policy-engine operations under a key whose policy denies the caller forward KMS's raw IAM denial instead of the service's own access-denied sentence. Failing checks: create-policy-engine-cmk-without-caller-kms-permission-denied, delete-policy-rejected-while-engine-key-denies-caller-until-restored, policy-engine-full-reads-rejected-while-key-denies-caller-summaries-served.
AWS: AccessDeniedException, message fixed text "Access denied for the specified KMS key. Verify the key policy grants the required permissions." — no key ARN, no principal, no KMS action (the same sentence for CreatePolicyEngine, GetPolicy/DeletePolicy and GetPolicyEngine; ListPolicies wraps that same sentence in "Policies in the list cannot be decrypted, because the encryption key cannot be accessed: ...\nUse `ListPolicySummaries` instead to omit fields which potentially contain sensitive information.").
Emulator: AccessDeniedException whose message is KMS's own denial, e.g. "The caller does not have permission to use the KMS key: <key ARN>. User: <principal ARN> is not authorized to perform: kms:CreateGrant on resource: <key ARN> because no identity-based policy allows the kms:CreateGrant action" / "... kms:Decrypt ... with an explicit deny in a resource-based policy".
Why: the wording differs from the service's own class and it leaks the key ARN, the calling principal and the KMS action to a caller AWS tells nothing of; clients matching the documented text do not recognise the denial.
Fix: the policy-engine handler's KMS error mapping — translate the KMS refusal into the service's single access-denied sentence (and the ListPolicies wrapper) instead of passing KMS's message through.
Traces: the three checks above.

Cause 5 of 6 — payment-manager create and update forward the same raw KMS denial where AWS words two distinct sentences. Failing checks: payment-manager-create-rejected-when-key-denies-caller-via-service, update-payment-manager-cmk-denied-via-service-rejected.
AWS: AccessDeniedException. CreatePaymentManager: fixed text "Cannot access or validate KMS key: <key ARN> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access." UpdatePaymentManager: fixed text "Caller does not have required KMS permissions on key: <key ARN> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access." In both the only variable part is the request's kmsKeyArn.
Emulator: AccessDeniedException carrying KMS's own text, "The caller does not have permission to use the KMS key: <key ARN>. User: <principal ARN> is not authorized to perform: kms:GenerateDataKey on resource: <key ARN> with an explicit deny in a resource-based policy" for both operations.
Why: a client cannot distinguish the create-time class from the update-time class, and neither message names the policy kinds AWS points the operator at.
Fix: the payments handler's KMS error mapping for CreatePaymentManager and UpdatePaymentManager.
Traces: the two checks above.

Cause 6 of 6 — UpdateEvaluator's refusal when the OLD key denies Decrypt does not lead with AWS's sentence. Failing check: update-evaluator-key-rotation-rejected-while-old-key-denies-decrypt.
AWS: AccessDeniedException whose message text ahead of " User: " is exactly "The caller does not have permission to use the KMS key: <old key ARN>." — fixed text with the evaluator's current (old) key ARN; the remainder names the calling principal and the request ids.
Emulator: AccessDeniedException that does name the old key, but the text ahead of " User: " is not that sentence (the check normalises on that split and the comparison fails), so the refusal's leading clause diverges.
Why: a client that reads the leading clause to learn which key blocked the rotation is given a different sentence, and cannot tell the old-key denial from a new-key denial.
Fix: UpdateEvaluator's key-rotation validation and its KMS error mapping in the evaluator handler.
Traces: the check above.

## Evidence
Cause 1 — expected ('AccessDeniedException', '<key> is disabled.') / ('AccessDeniedException', '<key> is pending deletion.') / ('AccessDeniedException', '<key> key usage is SIGN_VERIFY which is not valid for GenerateDataKey.'); actual:
  AssertionError: refusal 'ValidationException': 'The specified KMS key is in an invalid state'   (disabled)
  AssertionError: refusal 'ValidationException': 'The specified KMS key is in an invalid state'   (pending deletion)
  AssertionError: refusal 'ValidationException': 'Only symmetric KMS keys are supported'          (SIGN_VERIFY)

Cause 2 — expected message 'KMS key must use SYMMETRIC_DEFAULT key spec. Found: RSA_2048'; actual:
  AssertionError: the asymmetric key gave message 'Only symmetric KMS keys are supported'   (create and update)

Cause 3 — actual:
  AssertionError: expected ('ValidationException', 'The specified KMS key was not found. Verify the encryptionKeyArn is correct.'), got ('ValidationException', 'The KMS key was not found: arn:aws:kms:<region>:<account>:key/<id> does not exist')
  AssertionError: an RSA_2048 key gave ('ValidationException', 'Only symmetric KMS keys are supported'), expected ('ValidationException', 'KMS key must be symmetric (SYMMETRIC_DEFAULT)')
  AssertionError: a disabled key gave ('ValidationException', 'The specified KMS key is in an invalid state'), expected ('ValidationException', 'KMS key is in Disabled state, must be Enabled')

Cause 4 — actual:
  AssertionError: the caller without KMS permission got ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key arn>. User: <assumed-role arn> is not authorized to perform: kms:CreateGrant on resource: <key arn> because no identity-based policy allows the kms:CreateGrant action'), expected ('AccessDeniedException', 'Access denied for the specified KMS key. Verify the key policy grants the required permissions.')
  AssertionError: GetPolicy under the denied key answered ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key arn>. ... kms:Decrypt ... with an explicit deny in a resource-based policy'), expected ('AccessDeniedException', 'Access denied for the specified KMS key. Verify the key policy grants the required permissions.')
  AssertionError: GetPolicyEngine under the shut key answered ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key arn>. ... kms:Decrypt ... with an explicit deny in a resource-based policy')

Cause 5 — actual:
  AssertionError: the forwarded-use deny produced ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key arn>. ... kms:GenerateDataKey ... with an explicit deny in a resource-based policy'), expected ('AccessDeniedException', 'Cannot access or validate KMS key: <key arn> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access.')
  AssertionError: update with a denied key answered ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key arn>. ... kms:GenerateDataKey ...'), expected ('AccessDeniedException', 'Caller does not have required KMS permissions on key: <key arn> A policy, such as a key policy, a resource control policy (RCP) or a service control policy (SCP), explicitly denied access.')

Cause 6 — expected ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <old key arn>.' as the text before ' User: '); actual:
  AssertionError: rotation under the old key's deny gave 'AccessDeniedException', naming the old key

In every quoted message the key ARNs, principal ARNs, key ids and request ids are per-run values that fill the template; the surrounding wording is the requirement.

## Steps to Reproduce
Cause 1: create a SYMMETRIC_DEFAULT key, DisableKey it, then CreateGateway with that kmsKeyArn (repeat with a key under ScheduleKeyDeletion, and with an ECC_NIST_P256 SIGN_VERIFY key); read the error code and message.
Cause 2: CreatePaymentManager (then UpdatePaymentManager on a keyless manager) with an RSA_2048 kmsKeyArn; read the message.
Cause 3: CreatePolicyEngine with (a) an encryptionKeyArn for a key that does not exist, (b) an RSA_2048 key, (c) a disabled key; read code and message for each.
Cause 4: put a key policy that denies the caller kms:CreateGrant/kms:Decrypt, then CreatePolicyEngine with it, and GetPolicy/DeletePolicy/GetPolicyEngine/ListPolicies on an engine already using it.
Cause 5: put a key policy denying the forwarded use, then CreatePaymentManager with that key, and UpdatePaymentManager adding it to an existing manager.
Cause 6: create an evaluator under key A, deny the caller kms:Decrypt on A, then UpdateEvaluator with kmsKeyArn = key B and read the text before ' User: '.
