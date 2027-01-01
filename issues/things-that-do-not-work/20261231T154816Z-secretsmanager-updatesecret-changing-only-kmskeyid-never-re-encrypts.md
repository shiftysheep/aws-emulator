Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.update-secret-kms-key-change-re-encrypts-so-the-old-key-is-no-longer-needed
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secrets-manager|GetSecretValue|DecryptionFailure
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c1f5ab3aefc254425aab1f865c50f1d077744774

# secretsmanager: UpdateSecret changing only KmsKeyId never re-encrypts the existing AWSCURRENT version, so the secret stays bound to the old key and stops decrypting once that key is retired

> _Note: this issue was identified against the code base at commit `c1f5ab3aefc254425aab1f865c50f1d077744774`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSecret

## Description
REOPENS 20261229T171944Z-secretsmanager-2-net-new-causes-a-kmskeyid-change.md: its fix left the call refused. That issue's Cause 1 asserted that a KmsKeyId change never re-encrypts existing versions; the Smithy model says re-encryption is the rule and the no-re-encrypt path is only the exception for a caller lacking kms:Encrypt on the new key. With a fully-permitted caller the emulator now answers UpdateSecret 200 and DescribeSecret with the new key, but GetSecretValue is still refused as soon as the OLD key is taken out of service, because the stored version was never re-wrapped.

Cause 1 of 1: UpdateSecret with a new KmsKeyId re-points only the secret's metadata; the existing version's wrapped data key is left under the previous KMS key.
AWS: Smithy: UpdateSecret.KmsKeyId (KmsKeyIdType, @length 0..2048) is documented as "The ARN, key ID, or alias of the KMS key that Secrets Manager uses to encrypt new secret versions as well as any existing versions with the staging labels AWSCURRENT, AWSPENDING, or AWSPREVIOUS. If you don't have kms:Encrypt permission to the new key, Secrets Manager does not re-encrypt existing secret versions with the new key." So for a caller holding kms:Encrypt on the new key (and kms:Decrypt on the old one), the labelled versions ARE re-encrypted under the new key, in place: UpdateSecret mints no new VersionId and no AWSPENDING version (GetSecretValue(VersionStage=AWSPENDING) still answers 400 ResourceNotFoundException "Secrets Manager can't find the specified secret value for staging label: AWSPENDING" — fixed text apart from the staging label taken from the request). After the change the old key is no longer needed: with it disabled, GetSecretValue answers HTTP 200 and returns the unchanged SecretString; only disabling the NEW key makes GetSecretValue fail with 400 / Error.Code "DecryptionFailure".
Emulator: after UpdateSecret(SecretId=arn, KmsKeyId=<new key>) — which answers 200, and DescribeSecret correctly reports the new KmsKeyId — disabling the OLD key makes the plain GetSecretValue fail with HTTP 400, Error.Code "DecryptionFailure", message "Secrets Manager can't decrypt the secret value: <old key ARN> is disabled. (Service: AWSKMS; Status Code: 400; Error Code: DisabledException; Request ID: <id>; Proxy: null)". In that message the sentence "Secrets Manager can't decrypt the secret value:" and the "(Service: AWSKMS; Status Code: 400; Error Code: DisabledException; Request ID: ...; Proxy: null)" envelope are fixed text; the key ARN and the request id are values from state and the run — and the key ARN names the key the secret was moved OFF, which is the defect: AWS would have re-wrapped the version and served it.
Why: a client that rotates a secret onto a new CMK and then retires the old one — the documented key-migration flow — permanently loses the ability to read the secret, while every metadata read (DescribeSecret) says the migration succeeded. The ciphertext and the reported KmsKeyId disagree, so the secret's durability silently depends on a key the operator believes is no longer in use.
Fix: the UpdateSecret handler's key-change path (and the secret-version state it owns) must re-wrap the data keys of the versions carrying AWSCURRENT/AWSPENDING/AWSPREVIOUS under the new key, in place, without minting a VersionId, and record the new key on those versions; GetSecretValue then decrypts with the key recorded on the version.
Traces: secretsmanager.update-secret-kms-key-change-re-encrypts-so-the-old-key-is-no-longer-needed

## Evidence
Check secretsmanager.update-secret-kms-key-change-re-encrypts-so-the-old-key-is-no-longer-needed.
Expected (AWS): CreateSecret(KmsKeyId=old_key, SecretString='value-under-the-first-key'); UpdateSecret(KmsKeyId=new_key); kms:DisableKey(old_key); GetSecretValue(SecretId=arn) -> HTTP 200 with SecretString 'value-under-the-first-key'. GetSecretValue(VersionStage='AWSPENDING') -> 400 ResourceNotFoundException "Secrets Manager can't find the specified secret value for staging label: AWSPENDING". Only after kms:DisableKey(new_key) does GetSecretValue fail with Error.Code 'DecryptionFailure'.
Actual (emulator): the read taken while only the OLD key is disabled already raises botocore.errorfactory.DecryptionFailure — "An error occurred (DecryptionFailure) when calling the GetSecretValue operation: Secrets Manager can't decrypt the secret value: arn:aws:kms:<region>:<account>:key/<old-key-id> is disabled. (Service: AWSKMS; Status Code: 400; Error Code: DisabledException; Request ID: <id>; Proxy: null)" — i.e. the version is still wrapped under the key the secret was moved off.

## Steps to Reproduce
1. kms:CreateKey twice -> old_key, new_key (SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT).
2. secretsmanager:CreateSecret(Name=<n>, KmsKeyId=old_key, SecretString='value-under-the-first-key').
3. secretsmanager:UpdateSecret(SecretId=arn, KmsKeyId=new_key) — answers 200; DescribeSecret reports new_key (correct).
4. kms:DisableKey(KeyId=old_key) and poll kms:Encrypt under old_key until it is refused DisabledException.
5. secretsmanager:GetSecretValue(SecretId=arn) — emulator answers 400 DecryptionFailure naming old_key as disabled; expected HTTP 200 with 'value-under-the-first-key'.
6. (Also expected: GetSecretValue(SecretId=arn, VersionStage='AWSPENDING') stays 400 ResourceNotFoundException, and the DecryptionFailure appears only after kms:DisableKey(new_key).)
