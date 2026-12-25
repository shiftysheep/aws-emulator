Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 07c13c5943612b24c69b3be7b6932560e3f4fb1a

# ecr__eks__logs: the ECR-read-only managed node group never settles into an observable runnable data plane, so the pull-through-cache pod flow is killed at its budget

> _Note: this issue was identified against the code base at commit `07c13c5943612b24c69b3be7b6932560e3f4fb1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNodegroup

## Description
Cause 1 of 1: a CloudFormation-deployed EKS cluster plus managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into a data plane an operator can observe, so the whole scenario — deploy the stack, resolve the ECR proxy endpoint, let a pod pull its image through an ECR pull-through cache repository and run to completion — reaches no verdict inside the replay budget.

AWS:      Smithy: eks#NodegroupStatus values are CREATING, ACTIVE, UPDATING, DELETING, CREATE_FAILED, DELETE_FAILED, DEGRADED — a created node group leaves CREATING for a terminal status (ACTIVE on success, CREATE_FAILED on failure); nothing else is modelled about node readiness, so for the data plane this is recorded behavior only. The recording shows: CreateStack over AWS::IAM::Role x2, AWS::EKS::Cluster, AWS::EKS::Nodegroup and AWS::ECR::PullThroughCacheRule reaching a terminal stack status (CREATE_COMPLETE); ECR GetAuthorizationToken returning an authorizationData[0].proxyEndpoint that names the registry host for the account; `aws eks update-kubeconfig` yielding a kubeconfig that reaches the cluster's Kubernetes API; at least one node reporting a status condition type 'Ready' with status 'True'; and a pod whose image is <registry>/<cache-prefix>/amazonlinux/amazonlinux:latest reaching terminal phase 'Succeeded'.

Emulator: replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — none of the graded observables is reached. The scenario's graded waits are the CloudFormation DescribeStacks poll inside _deploy_cfn (predicate StackStatus in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}), then the node-readiness poll (`kubectl get nodes -o json`, predicate any condition Ready=True) and then the pod-phase poll (predicate phase in {Succeeded, Failed}); the budget is consumed with none of them satisfied, so neither the stack's terminal status nor a Ready node nor a terminal pod phase is ever observed. Hypothesis (neither the model nor the recording states it): the AWS::EKS::Cluster / AWS::EKS::Nodegroup stack never reaches a terminal status, and/or the cluster exposes no reachable Kubernetes API, so no node can ever be Ready and no pod can ever run. The successive open issues 20261219T104626Z-ecr-eks-logs-the-ecr-read-only-managed-50bb62.md, 20261219T095816Z-ecr-eks-logs-the-ecr-read-only-managed-0a0ccb.md and 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md describe this same scenario but do not carry this check's current replay key (the suite marked it neither OWNED nor ALREADY FILED); a triager may merge this with them.

Why:      a client cannot provision an EKS managed node group at all: the stack never settles and the cluster never yields a runnable node, so an IaC deploy that stands up a cluster and schedules any workload on it hangs with no diagnosis, and the ECR pull-through-cache pull path that the node role's AmazonEC2ContainerRegistryReadOnly permission is supposed to unlock can never be exercised.

Fix:      the EKS node-group lifecycle and its CloudFormation resource handlers — driving AWS::EKS::Cluster and AWS::EKS::Nodegroup to a terminal stack status, settling the node group's status out of CREATING, and exposing a cluster endpoint whose node objects report a Ready condition so a scheduled pod can reach a terminal phase.

Traces:   failing check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy (verdict mismatch, process killed at the 60 s budget).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1376/1613 passed (85.3%), 191 mismatched, 46 errored, bootstrap_signal false. Service heading `### ecr__eks__logs`: 12/17 (71%), 5 failed; four of those five carry an OWNED marker, this check carries no OWNED / ALREADY FILED marker.

[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Expected (AWS): the CFN stack reaches CREATE_COMPLETE; GetAuthorizationToken returns a proxyEndpoint naming the account's registry; `kubectl get nodes` shows a node with condition Ready=True within the scenario's 420 s node-readiness bound; the pull-through-cache pod reaches terminal phase 'Succeeded'.
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the DescribeStacks / node-readiness / pod-phase polls never complete, so no assertion past the stack launch is evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with AWS::IAM::Role for the cluster (AmazonEKSClusterPolicy) and for the nodes (AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy, AmazonEC2ContainerRegistryReadOnly plus ecr:BatchImportUpstreamImage/ecr:CreateRepository on <prefix>/*), AWS::EKS::Cluster over two subnets in distinct AZs, AWS::EKS::Nodegroup (1/1/1 scaling, t3.medium, AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule for public.ecr.aws.
3. Poll DescribeStacks for a terminal StackStatus. Observed: no terminal status inside the budget; the run is killed.
4. (Never reached) GetAuthorizationToken, build <registry>/<prefix>/amazonlinux/amazonlinux:latest, `aws eks update-kubeconfig --name <cluster>`, poll `kubectl get nodes -o json` for a Ready=True node, apply a pod using that image and poll its phase.
5. (Never reached) assert the pod's terminal phase is 'Succeeded'.
