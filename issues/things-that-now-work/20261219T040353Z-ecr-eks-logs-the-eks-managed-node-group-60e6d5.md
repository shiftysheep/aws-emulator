Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 28d791996b64c70008b4d74023ec50ad027ed185

# ecr__eks__logs: the EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly still reaches no verdict — the pull-through-cache pod flow is killed at its budget

> _Note: this issue was identified against the code base at commit `28d791996b64c70008b4d74023ec50ad027ed185`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: a CloudFormation-provisioned EKS cluster + managed node group whose node role carries AmazonEKSWorkerNodePolicy / AmazonEKS_CNI_Policy / AmazonEC2ContainerRegistryReadOnly never produces an observable runnable data plane, so the ECR pull-through-cache pull from a pod reaches no verdict at all.
AWS: once the stack reaches CREATE_COMPLETE, DescribeNodegroup reports the node group ACTIVE, `aws eks update-kubeconfig` yields a kubeconfig whose server is the cluster endpoint, `kubectl get nodes` reports at least one node with condition Ready=True, and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest pulls through the AWS::ECR::PullThroughCacheRule (the mirrored repository <prefix>/amazonlinux/amazonlinux is created on first pull) and runs to a terminal phase Succeeded. Recorded behavior only for the in-cluster half (no Smithy model covers kubectl-observable node/pod state); the EKS model does cover the Nodegroup/Cluster status members the flow waits on.
Emulator: the check is killed with 'the check timed out: its process outlived its 60s budget and was killed'. No node-Ready and no terminal pod phase is ever observed, so neither the node group settling nor the pull-through pull can be judged. The same scenario is described by a long run of still-open issues (e.g. 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T032104Z-..., 20261218T143829Z-ecr-eks-logs-the-ecr-read-only-managed-7a36d2.md); none of them carries this replay's key and the suite report marks this check neither OWNED nor ALREADY FILED, so it is filed here rather than left unrun — the fixer should close it together with those.
Why: a client that provisions a node group and schedules a workload on it — the entire point of a managed node group — can never see a node join the cluster or a pod pull its image, so the ECR read-only node-role grant and the pull-through cache it feeds are unusable and untestable against the emulator.
Fix: the EKS managed-node-group lifecycle and the served cluster data plane (the node group's progression to ACTIVE and the node object it registers in the cluster the emulator serves, plus the pod-image pull that resolves an ECR pull-through-cache reference and creates the mirrored repository on first pull), and the settling time that path takes.
Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check deploys a stack with AWS::IAM::Role (cluster role) + AWS::IAM::Role (node role with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy, AmazonEC2ContainerRegistryReadOnly and an inline ecr:BatchImportUpstreamImage/ecr:CreateRepository grant) + AWS::EKS::Cluster (AuthenticationMode API_AND_CONFIG_MAP) + AWS::EKS::Nodegroup (1 x t3.medium, AL2023_x86_64_STANDARD) + AWS::ECR::PullThroughCacheRule (upstream public.ecr.aws), then runs `aws eks update-kubeconfig`, polls `kubectl get nodes -o json` for a node with Ready=True (420s window) and applies a pod using <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest, waiting for a terminal pod phase. Expected: node Ready=True and pod phase Succeeded with 'pulled-ok'. Actual: the flow produces no node-Ready and no pod phase before the process is killed.

## Steps to Reproduce
Boot the emulator from this checkout and replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy. By hand: CreateStack with the cluster role, the node role carrying AmazonEC2ContainerRegistryReadOnly, an AWS::EKS::Cluster over the default VPC subnets, an AWS::EKS::Nodegroup (MinSize/MaxSize/DesiredSize 1) and an AWS::ECR::PullThroughCacheRule for public.ecr.aws; wait for CREATE_COMPLETE, DescribeNodegroup for ACTIVE, run `aws eks update-kubeconfig --name <cluster>` and `kubectl get nodes -o json` and look for a node with condition Ready=True; then `kubectl apply` a pod whose image is <ecr-proxy-host>/<prefix>/amazonlinux/amazonlinux:latest running `sh -c 'echo pulled-ok'` and poll for its terminal phase.
