Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# ecr__eks__logs: the ECR-read-only managed node group still never settles into an observable runnable data plane — the pull-through-cache pod flow is killed at its 60s budget with no verdict

> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: a CloudFormation-provisioned EKS cluster plus managed node group whose node role carries AmazonEKSWorkerNodePolicy / AmazonEKS_CNI_Policy / AmazonEC2ContainerRegistryReadOnly never produces an observable runnable data plane, so a pod scheduled on that node group pulling its image through an AWS::ECR::PullThroughCacheRule can never be graded at all.

AWS: after the stack reaches CREATE_COMPLETE, the node group settles — eks#DescribeNodegroup reports Nodegroup.status progressing CREATING -> ACTIVE (NodegroupStatus enum) for the node group created by eks#CreateNodegroup(clusterName, nodegroupName, nodeRole, subnets, scalingConfig, instanceTypes, amiType), and eks#DescribeCluster reports Cluster.status ACTIVE with Cluster.endpoint and Cluster.certificateAuthority.data. `aws eks update-kubeconfig --name <cluster> --region <region>` then builds a working kubeconfig from those two members. The in-cluster half is recorded behavior only (no Smithy model covers kubectl-observable state): `kubectl get nodes -o json` returns at least one node whose status.conditions[] contains {type: "Ready", status: "True"}, and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest (host taken from ecr#GetAuthorizationToken authorizationData[0].proxyEndpoint) pulls through the pull-through cache rule — ECR creates the mirrored repository <prefix>/amazonlinux/amazonlinux on first pull, the two actions the node role's inline grant names being ecr:BatchImportUpstreamImage and ecr:CreateRepository — and the pod runs its command to terminal phase Succeeded.

Emulator: the check reaches no assertion whatsoever. The replay verdict is 'the check timed out: its process outlived its 60s budget and was killed'. No node with Ready=True is ever observed and no pod ever reaches a terminal phase, so neither the node group settling into a runnable node nor the pull-through-cache pull is judged. There is no diverging HTTP status, error code or error message to quote: the emulator refuses nothing here — the flow is cut off inside a wait, never answering within a client session.

This ground is described by a long run of still-open issues, none of which the suite report marks as carrying this replay key (the check is marked neither OWNED nor ALREADY FILED), for example 20261219T054420Z-ecr-eks-logs-an-eks-managed-node-group-b9fa3d.md, 20261219T040353Z-ecr-eks-logs-the-eks-managed-node-group-60e6d5.md, 20261218T143829Z-ecr-eks-logs-the-ecr-read-only-managed-7a36d2.md and 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md; it is filed here rather than left unrun, and a fixer should close it together with those. It is not a refusal regression — nothing is refused.

Why: a client that provisions a managed node group and then schedules a workload on it — the entire point of a managed node group — never sees a node join the cluster and never sees a pod pull its image, so the AmazonEC2ContainerRegistryReadOnly node-role grant and the ECR pull-through cache it feeds are unusable and untestable against the emulator. Any CI or IaC flow that waits for a Ready node hangs until its own budget ends.

Fix: the EKS managed-node-group lifecycle handler and the served cluster data plane — the node group's progression to ACTIVE and the Node object it registers in the Kubernetes API the emulator serves, plus the pod image-pull path that resolves an ECR pull-through-cache reference and creates the mirrored repository on first pull — and the settling time of that whole path, which must fit inside a normal client session.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — 'Error: the check timed out: its process outlived its 60s budget and was killed'. It is the only failing check in this replay that the report marks neither OWNED nor ALREADY FILED.

Expected (AWS): stack CREATE_COMPLETE; DescribeNodegroup status ACTIVE; `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>` succeeds; `kubectl get nodes -o json` returns within 420s at least one item with status.conditions[] containing {type: "Ready", status: "True"}; `kubectl apply` of a Pod (restartPolicy Never) whose single container image is <ecr-proxy-host>/<prefix>/amazonlinux/amazonlinux:latest running `sh -c 'echo pulled-ok'` reaches status.phase == "Succeeded".

Actual (emulator): no node with Ready=True and no terminal pod phase ever appear; the check process is killed at its budget before any assertion is evaluated, so the scenario yields no verdict and no response to compare.

Stack contents exercised: AWS::IAM::Role (cluster role trusting eks.amazonaws.com, AmazonEKSClusterPolicy); AWS::IAM::Role (node role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on arn:<partition>:ecr:<region>:<account>:repository/<prefix>/*); AWS::EKS::Cluster (AccessConfig AuthenticationMode API_AND_CONFIG_MAP, BootstrapClusterCreatorAdminPermissions true, EndpointPublicAccess true, >=2 subnets in distinct AZs); AWS::EKS::Nodegroup (ScalingConfig Min/Max/Desired 1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD); AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
2. By hand: CreateStack with (a) a cluster IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy, (b) a node IAM role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<prefix>/*, (c) an AWS::EKS::Cluster over >=2 subnets in distinct AZs with AuthenticationMode API_AND_CONFIG_MAP, (d) an AWS::EKS::Nodegroup with MinSize/MaxSize/DesiredSize 1, t3.medium, AL2023_x86_64_STANDARD, and (e) an AWS::ECR::PullThroughCacheRule with EcrRepositoryPrefix <prefix> and UpstreamRegistryUrl public.ecr.aws.
3. Wait for CREATE_COMPLETE, then call DescribeNodegroup and observe whether status ever becomes ACTIVE.
4. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then poll `kubectl --kubeconfig <path> get nodes -o json` for an item with condition Ready=True (up to 420s).
5. Take the registry host from `aws ecr get-authorization-token` authorizationData[0].proxyEndpoint, `kubectl apply` a Pod whose container image is <host>/<prefix>/amazonlinux/amazonlinux:latest with command ["sh","-c","echo pulled-ok"], and poll `kubectl get pod <name> -o jsonpath={.status.phase}` for a terminal phase.
6. Observe that neither a Ready node nor a terminal pod phase ever appears and the flow consumes the whole client budget with no verdict.
