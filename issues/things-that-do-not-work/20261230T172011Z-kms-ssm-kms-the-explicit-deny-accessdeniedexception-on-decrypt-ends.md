Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__ssm.ssm-securestring-parameter-is-encrypted-at-rest-and-decrypts-only-with-permission
Issue-Key: kms__ssm.ssm-securestring-parameter-is-encrypted-at-rest-and-decrypts-only-with-permission|run#47|AssertionError|assert direct == ("AccessDeniedException", expected_kms_message), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.ssm#AmazonSSM
Issue-Commit: 2854cd555f57cc45b761ac157983546644c1b52e

# kms: the explicit-deny AccessDeniedException on Decrypt ends the denial sentence with a period AWS does not emit

> _Note: this issue was identified against the code base at commit `2854cd555f57cc45b761ac157983546644c1b52e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Decrypt

## Description
One cause.

Cause 1 of 1: the AccessDeniedException message the emulator serves when a KMS key policy's explicit Deny refuses kms:Decrypt ends with a trailing '.', which real AWS does not emit. Failing check: kms__ssm.ssm-securestring-parameter-is-encrypted-at-rest-and-decrypts-only-with-permission.

Related already-open issue, which does NOT cover this check: 20261230T143004Z-kms-secretsmanager-kms-explicit-deny-accessdeniedexception-message-carries-a-trailing.md reports the same trailing-period defect observed on GenerateDataKey/Encrypt from the kms__secretsmanager check. This filing is the Decrypt-path occurrence, grounded in a different failing check that is not listed on that issue; if one formatter serves all of them, closing it closes this too, but the replay key here is only carried by this issue.

AWS: AccessDeniedException is not a modeled error on Decrypt — Smithy (services/service-com-amazonaws-kms-trentservice, operation Decrypt) lists only DependencyTimeoutException, DisabledException, DryRunOperationException, IncorrectKeyException, InvalidCiphertextException, InvalidGrantTokenException, InvalidKeyUsageException, KeyUnavailableException, KMSInternalException, KMSInvalidStateException and NotFoundException, so the authorization refusal is raised by the authorization layer and its wording is recorded behavior only. The recorded AWS message for a refusal attributed to an explicit Deny in a resource-based (key) policy is, with NO terminating punctuation:

    User: <caller-arn> is not authorized to perform: kms:Decrypt on resource: <key-arn> with an explicit deny in a resource-based policy

Fixed text: "User: ", " is not authorized to perform: ", " on resource: ", " with an explicit deny in a resource-based policy". Variable parts come from the request and from state: <caller-arn> is the calling principal's ARN (for an assumed-role session, the arn:aws:sts::<account>:assumed-role/<role-name>/<session-name> form sts:GetCallerIdentity returns), the action is the IAM action of the operation being refused (kms:Decrypt here), and <key-arn> is the ARN of the CMK that encrypted the ciphertext. The account id, role name, session name and key id in the replay output are one run's values filling that template, not part of it. The sentence terminates at "policy" — AWS appends no '.'.

Emulator: the refusal itself, the HTTP status and the error code (AccessDeniedException) are correct, and the message body is correct up to its last character, but the emulator appends a '.' so the served message reads "... with an explicit deny in a resource-based policy." instead of "... with an explicit deny in a resource-based policy". The replay shows the expected and actual strings differing only in that final character.

Why: because AWS returns the same AccessDeniedException code for an explicit Deny and for a merely-missing permission, callers distinguish the two by matching the message text — a suffix or equality match on "...with an explicit deny in a resource-based policy". Against the emulator that match never succeeds, so deny-attribution logic, policy-debugging tooling and incident triage that correctly classifies the refusal against AWS silently misclassifies it here; the same text is also what SSM relays to a GetParameter(WithDecryption=True) caller, so the mislabelled sentence propagates out of KMS.

Fix: the KMS authorization-denial message formatter that renders the explicit-deny AccessDeniedException (the shared refusal/serializer path used by the cryptographic operations' handlers, not per-operation handler logic) must not terminate the sentence with a period.

Traces: kms__ssm.ssm-securestring-parameter-is-encrypted-at-rest-and-decrypts-only-with-permission — after a Deny statement is added to the CMK's key policy, SSM GetParameter(WithDecryption=True) by the denied role is correctly refused and the relayed substring assertion passes, but the direct kms:Decrypt on the same ciphertext fails the exact-message assertion on the trailing period.

## Evidence
Check: kms__ssm.ssm-securestring-parameter-is-encrypted-at-rest-and-decrypts-only-with-permission
Verdict: mismatch

AssertionError: the same role calling kms:Decrypt directly on the same ciphertext must also be refused, which is what locates the denial in the key policy;
  got      ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.')
  expected ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy')

The only difference is the trailing '.' the emulator appends. Error.Code (AccessDeniedException) and the HTTP status match AWS. The account id, assumed-role ARN, session name and key id shown are that run's values filling the message template, not requirements.

Smithy: Decrypt declares no AccessDeniedException (errors: DependencyTimeoutException, DisabledException, DryRunOperationException, IncorrectKeyException, InvalidCiphertextException, InvalidGrantTokenException, InvalidKeyUsageException, KeyUnavailableException, KMSInternalException, KMSInvalidStateException, NotFoundException), so the refusal comes from the authorization layer and its text is recorded behavior only.

## Steps to Reproduce
1. kms:CreateKey a SYMMETRIC_DEFAULT ENCRYPT_DECRYPT CMK; note its KeyId and Arn and read its default key policy with GetKeyPolicy.
2. ssm:PutParameter a SecureString parameter with KeyId set to that CMK; read it back with GetParameter(WithDecryption=False) and base64-decode the ciphertext bytes.
3. Create an IAM role whose identity policy allows ssm:GetParameter and kms:Decrypt, and assume it (sts:AssumeRole) to obtain a second principal in the same account.
4. kms:PutKeyPolicy with the default policy plus a statement denying kms:Decrypt to that role's principal (Effect Deny, Resource "*").
5. As the assumed role, call kms:Decrypt(CiphertextBlob=<the decoded bytes>, EncryptionContext={"PARAMETER_ARN": <parameter-arn>}).
6. The call is refused AccessDeniedException (correct). Compare Error.Message to AWS's explicit-deny sentence: observed it ends "...with an explicit deny in a resource-based policy."; AWS ends it "...with an explicit deny in a resource-based policy" with no period.
7. The same trailing period appears in the text SSM relays for ssm:GetParameter(Name=<name>, WithDecryption=True) by the denied role.
