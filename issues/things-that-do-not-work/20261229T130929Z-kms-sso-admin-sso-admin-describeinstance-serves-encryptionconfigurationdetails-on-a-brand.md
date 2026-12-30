Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__sso-admin.update-instance-disabled-customer-key-rejected kms__sso-admin.update-instance-key-and-permission-sets-in-one-request-rejected
Issue-Key: kms__sso-admin.update-instance-disabled-customer-key-rejected|run#17|AssertionError|assert "EncryptionConfigurationDetails" not in before, (
Issue-Key: kms__sso-admin.update-instance-key-and-permission-sets-in-one-request-rejected|run#15|AssertionError|assert "EncryptionConfigurationDetails" not in before, (
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# sso-admin DescribeInstance serves EncryptionConfigurationDetails on a brand-new account instance where AWS omits the member entirely

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstance

## Description
1 cause, grounded in two failing cross-service behavioral checks of kms + sso-admin that both stop on the same assertion before reaching their KMS subject matter.

--- Cause 1 of 1: DescribeInstance reports an encryption configuration for an instance that has never had one configured ---
AWS: Smithy (com.amazonaws.ssoadmin#SWBExternalService, awsJson1_1) declares DescribeInstanceResponse.EncryptionConfigurationDetails -> EncryptionConfigurationDetails {KeyType: KmsKeyType, KmsKeyArn, EncryptionStatus: KmsKeyStatus, EncryptionStatusReason} as an OPTIONAL member — nothing in the model requires it to be present. Recorded behavior is the authority here and it is unambiguous: a freshly created ACCOUNT instance of IAM Identity Center, polled until Status=ACTIVE, is described with NO EncryptionConfigurationDetails member at all (the member is absent from the 200 body), and it is still absent after an UpdateInstance carrying an EncryptionConfiguration is refused. Account instances do not support a customer managed key for encryption at rest at all (AWS refuses such an UpdateInstance with HTTP 400 ValidationException "Configuring a customer managed KMS key for encryption at rest is not supported for account instances of IAM Identity Center."), so the member only ever appears once an encryption configuration exists to report.
Emulator: DescribeInstance on a new account instance serves EncryptionConfigurationDetails = {'KeyType': 'AWS_OWNED_KMS_KEY', 'EncryptionStatus': 'ENABLED'} — a synthesized default record for a configuration the instance does not have.
Why: the presence of this member is how a client distinguishes "this instance has an encryption configuration to inspect" from "it has none". Serving a fabricated AWS_OWNED_KMS_KEY/ENABLED record makes every new instance look like it carries an explicit at-rest encryption configuration, so provisioning code that gates on the member's presence (to decide whether to configure a key, to re-check EncryptionStatus, or to report compliance) takes the already-configured branch and skips the configuration step. It also means a caller can never observe the transition from no configuration to a configured key, because the before-state is never empty. Both failing checks need that empty before-state to attribute the subsequent refusal to the account-instance restriction rather than to a pre-existing key, and neither can reach its KMS assertions at all.
Fix: the DescribeInstance response serializer and the instance record in sso-admin state it projects from — hold EncryptionConfigurationDetails as absent for an instance created without an encryption configuration and omit the member from the response, instead of defaulting it.
No open issue covers this. The closest, 20261229T122204Z-sso-admin-responses-omit-instance-and-application-members.md, is the mirror-image defect (DescribeInstance OMITTING members AWS serves, plus timestamp rendering) and does not mention EncryptionConfigurationDetails.
Traces: kms__sso-admin.update-instance-disabled-customer-key-rejected, kms__sso-admin.update-instance-key-and-permission-sets-in-one-request-rejected.

## Evidence
Both checks replayed with verdict `mismatch`, failing on the identical assertion.

kms__sso-admin.update-instance-disabled-customer-key-rejected:
```
File "check_kms__sso_admin_update_instance_disabled_customer_key_rejected.py", line 145, in run
    assert "EncryptionConfigurationDetails" not in before, (
        f"a new account instance reports {before.get('EncryptionConfigurationDetails')!r}")
AssertionError: a new account instance reports {'KeyType': 'AWS_OWNED_KMS_KEY', 'EncryptionStatus': 'ENABLED'}
```

kms__sso-admin.update-instance-key-and-permission-sets-in-one-request-rejected:
```
File "check_kms__sso_admin_update_instance_key_and_permission_sets_in_one_request_rejected.py", line 143, in run
    assert "EncryptionConfigurationDetails" not in before, (...)
AssertionError: a new account instance reports {'KeyType': 'AWS_OWNED_KMS_KEY', 'EncryptionStatus': 'ENABLED'}
```

`before` is the DescribeInstance response for the instance the check just created with CreateInstance and polled to Status=ACTIVE; expected: no EncryptionConfigurationDetails key in the response at all. The same assertion is repeated later in each check against the post-refusal DescribeInstance, which is therefore also unreachable.

Both checks stop here, so the KMS-side behaviour they exist to cover — UpdateInstance with EncryptionConfiguration={KeyType: CUSTOMER_MANAGED_KEY, KmsKeyArn: <a Disabled symmetric key>} drawing ValidationException "Configuring a customer managed KMS key for encryption at rest is not supported for account instances of IAM Identity Center.", the malformed-instanceArn pattern refusal, and the key being left with KeyState Disabled and zero grants — was never exercised and is NOT asserted to diverge by this issue.

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it.
2. sso-admin CreateInstance(Name=<any valid name>, Tags=[...]) to create an account instance of IAM Identity Center.
3. Poll DescribeInstance(InstanceArn=<the new ARN>) until Status=ACTIVE.
4. Inspect the 200 body: the emulator carries EncryptionConfigurationDetails={'KeyType': 'AWS_OWNED_KMS_KEY', 'EncryptionStatus': 'ENABLED'}; AWS carries no EncryptionConfigurationDetails member at all for an instance that has never had an encryption configuration set.
5. Call UpdateInstance on that instance with EncryptionConfiguration={KeyType: CUSTOMER_MANAGED_KEY, KmsKeyArn: <any symmetric KMS key ARN>} so it is refused, then DescribeInstance again: the member must still be absent.
6. Re-replay kms__sso-admin.update-instance-disabled-customer-key-rejected and kms__sso-admin.update-instance-key-and-permission-sets-in-one-request-rejected to confirm the fix (both then proceed to their KMS assertions).
