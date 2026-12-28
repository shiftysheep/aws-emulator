Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 416aeee9c2d579319757d5262cc5b931365ecf91

# ecr__eks__logs: the EKS managed node group created with AmazonEC2ContainerRegistryReadOnly still reaches no verdict — the deploy flow is killed at its 60s budget with nothing graded

> _Note: this issue was identified against the code base at commit `416aeee9c2d579319757d5262cc5b931365ecf91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE net-new root cause, in the eks emulator's node-group settlement and served data plane (crate services/service-com-amazonaws-eks-awswesleyfrontend). The suite report marks this failing check neither "ALREADY FILED" nor "OWNED by", so no open issue carries its replay key.

Cause 1 of 1: a managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into something a client can observe within one session, so the whole ECR-read-only deploy flow reaches no verdict.
Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateNodegroup (POST /clusters/{clusterName}/node-groups, 200) answers with a Nodegroup in status CREATING and the group walks to ACTIVE on its own, readable through DescribeNodegroup (GET /clusters/{clusterName}/node-groups/{nodegroupName}, 200) with no further prompting; its nodeRole must carry the worker policies, of which AmazonEC2ContainerRegistryReadOnly is the one that lets the kubelet pull images from Amazon ECR. Once the group is ACTIVE its instances join the cluster as Ready nodes and a pod scheduled on them can pull from an ECR repository in the same account. Each stage is slow in absolute terms but terminal, so a deploying client reaches its pod.
Emulator: the check is killed outright — 'the check timed out: its process outlived its 60s budget and was killed' — with nothing about the ECR-read-only node group graded. The check drives a shell deploy (it imports subprocess/shutil and writes a temp manifest tree) on top of the EKS control plane, so the kill means the control-plane prefix plus node-group settlement never produced an observable terminal state in the client's session.
Why:      the one thing this flow exists to confirm — that attaching AmazonEC2ContainerRegistryReadOnly to the node role is what makes an image pull from ECR succeed on an EKS node group — is unobservable. A client cannot tell a correctly-permissioned node group from an unpermissioned one, so the IAM-to-image-pull consequence the emulator is supposed to model has no verdict either way.
Fix:      the eks crate's managed node-group settlement (CREATING -> ACTIVE and the node's Ready/registration state in the served cluster data plane), so a node group created with the ECR read-only policy becomes terminal on a prompt poll instead of outliving a client's budget.
Related open issues of the same family — all describe the same scenario family but none carries this check's replay key, and the report marks this failure neither ALREADY FILED nor OWNED: 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md, 20261217T080224Z-ecr-eks-logs-the-ecr-read-only-managed-cb0265.md and 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md.
Traces:   ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%); service ecr__eks__logs 12/17 with 5 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): CreateNodegroup answers 200 with status CREATING; DescribeNodegroup reaches ACTIVE; the group's instances register as Ready nodes; a pod scheduled on them pulls its image from an ECR repository in the same account because the node role carries AmazonEC2ContainerRegistryReadOnly.
Actual (emulator): the process is killed at its budget before any of those is observed — no node-group status, no node registration and no pull outcome is graded.
Code grounding: services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs defines NODEGROUP_ACTIVATION_DELAY = 500 ms and CLUSTER_ACTIVATION_DELAY = 500 ms, so the modelled status moves themselves are prompt; what outlives the session is the surrounding create-and-settle flow (the same prefix the eks and ec2__eks bundles filed in this sweep report).

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks/ec2/iam/ecr/logs clients (plus the deploy CLI the check shells out to) at it.
1. iam.create_role for the control plane (eks.amazonaws.com trust) with AmazonEKSClusterPolicy; iam.create_role for the nodes (ec2.amazonaws.com trust) with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly.
2. eks.create_cluster over two AZ-distinct subnets and poll eks.describe_cluster until ACTIVE.
3. eks.create_nodegroup(clusterName=..., nodegroupName=..., nodeRole=<the node role>, subnets=[...]) -> 200 with status CREATING; poll eks.describe_nodegroup until ACTIVE.
4. Confirm the group's instances register as Ready nodes in the served cluster, then schedule a pod whose image lives in an ECR repository of the same account and confirm the pull succeeds.
Against the emulator the client is killed at its 60 s budget before step 3 or 4 yields anything.
Replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
