Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__kms__secretsmanager.ecsm-rekey-to-aws-managed-key-unlocks-current-version-in-place
Issue-Key: ec2__iam__kms__secretsmanager.ecsm-rekey-to-aws-managed-key-unlocks-current-version-in-place|run#19|AssertionError|assert "alias/aws/secretsmanager" in after[0].get("KmsKeyIds", []), (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c1f5ab3aefc254425aab1f865c50f1d077744774

# ec2__iam__kms__secretsmanager: a rekey to alias/aws/secretsmanager leaves the existing version's KmsKeyIds naming the old CMK — the version is never re-wrapped in place

> _Note: this issue was identified against the code base at commit `c1f5ab3aefc254425aab1f865c50f1d077744774`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSecret

## Description
Cause 1 of 1: UpdateSecret(KmsKeyId=alias/aws/secretsmanager) changes only the secret's metadata; the existing AWSCURRENT version keeps the previous customer managed key, and ListSecretVersionIds still reports that old key in the version's KmsKeyIds.
AWS: Smithy: UpdateSecret.KmsKeyId (KmsKeyIdType, @length 0..2048) is "The ARN, key ID, or alias of the KMS key that Secrets Manager uses to encrypt new secret versions as well as any existing versions with the staging labels AWSCURRENT, AWSPENDING, or AWSPREVIOUS", and ListSecretVersionIds' SecretVersionsListEntry.KmsKeyIds is "The KMS keys used to encrypt the secret version." A rekey to the AWS managed key therefore re-wraps the existing version in place: no new VersionId is minted (ListSecretVersionIds still shows exactly the one version), DescribeSecret echoes the key in the form it was given ("alias/aws/secretsmanager"), and that version's KmsKeyIds names the key it is now encrypted under in the same form. Because all principals in the account may use aws/secretsmanager, a role holding only secretsmanager:GetSecretValue/DescribeSecret and NO kms permissions — refused before the rekey with HTTP 400, Error.Code "AccessDeniedException" and the fixed message "Access to KMS is not allowed" — reads the same plaintext under the same VersionId afterwards.
Emulator: UpdateSecret answers 200 and DescribeSecret echoes "alias/aws/secretsmanager", and the VersionId is unchanged, but ListSecretVersionIds' entry for that version still carries KmsKeyIds: ['arn:aws:kms:<region>:<account>:key/<old-cmk-id>'] — only the old customer managed key, never the managed key. The version was not re-encrypted, so the KMS-less role is still refused "Access to KMS is not allowed" on it.
Why: moving a secret onto aws/secretsmanager is the documented way to widen access to the account and to stop depending on a CMK. A client that performs the rekey sees metadata reporting success while every consumer without CMK permissions remains denied and the secret still dies with the CMK; the per-version KmsKeyIds a caller inspects to confirm the migration reports the wrong key.
Fix: the UpdateSecret handler's key-change path and the secret-version state it owns must re-wrap the AWSCURRENT/AWSPENDING/AWSPREVIOUS versions under the new key in place (no new VersionId) and record that key on the version, so ListSecretVersionIds projects it in KmsKeyIds and GetSecretValue authorizes/decrypts against it.
Traces: ec2__iam__kms__secretsmanager.ecsm-rekey-to-aws-managed-key-unlocks-current-version-in-place

## Evidence
Check ec2__iam__kms__secretsmanager.ecsm-rekey-to-aws-managed-key-unlocks-current-version-in-place.
Expected (AWS): after admin UpdateSecret(SecretId=arn, KmsKeyId='alias/aws/secretsmanager'), ListSecretVersionIds(SecretId=arn) returns the single pre-existing VersionId whose KmsKeyIds contains 'alias/aws/secretsmanager', and the KMS-less role's GetSecretValue then returns ('rekeyed-value', <same VersionId>) instead of AccessDeniedException 'Access to KMS is not allowed'.
Actual (emulator): AssertionError: the re-wrapped version's KmsKeyIds must name the managed key: {'VersionId': '2a88db8a-...', 'VersionStages': ['AWSCURRENT'], 'CreatedDate': ..., 'KmsKeyIds': ['arn:aws:kms:<region>:<account>:key/<old-cmk-id>']} — the entry still lists only the customer managed key the secret was created under.

## Steps to Reproduce
1. kms:CreateKey -> cmk (default key policy).
2. secretsmanager:CreateSecret(Name=<n>, KmsKeyId=cmk.Arn, SecretString='rekeyed-value').
3. iam:CreateRole + PutRolePolicy allowing only secretsmanager:GetSecretValue and secretsmanager:DescribeSecret (no kms:*); sts:AssumeRole it. As that role GetSecretValue -> 400 AccessDeniedException 'Access to KMS is not allowed' (correct).
4. secretsmanager:ListSecretVersionIds(SecretId=arn) -> one version v1.
5. As the admin, secretsmanager:UpdateSecret(SecretId=arn, KmsKeyId='alias/aws/secretsmanager'); DescribeSecret echoes 'alias/aws/secretsmanager' (correct).
6. secretsmanager:ListSecretVersionIds(SecretId=arn) -> still v1 (correct) but KmsKeyIds = [<cmk ARN>]; expected it to name 'alias/aws/secretsmanager'.
7. As the KMS-less role, GetSecretValue(SecretId=arn) -> expected HTTP 200 with ('rekeyed-value', v1); the emulator keeps refusing it 'Access to KMS is not allowed'.
