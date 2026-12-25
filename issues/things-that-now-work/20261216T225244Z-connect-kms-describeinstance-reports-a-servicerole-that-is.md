Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__kms.storage-config-kms-association-without-create-grant-denied connect__kms.storage-config-kms-grant-removed-on-disassociate
Issue-Key: connect__kms.storage-config-kms-association-without-create-grant-denied|run#31|AssertionError|assert re.fullmatch(
Issue-Key: connect__kms.storage-config-kms-grant-removed-on-disassociate|run#22|AssertionError|assert re.fullmatch(
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.kms#TrentService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# connect__kms: DescribeInstance reports a ServiceRole that is not the account's Amazon Connect service-linked role ARN, so no KMS grant/policy can be scoped to the instance principal

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstance

## Description
Cause 1 of 1 — the instance's ServiceRole is not minted as the Amazon Connect service-linked role ARN.
AWS: Smithy: DescribeInstance (GET /instance/{InstanceId}) returns Instance, whose member ServiceRole targets com.amazonaws.connect#ARN and is documented as "The service role of the instance"; the model does not constrain its form further. Recorded behavior only for the form: for a CONNECT_MANAGED instance, AWS populates ServiceRole with the caller account's Amazon Connect service-linked role ARN, matching arn:<partition>:iam::<account>:role/aws-service-role/connect.amazonaws.com/AWSServiceRoleForAmazonConnect_<suffix> — fixed text "arn:", the request's partition, ":iam::", the caller's account id, ":role/aws-service-role/connect.amazonaws.com/AWSServiceRoleForAmazonConnect_", then a per-instance word-character suffix. That principal is the one Amazon Connect itself uses when it creates the KMS grant for an encrypted storage configuration, so a caller reads it from DescribeInstance and names it as the grantee principal in its KMS key policy, in the kms:CreateGrant condition, and when looking the grant up with ListGrants.
Emulator: DescribeInstance answers 200 with an Instance whose ServiceRole does not match that form at all (it is neither in the aws-service-role path for connect.amazonaws.com nor named AWSServiceRoleForAmazonConnect_*), so the value cannot be used as the Connect service principal for the instance. The two storage-encryption checks fail on exactly this member and never reach the grant behavior they exist to verify.
Why: the KMS side of Connect storage encryption is unusable. A client cannot build the key policy or identity policy that AWS requires — it has no way to name the principal Connect will present when it calls kms:CreateGrant — and cannot find or assert the grant Connect creates on AssociateInstanceStorageConfig or removes on DisassociateInstanceStorageConfig, because grants are looked up by grantee principal. Anything that derives IAM/KMS configuration from DescribeInstance produces a policy that authorizes the wrong principal.
Fix: the CreateInstance/DescribeInstance instance state — mint and persist ServiceRole as arn:<partition>:iam::<account-of-the-caller>:role/aws-service-role/connect.amazonaws.com/AWSServiceRoleForAmazonConnect_<suffix> for the instance, and serialize that value on the Instance structure (the same value must be the grantee principal the storage-config KMS grant is created for).
Traces: connect__kms.storage-config-kms-association-without-create-grant-denied, connect__kms.storage-config-kms-grant-removed-on-disassociate.

## Evidence
AssertionError: ServiceRole is not this account's Amazon Connect service-linked role ARN — raised in both checks by re.fullmatch(rf"arn:{partition}:iam::{ctx.account}:role/aws-service-role/connect\.amazonaws\.com/AWSServiceRoleForAmazonConnect_\w+", instance["ServiceRole"]) on the Instance returned by DescribeInstance for a CONNECT_MANAGED instance that had already settled to InstanceStatus ACTIVE (its Arn did match arn:<partition>:connect:<region>:<account>:instance/<instanceId>). Expected: a ServiceRole of that service-linked-role form. Actual: a value outside it, so the subsequent key-policy construction and ListGrants-by-grantee steps never run.

## Steps to Reproduce
1. CreateInstance in Connect (IdentityManagementType=CONNECT_MANAGED) and wait until DescribeInstance reports InstanceStatus ACTIVE.
2. Read Instance.ServiceRole from DescribeInstance.
3. AWS returns arn:<partition>:iam::<account>:role/aws-service-role/connect.amazonaws.com/AWSServiceRoleForAmazonConnect_<suffix>; the emulator returns a value that does not match that form.
4. (Blocked downstream) Use that principal in a KMS key policy / kms:CreateGrant condition, AssociateInstanceStorageConfig with a KMS-encrypted S3 storage config for CALL_RECORDINGS, and look the grant up with ListGrants filtered by grantee principal — none of this is reachable while ServiceRole names the wrong principal.
