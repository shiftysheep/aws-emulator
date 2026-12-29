Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 5c9040d027dff6bdf2f4f3f496294c578572bf63

# ecr__eks__logs: an EKS managed node group carrying AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR pull-through-cache pod scenario is killed at its budget

> _Note: this issue was identified against the code base at commit `5c9040d027dff6bdf2f4f3f496294c578572bf63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: the EKS managed-node-group data plane never becomes observable, so the deploy-and-pull scenario cannot reach any verdict and is killed when its process outlives the suite's 60s budget.

RELATED OPEN ISSUES: a long family of open issues already describes this same scenario reaching no verdict — most recently 20261219T131735Z-ecr-eks-logs-an-eks-managed-node-group-1d1a6a.md, and before it 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md and 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md. The replay report did not mark this failure as OWNED by any of them (none carries this check's replay key), so it is filed here with its replay key attached; a fixer should treat those issues as the same root cause and close them together rather than as separate work.

AWS: recorded behavior only — no Smithy constraint governs node registration. The recording's contract is: a CloudFormation stack declaring AWS::IAM::Role (node role with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline ecr:BatchImportUpstreamImage/ecr:CreateRepository grant), AWS::EKS::Cluster, AWS::EKS::Nodegroup (ScalingConfig 1/1/1, t3.medium, AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule reaches CREATE_COMPLETE; `aws eks update-kubeconfig` then yields a working kubeconfig; `kubectl get nodes -o json` reports at least one node with condition Ready=True; and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest reaches terminal phase Succeeded, the pull being authorised by the node role's ECR read-only permissions and served through the pull-through cache (which materialises the mirrored repository on first pull).

Emulator: the scenario never produces any of those observations within its budget. The check is killed with 'the check timed out: its process outlived its 60s budget and was killed' — no node ever reports Ready=True and no pod ever reaches a terminal phase, so the ECR-read-only pull assertion is never evaluated. Nothing in the emulator's responses refuses the request: the stack and node group are accepted, but no runnable, kubectl-observable data plane follows from them.

Why: a client that provisions a managed node group and waits on node readiness (as every EKS deployment tool does) waits forever and never schedules a pod, so the whole node-role-permissions contract — that AmazonEC2ContainerRegistryReadOnly is what lets a kubelet pull from a private ECR pull-through-cache repository — is unobservable and cannot be relied upon.

Fix: the EKS node-group lifecycle in the eks service state/handlers (CreateNodegroup and the node registration it must produce, including the node objects the cluster's kubectl surface serves and their Ready condition), and the pull-through-cache repository materialisation the first pull drives in the ecr service.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Failing check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy, verdict [mismatch].
Expected: after the CFN stack reaches CREATE_COMPLETE, `kubectl get nodes -o json` reports a node with conditions[].type=Ready and status='True' (the check polls for up to 420s at 15s intervals), and the test pod then reaches status.phase 'Succeeded' (polled up to 900s at 10s intervals), proving the node role's AmazonEC2ContainerRegistryReadOnly enabled a real pull of <registry>/<cache_prefix>/amazonlinux/amazonlinux:latest.
Actual: 'the check timed out: its process outlived its 60s budget and was killed' — neither the node-ready observation nor the pod-phase observation was ever satisfied, so no assertion in the check was reached.
Sibling checks in the same service that do reach verdicts (deploy-eks-cluster-without-logging-config-no-log-groups, eks-disabled-log-type-produces-no-log-group) show the control-plane calls themselves answer; only the node-group data plane is missing.

## Steps to Reproduce
1. Deploy a CloudFormation stack containing a cluster role (AmazonEKSClusterPolicy), a node role with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly and an inline ecr:BatchImportUpstreamImage/ecr:CreateRepository grant, an AWS::EKS::Cluster across >=2 subnets with EndpointPublicAccess, an AWS::EKS::Nodegroup (ScalingConfig 1/1/1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD) and an AWS::ECR::PullThroughCacheRule for upstream public.ecr.aws.
2. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`.
3. Poll `kubectl --kubeconfig <path> get nodes -o json` and observe that no item ever carries a Ready=True condition.
4. Apply a pod whose image is <ecr proxyEndpoint host>/<prefix>/amazonlinux/amazonlinux:latest and poll `kubectl get pod <name> -o jsonpath={.status.phase}`; it never reaches Succeeded or Failed.
5. Re-replay behavioral check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy to confirm the fix.
