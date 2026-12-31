Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__secretsmanager.via-service-condition-permits-the-secrets-manager-read-and-denies-the-direct-call
Issue-Key: kms__secretsmanager.via-service-condition-permits-the-secrets-manager-read-and-denies-the-direct-call|run#27|AssertionError|assert message == expected, (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c22fed611d30a1264d72dc17631fc20e4bb0fa8a

# kms: explicit-deny AccessDeniedException message carries a trailing period AWS does not emit

> _Note: this issue was identified against the code base at commit `c22fed611d30a1264d72dc17631fc20e4bb0fa8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateDataKey

## Description
One cause.

Cause 1 of 1: the AccessDeniedException message the emulator serves when a KMS key policy's explicit Deny refuses a cryptographic operation ends with a trailing '.', which real AWS does not emit. Failing check: kms__secretsmanager.via-service-condition-permits-the-secrets-manager-read-and-denies-the-direct-call.

AWS: AccessDeniedException is not a modeled error on these operations — Smithy (com-amazonaws-kms-trentservice) lists only DependencyTimeoutException, DisabledException, DryRunOperationException, InvalidGrantTokenException, InvalidKeyUsageException, KeyUnavailableException, KMSInternalException, KMSInvalidStateException and NotFoundException for GenerateDataKey and Encrypt, so the authorization refusal comes from the authorization layer and its wording is recorded behavior only. The recorded AWS message for a refusal attributed to an explicit Deny in a resource-based (key) policy is, with NO terminating punctuation:

    User: <caller-arn> is not authorized to perform: <action> on resource: <key-arn> with an explicit deny in a resource-based policy

Fixed text: "User: ", " is not authorized to perform: ", " on resource: ", " with an explicit deny in a resource-based policy". Variable parts taken from the request and from state: <caller-arn> is the calling principal's ARN (the same value sts:GetCallerIdentity returns), <action> is the IAM action for the operation being refused (kms:GenerateDataKey for GenerateDataKey, kms:Encrypt for Encrypt), and <key-arn> is the ARN of the CMK named by the request's KeyId. The specific account, key id and user name in the replay output are one run's values filling that template, not part of it. The sentence terminates at "policy" — AWS appends no '.'.

Emulator: the message is otherwise correct and the error code (AccessDeniedException) and the refusal itself are correct, but the emulator appends a '.' so the served message reads "... with an explicit deny in a resource-based policy." instead of "... with an explicit deny in a resource-based policy". The replay shows the two differing only in that final character.

Why: a client that matches the authorization reason by comparing or suffix-matching the message text — exactly how callers distinguish an explicit-Deny refusal from an implicit missing-permission refusal, since both share the AccessDeniedException code — gets no match against the emulator, so deny-attribution logic, incident triage and policy-debugging tooling that works against AWS silently fails to classify the refusal here.

Fix: the KMS authorization-denial message formatter that renders the explicit-deny AccessDeniedException (the shared refusal/serializer path used by the cryptographic operations' handlers, not the per-operation handler logic) must not terminate the sentence with a period. The same formatter serves kms:Encrypt, so both refusal messages change together.

Traces: kms__secretsmanager.via-service-condition-permits-the-secrets-manager-read-and-denies-the-direct-call — after a Deny conditioned on StringNotEquals kms:ViaService is added to the key policy, the direct GenerateDataKey is correctly refused with AccessDeniedException but the message comparison fails on the trailing period.

## Evidence
Check: kms__secretsmanager.via-service-condition-permits-the-secrets-manager-read-and-denies-the-direct-call
Verdict: mismatch

AssertionError: the refusal must attribute itself to the explicit Deny in the key policy rather than reading as a missing-permission error:
  expected 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:GenerateDataKey on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy'
  got      'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:GenerateDataKey on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.'

The only difference is the trailing '.' the emulator appends. HTTP status and Error.Code (AccessDeniedException) match AWS; the ARNs, key id and user name shown are the run's values filling the template.

## Steps to Reproduce
1. kms:CreateKey a SYMMETRIC_DEFAULT ENCRYPT_DECRYPT CMK; note its Arn and KeyId, and read its default key policy with GetKeyPolicy.
2. secretsmanager:CreateSecret with KmsKeyId set to that CMK's ARN; confirm the baseline direct kms:GenerateDataKey(KeyId=<key-arn>, KeySpec=AES_256) succeeds and GetSecretValue returns the plaintext.
3. PutKeyPolicy with the default policy plus a statement: Effect Deny, Principal {"AWS":"*"}, Action [kms:Encrypt, kms:Decrypt, kms:GenerateDataKey, kms:GenerateDataKey*, kms:ReEncrypt*], Resource "*", Condition {"StringNotEquals": {"kms:ViaService": ["secretsmanager.<region>.amazonaws.com"]}}.
4. Call kms:GenerateDataKey(KeyId=<key-arn>, KeySpec=AES_256) directly. It is refused with AccessDeniedException (correct).
5. Compare Error.Message to the AWS explicit-deny sentence. Observed: it ends with "...with an explicit deny in a resource-based policy."; AWS ends it with "...with an explicit deny in a resource-based policy" (no period).
6. The same divergence appears on the direct kms:Encrypt(KeyId=<key-arn>, Plaintext=...) refusal later in the check.
