Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__ssm.node-ami-parameter-for-a-version-eks-does-not-offer-rejected-while-the-default-version-resolves
Issue-Key: eks__ssm.node-ami-parameter-for-a-version-eks-does-not-offer-rejected-while-the-default-version-resolves|run#12|AssertionError|assert resp.get("InvalidParameters") == [bad], (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# eks__ssm: the EKS optimized-AMI public parameter for the default cluster version does not resolve

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameters

## Description
Cause 1 of 1: /aws/service/eks/optimized-ami/<version>/amazon-linux-2023/x86_64/standard/recommended/image_id is not served for the version EKS reports as its default.
AWS: recorded behavior only. GetParameters over [<node AMI parameter for a version EKS never offered>, <node AMI parameter for the default version DescribeClusterVersions reports>] answers InvalidParameters holding ONLY the unoffered name, and Parameters holding the default version's entry in full (Name, Type 'String', DataType 'text', Value an ami-<17 hex> id, Version >= 1, ARN ending ':ssm:<region>::parameter<name>'). GetParameter of the unoffered name is refused ParameterNotFound with an empty message.
Emulator: InvalidParameters contains BOTH names — the parameter for EKS's own default version (here 1.36) is absent as well — so no node image id can be resolved.
Why: every node-group/launch-template flow that resolves the EKS optimized AMI by its public parameter gets nothing back for a version the emulator's own EKS says is the default, so the two services disagree and node provisioning cannot proceed.
Fix: the public (AWS-owned) parameter catalogue backing Parameter Store — publish the EKS optimized-AMI image_id parameters for the cluster versions DescribeClusterVersions offers.
Traces: eks__ssm.node-ami-parameter-for-a-version-eks-does-not-offer-rejected-while-the-default-version-resolves.

## Evidence
AssertionError: InvalidParameters was ['/aws/service/eks/optimized-ami/1.0/amazon-linux-2023/x86_64/standard/recommended/image_id', '/aws/service/eks/optimized-ami/1.36/amazon-linux-2023/x86_64/standard/recommended/image_id'], expected only the unoffered name — 1.36 is the version DescribeClusterVersions marks defaultVersion.

## Steps to Reproduce
eks.describe_cluster_versions(includeAll=True) to find the defaultVersion, then ssm.get_parameters(Names=['/aws/service/eks/optimized-ami/1.0/amazon-linux-2023/x86_64/standard/recommended/image_id', '/aws/service/eks/optimized-ami/<default>/amazon-linux-2023/x86_64/standard/recommended/image_id']) and inspect InvalidParameters/Parameters. Re-run the check in trace_ids.
