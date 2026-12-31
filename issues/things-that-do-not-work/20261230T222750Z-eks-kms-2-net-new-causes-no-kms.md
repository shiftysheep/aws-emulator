Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected
Issue-Key: eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key|_until#20|Timeout|time.sleep(step_s)
Issue-Key: eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected|run#18|AssertionError|assert got == ("InvalidParameterException", f"The subnet ID '{absent}' does not exist"), (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.kms#TrentService
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# eks__kms: 2 net-new causes — no KMS grant for a cluster's encryptionConfig key, and the subnet refusal leaks an EC2 SDK suffix

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Two net-new root causes on the EKS/KMS boundary. Neither check is marked ALREADY FILED or OWNED in the suite report; the open issue 20261225T212835Z-ec2-eks-5-net-new-causes-createcluster-refusals.md carries the same message defect under the ec2__eks service bucket, but it does not cover this check's replay key.

Cause 1 of 2: CreateCluster with an encryptionConfig places no grant on the customer key.
AWS: documented envelope encryption (https://docs.aws.amazon.com/eks/latest/userguide/envelope-encryption.html) and API_EncryptionConfig — an encryptionConfig naming only a provider.keyArn is accepted with resources defaulted to ["secrets"], and EKS puts a grant on that customer managed key for the EKS service principal (eks.<region>.amazonaws.com), named for the cluster (grant name "eks-grant-<clusterName>"; fixed prefix "eks-grant-" plus the cluster name from the request).
Emulator: the check polls kms.ListGrants on the key for that grant name until its replay budget is exhausted and is killed ("Check timed out after 60.0s"); no grant named for the cluster ever appears. Hypothesis: CreateCluster stores encryptionConfig but never calls into the KMS state to create the grant.
Why: a client cannot verify (or audit, or revoke) the key access EKS takes for secret encryption — ListGrants shows nothing, and the key appears unused by the cluster that depends on it.
Fix: the CreateCluster handler's cross-service effect — create the cluster's KMS grant (and remove it on DeleteCluster) when encryptionConfig names a key.
Traces: eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key.

Cause 2 of 2: the absent-subnet refusal carries an EC2 SDK trailer that EKS never emits.
AWS: CreateCluster validates the subnets in resourcesVpcConfig and refuses an absent one with InvalidParameterException and the message "The subnet ID '<subnetId>' does not exist" — fixed text "The subnet ID '" / "' does not exist", with the subnet id taken from the request and nothing else.
Emulator: the code is right but the message is "The subnet ID '<subnetId>' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <uuid>; Proxy: null)" — the internal EC2 call's own error trailer is appended verbatim, including a per-run request id. The trailer is never part of an EKS message.
Why: clients that match on the EKS message (and humans reading it) see an unstable string containing a changing request id, and the error looks as if it came from EC2 rather than from EKS's own validation.
Fix: the CreateCluster handler's subnet validation/serializer — surface only EKS's own message text, not the wrapped EC2 error.
Traces: eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected.

## Evidence
Cause 1 — eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key: "Error: Check timed out after 60.0s"; the check creates a KMS key (ListGrants empty), creates the cluster with encryptionConfig=[{'provider': {'keyArn': <arn>}}] and then polls kms.list_grants for a grant whose Name is "eks-grant-<cluster>" — it never arrives.
Cause 2 — eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected: "AssertionError: CreateCluster encrypting secrets with one absent subnet answered ('InvalidParameterException', \"The subnet ID 'subnet-0123456789abcdef0' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: 20ba476f-...; Proxy: null)\")"; expected ('InvalidParameterException', "The subnet ID 'subnet-0123456789abcdef0' does not exist"). The subnet id comes from the request; the request id in the trailer is a per-run value and is itself part of the defect, not a requirement.

## Steps to Reproduce
Cause 1: kms.CreateKey; eks.CreateCluster(name, roleArn, resourcesVpcConfig={'subnetIds': [...]} , encryptionConfig=[{'provider': {'keyArn': <key arn>}}]); then kms.ListGrants(KeyId=<key arn>) → empty, instead of exactly one grant named "eks-grant-<name>" to principal eks.<region>.amazonaws.com. (DescribeCluster does default resources to ["secrets"].)
Cause 2: eks.CreateCluster with encryptionConfig set and one subnet id that does not exist → InvalidParameterException whose message has the "(Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: ...; Proxy: null)" trailer appended to "The subnet ID '<id>' does not exist".
