Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ecr__eks__logs: the ECR-read-only managed node group never settles into an observable runnable data plane, so the pull-through-cache pod flow is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: the CloudFormation-deployed EKS cluster + managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly, used to prove a pod can pull its image through an ECR pull-through cache repository, never reaches any verdict — the check process outlives the suite's 60 s budget and is killed. The suite report lists this check under '### ecr__eks__logs' and marks it neither ALREADY FILED nor OWNED, so no open issue's replay key carries it. The check calls require_tools("kubectl", "aws") first and did not fail there, so this is not a missing-tool failure: the runner had both tools and the flow died later, inside the emulator-served waits.

Relation to what is already filed: a long run of still-open issues describes this same scenario (20261216T161935Z-, 20261217T032104Z-, 20261217T080224Z-, 20261217T083901Z-, 20261217T134422Z-, 20261217T141759Z-, 20261217T154823Z-, 20261217T210727Z-, 20261218T015133Z-, 20261218T030255Z-, 20261218T031108Z-, 20261218T040451Z-, 20261218T045734Z-, 20261218T071440Z-, 20261218T112734Z-, 20261218T143829Z-, 20261218T183327Z-, 20261219T040353Z-, 20261219T054420Z-, 20261219T082911Z- and 20261219T085916Z-ecr-eks-logs-the-ecr-read-only-managed-6ea69e.md). None of them carries this replay's key — a killed check emits none — so the report does not mark the check owned and it is filed here rather than left unrun; a fixer should close it together with those. Not a REOPENS: nothing is refused here that a fixed issue claimed to fix; the flow never answers.

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model) models CreateNodegroup as POST /clusters/{clusterName}/node-groups with required clusterName, nodegroupName, subnets and nodeRole, plus scalingConfig, instanceTypes, amiType and diskSize, and DescribeNodegroup as GET /clusters/{clusterName}/node-groups/{nodegroupName} answering nodegroup.status; CreateCluster is POST /clusters. Behavior beyond the model is recorded behavior only: on AWS a stack containing AWS::IAM::Role (cluster role + node role with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly), AWS::EKS::Cluster, AWS::EKS::Nodegroup (MinSize=MaxSize=DesiredSize=1, t3.medium, AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule reaches CREATE_COMPLETE; `aws eks update-kubeconfig` then yields a working kubeconfig, the node group's single instance registers and reports a node condition type=Ready status="True" via GET /api/v1/nodes, and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest pulls through the cache and ends in phase "Succeeded". The registry host comes from ecr:GetAuthorizationToken's authorizationData[0].proxyEndpoint, never from a host built out of the region; the prefix, cluster, role, node-group and pod names are per-run values, not part of the requirement.

Emulator: nothing in that sequence is graded. The replay verdict is 'Error: the check timed out: its process outlived its 60s budget and was killed' — there is no stack status, no nodegroup status, no node list and no pod phase to compare. Hypothesis (neither the model nor the recording states which wait blocks): the flow's own waits are the stack reaching a terminal CREATE status (up to 1800 s), then a worker node reaching Ready (up to 420 s), then the pod reaching a terminal phase (up to 900 s) — each far longer than the 60 s budget, so any one of them not converging promptly eats the whole session. The emulator must make each of these observable in seconds, not in real-AWS timescales.

Why: a client cannot bring up an EKS data plane against the emulator at all here. No node ever becomes schedulable, so no workload runs; a user cannot verify that AmazonEC2ContainerRegistryReadOnly on the node role is what enables an ECR pull, nor distinguish 'the node role lacks the pull permission' from 'no node ever joined the cluster'. Any CI pipeline or CDK/CFN deployment gated on a Ready node hangs until its own timeout.

Fix: the EKS service's node-group state machine and the served cluster data plane — CreateNodegroup/DescribeNodegroup must settle a node group to ACTIVE promptly, the cluster's Kubernetes API must list the resulting node with a Ready=True condition, and a pod scheduled on it whose image names an ECR pull-through-cache repository must be pulled and run to a terminal phase; the CloudFormation AWS::EKS::Cluster / AWS::EKS::Nodegroup / AWS::ECR::PullThroughCacheRule resource handlers must reach CREATE_COMPLETE on the same timescale.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — no CloudFormation stack status, no nodegroup status, no /api/v1/nodes listing and no pod phase is produced; the check is cut off inside one of its waits.
Expected (AWS), in order: the stack reaches CREATE_COMPLETE; `aws eks update-kubeconfig --name <cluster>` succeeds; GET /api/v1/nodes lists at least one node carrying condition {type: "Ready", status: "True"}; `kubectl apply` of the test pod succeeds; the pod reaches phase "Succeeded" (not "Failed"), having pulled <host>/<prefix>/amazonlinux/amazonlinux:latest where <host> is the host part of ecr:GetAuthorizationToken's authorizationData[0].proxyEndpoint and <prefix> is the pull-through cache's EcrRepositoryPrefix — both per-run values filling that template.
The budgets the flow dies inside: stack terminal status up to 1800 s, node Ready up to 420 s, pod terminal phase up to 900 s, against a 60 s check budget.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite; observe ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy is killed at its 60 s budget with nothing graded (require_tools("kubectl","aws") passed, so both tools were present).
2. By hand: create a stack with an EKS cluster role, a node role carrying AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly (plus ecr:BatchImportUpstreamImage/ecr:CreateRepository on repository/<prefix>/*), an AWS::EKS::Cluster over two subnets in distinct AZs, an AWS::EKS::Nodegroup (MinSize=MaxSize=DesiredSize=1, t3.medium, AL2023_x86_64_STANDARD) and an AWS::ECR::PullThroughCacheRule with UpstreamRegistryUrl public.ecr.aws. Time how long CREATE_COMPLETE takes.
3. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>` and then `kubectl get nodes -o json`; expect a node with condition type=Ready status="True" within seconds, not minutes.
4. Read ecr:GetAuthorizationToken's authorizationData[0].proxyEndpoint, build <host>/<prefix>/amazonlinux/amazonlinux:latest from it and apply a pod running `sh -c 'echo pulled-ok'` with restartPolicy Never.
5. Poll the pod phase; expect it to reach "Succeeded".
6. Re-replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy to confirm the fix.
