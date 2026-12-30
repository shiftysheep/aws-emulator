Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__secretsmanager.previous-key-reader-after-a-key-change-is-denied-the-version-written-under-the-new-key
Issue-Key: secrets-manager|GetSecretValue|AccessDeniedException
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# secretsmanager: after UpdateSecret changes KmsKeyId, GetSecretValue denies an existing version that was written under the previous key

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSecretValue

## Description
Cause 1 of 1: GetSecretValue authorizes against the secret's current KmsKeyId instead of the key the requested version was written with.
AWS: recorded behavior only — a secret version stays decryptable with the key it was created under. A reader allowed only on the first key reads the AWSCURRENT version written under that key both before and after UpdateSecret re-points the secret at a second key; only a version written after the change (a new AWSCURRENT from PutSecretValue) is refused, and that refusal is HTTP 400, Error.Code "AccessDeniedException" with the fixed message "Access to KMS is not allowed". The same reader can still fetch VersionStage=AWSPREVIOUS, which is the old-key version.
Emulator: immediately after UpdateSecret(KmsKeyId=second key), the reader's GetSecretValue for the unchanged version v1 is refused with AccessDeniedException "Access to KMS is not allowed" — the error is raised on the version that was written, and is still wrapped, under the first key.
Why: changing a secret's key is documented as non-destructive for existing versions; here every existing reader loses access the instant the key is changed, before any new version exists, so a key rotation breaks consumers that AWS would keep serving. It also makes the AWSPREVIOUS fallback — the documented way for an old-key reader to keep reading — unusable.
Fix: GetSecretValue's authorization/decryption path must use the KMS key recorded on the version being returned, not the secret's current KmsKeyId.
Traces: kms__secretsmanager.previous-key-reader-after-a-key-change-is-denied-the-version-written-under-the-new-key

## Evidence
Expected: after UpdateSecret(KmsKeyId=second key), reader.GetSecretValue(SecretId=arn) still returns (VersionId v1, 'written-under-the-first-key'); the AccessDeniedException 'Access to KMS is not allowed' is due only once PutSecretValue has written a new AWSCURRENT under the second key.
Actual: botocore.exceptions.ClientError (AccessDeniedException) 'Access to KMS is not allowed' on the read of v1 right after the key change, before any new version was written.

## Steps to Reproduce
1. kms:CreateKey twice (old_key, new_key).
2. secretsmanager:CreateSecret with KmsKeyId=old_key and a secret string.
3. Create a role whose policy allows kms:Decrypt only on old_key and secretsmanager:GetSecretValue on the secret; read the secret as that role — succeeds.
4. secretsmanager:UpdateSecret with KmsKeyId=new_key and wait for DescribeSecret to report it.
5. Read the secret again as the old-key role — AccessDeniedException 'Access to KMS is not allowed' for version v1, which was written under old_key (expected: the read still succeeds).
