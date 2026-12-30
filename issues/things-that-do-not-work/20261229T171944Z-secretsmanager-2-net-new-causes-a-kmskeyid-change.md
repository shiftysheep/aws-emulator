Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.key-change-by-a-caller-without-the-old-key-leaves-versions-unreadable-with-the-new-key-rejected secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.key-change-by-a-caller-without-the-old-key-leaves-versions-unreadable-with-the-new-key-rejected|run#23|AssertionError|assert changed[0] == "ok", f"the role's UpdateSecret of KmsKeyId was refused: {changed!r}"
Issue-Key: secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected|run#26|AssertionError|assert status == "ok", (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# secretsmanager: 2 net-new causes — a KmsKeyId change is authorized against the OLD key, and GetSecretValue authorizes every version against the secret's current key

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSecret

## Description
Two net-new root causes around changing a secret's encryption key. The open issue 20261229T160451Z-kms-secretsmanager-secretsmanager-after-updatesecret-changes-kmskeyid-getsecretvalue-denies-an.md describes the same per-version-key defect as Cause 2 but carries only the kms__secretsmanager check id; neither failing check below is on it, so both are filed here and both must be closed before submitting.

Cause 1 of 2: UpdateSecret changing only KmsKeyId is refused for a caller who holds KMS permissions on the NEW key only.
AWS: Smithy: UpdateSecret.KmsKeyId targets KmsKeyIdType (@length 0..2048); the operation models EncryptionFailure and DecryptionFailure (client, httpError 400) but no AccessDeniedException — authorization is the IAM layer, so this is recorded behavior only. Recorded: a principal whose identity policy allows secretsmanager:UpdateSecret + secretsmanager:GetSecretValue on the secret and kms:Encrypt/kms:Decrypt/kms:GenerateDataKey on the NEW key only succeeds in re-pointing the secret: UpdateSecret answers HTTP 200 with the secret's ARN and NO VersionId (a key change alone mints no version), DescribeSecret then reports the new KmsKeyId, and the existing versions are NOT re-encrypted — the same caller is still refused when reading them (HTTP 400, Error.Code "AccessDeniedException", message 'Access to KMS is not allowed', which is entirely fixed text).
Emulator: that UpdateSecret is itself refused with Error.Code "AccessDeniedException" and message 'Access to KMS is not allowed' — the key change is authorized against the secret's existing (previous) key, as though the call had to decrypt or re-encrypt the stored versions.
Why: the documented 'change the encryption key of a secret' flow becomes impossible for exactly the principal it is designed for — an operator or pipeline granted the new key but deliberately not the old one can never move the secret onto the new key, and a client distinguishing 'the key change was refused' from 'the old versions are unreadable' sees the same refusal for both.
Fix: the UpdateSecret handler's KMS authorization/encryption step — when only KmsKeyId changes, require the caller's access to the new key and do not decrypt, re-encrypt or touch existing versions (and mint no new version).
Traces: secretsmanager.key-change-by-a-caller-without-the-old-key-leaves-versions-unreadable-with-the-new-key-rejected

Cause 2 of 2: GetSecretValue authorizes against the secret's current KmsKeyId instead of the key the requested version was written under.
AWS: recorded behavior only (GetSecretValue models DecryptionFailure/InvalidRequestException/ResourceNotFoundException; the KMS denial is the IAM/KMS layer). Recorded: a version stays decryptable with the key it was created under. A reader allowed kms:Decrypt on the FIRST key only reads the AWSCURRENT version created under that key both before and after UpdateSecret re-points the secret at a second key, and the read returns that version's VersionId and SecretString unchanged; only a version written AFTER the change (a new AWSCURRENT from PutSecretValue) is refused, with HTTP 400, Error.Code "AccessDeniedException" and the fixed message 'Access to KMS is not allowed'. The demoted version remains readable via VersionStage=AWSPREVIOUS and reports AWSPREVIOUS in VersionStages.
Emulator: immediately after UpdateSecret(KmsKeyId=second key) — before any new version exists — the first-key reader's GetSecretValue for the unchanged version is refused with AccessDeniedException 'Access to KMS is not allowed'.
Why: changing a secret's key is non-destructive for existing versions, so every existing consumer should keep reading until it is rolled onto the new key; here a key change instantly breaks every reader bound to the old key, and the documented AWSPREVIOUS fallback for such a reader is unusable too.
Fix: the GetSecretValue authorization/decryption path must use the KMS key recorded on the version being returned, not the secret's current KmsKeyId.
Traces: secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected

## Evidence
Cause 1: expected UpdateSecret(SecretId=arn, KmsKeyId=<new key>) by the limited role to answer 'ok' with the secret's ARN and no VersionId; actual AssertionError: the role's UpdateSecret of KmsKeyId was refused: ('AccessDeniedException', 'Access to KMS is not allowed').
Cause 2: expected, after UpdateSecret(KmsKeyId=<second key>), that the first-key reader's GetSecretValue still returns the original VersionId and 'written-under-the-first-key'; actual AssertionError: the version that existed at the key change must stay readable with the first key, got ('AccessDeniedException', 'Access to KMS is not allowed').

## Steps to Reproduce
Cause 1:
1. kms:CreateKey twice (previous_key, next_key).
2. secretsmanager:CreateSecret with KmsKeyId=previous_key and a SecretString.
3. iam:CreateRole + PutRolePolicy allowing secretsmanager:GetSecretValue and secretsmanager:UpdateSecret on the secret ARN, and kms:Decrypt/kms:Encrypt/kms:GenerateDataKey on next_key ONLY; assume it.
4. As that role, GetSecretValue -> AccessDeniedException 'Access to KMS is not allowed' (correct: the only version is under previous_key).
5. As that role, UpdateSecret(SecretId=arn, KmsKeyId=next_key) -> emulator refuses with AccessDeniedException 'Access to KMS is not allowed'; expected HTTP 200 with ARN and no VersionId, and DescribeSecret then naming next_key.

Cause 2:
1. kms:CreateKey twice (first_key, second_key).
2. CreateSecret with KmsKeyId=first_key and SecretString 'written-under-the-first-key'.
3. Create a role allowing secretsmanager:GetSecretValue on the secret and kms:Decrypt on first_key only; assume it and read the secret -> succeeds.
4. As the admin, UpdateSecret(SecretId=arn, KmsKeyId=second_key) and confirm DescribeSecret names second_key.
5. As the first-key role, GetSecretValue again -> emulator answers AccessDeniedException 'Access to KMS is not allowed'; expected the original VersionId/SecretString, with the refusal due only after PutSecretValue writes a new AWSCURRENT under second_key (and VersionStage=AWSPREVIOUS still readable).
