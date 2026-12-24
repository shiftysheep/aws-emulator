Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: cb1ee64b0e26731d73f708dace6710f5c1b85d64

# ecr__eks__logs: an EKS managed node group with AmazonEC2ContainerRegistryReadOnly never produces a registered, Ready worker node, so the ECR pull-through-cache pod flow reaches no verdict

> _Note: this issue was identified against the code base at commit `cb1ee64b0e26731d73f708dace6710f5c1b85d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: a CloudFormation-provisioned AWS::EKS::Nodegroup (eks CreateNodegroup) never yields a worker node that registers with the cluster, so nothing downstream of the deploy can be observed and the check is killed at its budget.

Failing check ids for this cause: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy

AWS: Smithy (service-com-amazonaws-eks-awswesleyfrontend): CreateNodegroup POST /clusters/{clusterName}/node-groups -> CreateNodegroupResponse{nodegroup: Nodegroup}; DescribeNodegroup GET /clusters/{clusterName}/node-groups/{nodegroupName} -> Nodegroup; errors ClientException/InvalidParameterException/InvalidRequestException/ResourceInUseException/ResourceLimitExceededException (400/409) and ServerException/ServiceUnavailableException (500/503). On real AWS the node group settles to status ACTIVE and the EC2 instances it launches join the cluster, so `aws eks update-kubeconfig --name <cluster>` followed by `kubectl get nodes -o json` reports at least one node carrying a status condition of type "Ready" with status "True". Once a node is Ready, a pod whose container image is a private ECR pull-through-cache repository (<proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest) is pulled using the node role's AmazonEC2ContainerRegistryReadOnly plus ecr:BatchImportUpstreamImage/ecr:CreateRepository permissions, the upstream image is mirrored into <prefix>/amazonlinux/amazonlinux, the container runs its command and the pod reaches phase "Succeeded". The data-plane half (node registration, kubelet image pull, pod phase) is not in the Smithy model: recorded behavior only — the recording shows a Ready node and a Succeeded pod.

Emulator: the stack deploy is accepted, but no worker node ever appears as Ready to the cluster's Kubernetes endpoint and no pod ever reaches a terminal phase, so the scenario never reaches either of its two assertions. The replay output for this check is only: "the check timed out: its process outlived its 60s budget and was killed" — the check is killed before it can produce a Ready-node or pod-phase verdict. No status, error code or error message is returned by any API call here; the divergence is the absence of an observable runnable data plane, not a refusal.

Why: a client that provisions an EKS managed node group and then waits for `kubectl get nodes` to report Ready (every EKS bring-up script, CDK/CloudFormation deploy gate and CI job does this) waits forever and then fails on a timeout rather than on an API error it could interpret. Anything that schedules work onto those nodes — in particular image pulls that exercise ECR pull-through-cache permissions — can never be exercised, so an entire class of EKS+ECR integration behavior is unobservable.

Fix: the eks service's node-group lifecycle (CreateNodegroup/DescribeNodegroup handlers and the nodegroup state that drives status and node registration) and the cluster's Kubernetes data-plane surface that serves `get nodes` and pod phases; the ECR side must mirror the upstream image into the pull-through-cache repository on first pull so the kubelet pull can succeed.

Related already-open issues that do NOT own this check's replay key (the suite did not mark it as covered by any of them), named here so a fixer can de-duplicate: 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261219T120003Z-ecr-eks-logs-the-ecr-read-only-managed-98fe00.md.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy (killed at its 60s budget; no Ready node, no terminal pod phase).

## Evidence
Expected (real AWS, per the recording the check encodes): after CREATE_COMPLETE of the stack holding AWS::EKS::Cluster + AWS::EKS::Nodegroup (node role with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy, AmazonEC2ContainerRegistryReadOnly and an inline ecr:BatchImportUpstreamImage/ecr:CreateRepository allow), `kubectl get nodes -o json` returns an item whose status.conditions contains {"type":"Ready","status":"True"} within the check's 420 s node-ready bound, and the test pod using the pull-through-cache image reaches status.phase == "Succeeded" within its 900 s bound.

Actual (emulator): no Ready node and no terminal pod phase are ever observed; the whole check is terminated by the harness. Verdict reported by the suite: [mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — "the check timed out: its process outlived its 60s budget and was killed". No AWS API call in the flow returned an error code or non-2xx status, so the divergence is purely the missing observable node/pod state.

## Steps to Reproduce
1. Create an IAM cluster role (trust eks.amazonaws.com, AmazonEKSClusterPolicy) and a node role (trust ec2.amazonaws.com, AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly, plus an inline allow of ecr:BatchImportUpstreamImage and ecr:CreateRepository on arn:aws:ecr:<region>:<account>:repository/<prefix>/*).
2. CreateStack with AWS::EKS::Cluster (EndpointPublicAccess true, AuthenticationMode API_AND_CONFIG_MAP, >=2 subnets in distinct AZs), AWS::EKS::Nodegroup (ScalingConfig 1/1/1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (EcrRepositoryPrefix <prefix>, UpstreamRegistryUrl public.ecr.aws); wait for CREATE_COMPLETE.
3. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <file>`.
4. Poll `kubectl --kubeconfig <file> get nodes -o json` for a node with condition Ready=True.
   -> Expected: a Ready node. Observed: none, ever.
5. `kubectl apply` a pod whose image is <ecr-proxy-host>/<prefix>/amazonlinux/amazonlinux:latest running `sh -c "echo pulled-ok"`, then poll `kubectl get pod <name> -o jsonpath={.status.phase}`.
   -> Expected: Succeeded. Observed: the pod never reaches Succeeded or Failed; the check is killed at its budget.
