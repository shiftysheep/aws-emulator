Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key
Issue-Key: eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected|run#13|AssertionError|assert got == ("InvalidParameterException", "Invalid k8s resource for encryption"), (
Issue-Key: eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key|run#16|AssertionError|assert made.get("encryptionConfig") == want, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# eks: CreateCluster's encryptionConfig is emulator-authored — the unsupported-resource refusal has the wrong message and an omitted `resources` is not defaulted to ["secrets"] (2 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 2: the refusal for an encryptionConfig naming a resource other than "secrets" carries an emulator-authored message.
AWS: recorded behavior only — CreateCluster with encryptionConfig[0].resources = ["configmaps"] is refused, ahead of the subnet lookup, with HTTP 400 InvalidParameterException and the fixed message "Invalid k8s resource for encryption" (no part of it is taken from the request), and no cluster is left under that name. The neighbouring case in the same check shows the subnet refusal is worded with the request's value: "The subnet ID '<id>' does not exist".
Emulator: ('InvalidParameterException', 'encryptionConfig[0].resources supports only "secrets", got "configmaps"') — the code is right, the message is the emulator's own wording and quotes the request's member path and value, which AWS's message does not.
Why: clients and test suites match on the message text to distinguish the unsupported-resource refusal from other InvalidParameterException cases; the emulator's wording never appears on AWS.
Fix: the CreateCluster handler's encryptionConfig validation message.
Traces: eks__kms.create-cluster-encryption-config-for-a-resource-other-than-secrets-rejected

Cause 2 of 2: an encryptionConfig entry that omits `resources` is not defaulted to ["secrets"].
AWS: recorded behavior only — CreateCluster accepts encryptionConfig [{"provider": {"keyArn": <key>}}] and answers (and DescribeCluster reports) [{"resources": ["secrets"], "provider": {"keyArn": <key>}}].
Emulator: the response and DescribeCluster echo the entry unchanged, [{'provider': {'keyArn': '<key>'}}], with no resources member.
Why: a client reading cluster.encryptionConfig to learn what is encrypted sees nothing, and round-tripping the described config back into a tool produces a different request than AWS would.
Fix: the CreateCluster handler/cluster state (default resources to ["secrets"] when the entry omits it) and the DescribeCluster serializer.
Traces: eks__kms.create-cluster-encryption-config-without-resources-defaults-to-secrets-and-grants-on-the-key

## Evidence
Cause 1 expected ('InvalidParameterException', 'Invalid k8s resource for encryption'); actual ('InvalidParameterException', 'encryptionConfig[0].resources supports only "secrets", got "configmaps"').
Cause 2 expected encryptionConfig [{'resources': ['secrets'], 'provider': {'keyArn': '<key arn>'}}] from CreateCluster and DescribeCluster; actual [{'provider': {'keyArn': '<key arn>'}}].

## Steps to Reproduce
1. kms:CreateKey; create a VPC with two subnets in available zones and an EKS cluster role.
2. eks:CreateCluster with encryptionConfig=[{"resources":["configmaps"],"provider":{"keyArn":<key arn>}}] — observe the emulator's message instead of 'Invalid k8s resource for encryption'.
3. eks:CreateCluster with encryptionConfig=[{"provider":{"keyArn":<key arn>}}] — the response and DescribeCluster omit resources instead of defaulting it to ["secrets"].
