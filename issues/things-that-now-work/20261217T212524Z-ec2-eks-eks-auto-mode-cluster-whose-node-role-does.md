Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EKS auto-mode cluster whose node role does not exist never answers: the check outlives its 60 s budget

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
One net-new root cause, grounded in the only failing ec2__eks check the suite does not mark as already filed or owned.

AWS: recorded behavior only — CreateCluster for an EKS auto-mode cluster whose computeConfig nodeRoleArn names a role that does not exist is refused promptly with a client error (the whole recorded scenario, including the refusal and the cluster never appearing, completes well inside the check's 60 s budget).
Emulator: the call never settles — the replay reports 'the check timed out: its process outlived its 60s budget and was killed', so no refusal, and no terminal cluster status, is ever observed. (Every other ec2__eks failure in this run is owned by 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md / 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md / 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md; this one is not.)
Why: a client creating an auto-mode cluster with a bad node role hangs instead of being told its role is wrong; any caller that waits on DescribeCluster for a terminal status waits forever, and orchestration built on that call cannot make progress or report the real fault.
Fix: the EKS CreateCluster handler's auto-mode (computeConfig) path — the node-role existence check must be made on the request and answered, rather than leaving the create pending; and the cluster state it writes must reach a terminal status.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Expected (AWS, from the recording): CreateCluster with an auto-mode computeConfig naming a nonexistent node role is refused with a client error and creates no cluster, inside the check's 60 s budget.
Actual (emulator): the check never completed — replay detail: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No status code, error code or terminal cluster status was ever returned.
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected (listed under '### ec2__eks').

## Steps to Reproduce
1. Create a VPC with two subnets in different zones and an EKS cluster role.
2. Call eks:CreateCluster with computeConfig={'enabled': True, 'nodeRoleArn': 'arn:aws:iam::<account>:role/<role-that-does-not-exist>'} (auto mode) plus nodePools.
3. Observe that the call does not return a refusal; polling DescribeCluster never reaches a terminal status and the scenario exceeds 60 s.
