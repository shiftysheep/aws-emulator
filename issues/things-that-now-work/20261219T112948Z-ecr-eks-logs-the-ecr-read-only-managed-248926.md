Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 264aab65c582d0e3d8f420ce4cad2c075876eb5a

# ecr__eks__logs: the ECR-read-only managed node group still never settles into an observable runnable data plane — the pull-through-cache deploy-and-pull flow reaches no verdict

> _Note: this issue was identified against the code base at commit `264aab65c582d0e3d8f420ce4cad2c075876eb5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: the CloudFormation-deployed EKS cluster + managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly — the flow that proves a pod can pull its image through an ECR pull-through cache repository — reaches no verdict at all. The check process outlives the suite's 60 s budget and is killed, so not one of its assertions is graded. The suite report lists this check under '### ecr__eks__logs' and marks it neither ALREADY FILED nor OWNED, so no open issue carries its replay key. The check's first statement is require_tools("kubectl", "aws") and it did not fail there, so this is not a missing-tool or runner-environment failure: both tools were present and the flow died later, inside waits the emulator serves.

Relation to what is already filed: a long run of still-open issues describes this same scenario (20261216T161935Z-, 20261217T032104Z-, 20261217T080224Z-, 20261217T083901Z-, 20261217T134422Z-, 20261217T141759Z-, 20261217T154823Z-, 20261217T210727Z-, 20261218T015133Z-, 20261218T030255Z-, 20261218T031108Z-, 20261218T040451Z-, 20261218T045734Z-, 20261218T071440Z-, 20261218T112734Z-, 20261218T143829Z-, 20261218T183327Z-, 20261219T040353Z-, 20261219T054420Z-, 20261219T082911Z-, 20261219T085916Z-, 20261219T095816Z- and 20261219T104626Z-ecr-eks-logs-the-ecr-read-only-managed-50bb62.md). None of them carries this replay's key — a killed check emits none — so the report does not mark the check owned and it is filed here rather than left unrun; a fixer should close it together with those. This is not a REOPENS: nothing here is refused that a fixed issue claimed to fix; the flow simply never answers.

AWS: the EKS Smithy model defines CreateNodegroup as POST /clusters/{clusterName}/node-groups with required clusterName, nodegroupName, subnets and nodeRole plus scalingConfig, instanceTypes, amiType and diskSize, and DescribeNodegroup as GET /clusters/{clusterName}/node-groups/{nodegroupName} answering nodegroup.status (CREATING → ACTIVE); CreateCluster is POST /clusters answering cluster.status (CREATING → ACTIVE). Everything past that is recorded behavior only: on AWS a stack holding AWS::IAM::Role (an eks.amazonaws.com cluster role with AmazonEKSClusterPolicy, and an ec2.amazonaws.com node role with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly plus an inline allow of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<prefix>/*), AWS::EKS::Cluster over two subnets in distinct AZs, AWS::EKS::Nodegroup (MinSize=MaxSize=DesiredSize=1, t3.medium, AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws) reaches CREATE_COMPLETE; `aws eks update-kubeconfig` then yields a usable kubeconfig, the node group's instance registers and GET /api/v1/nodes lists a node carrying condition {type: "Ready", status: "True"}, and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest pulls through the cache and ends in phase "Succeeded". The registry host is the host part of ecr:GetAuthorizationToken's authorizationData[0].proxyEndpoint, never a host assembled from the region; the prefix, cluster, role, node-group and pod names are per-run values filling that template, not part of the requirement.

Emulator: none of that sequence is graded. The replay verdict is 'Error: the check timed out: its process outlived its 60s budget and was killed' — there is no stack status, no nodegroup status, no node listing and no pod phase to compare against AWS. Hypothesis (neither the model nor the recording states which wait blocks): the flow's own budgets are the stack reaching a terminal CREATE status (up to 1800 s), then a worker node reaching Ready (up to 420 s), then the pod reaching a terminal phase (up to 900 s) — each far longer than the check's 60 s budget, so any one of them not converging promptly consumes the whole session. The emulator must make each of these observable in seconds, not on real-AWS timescales.

Why: a client cannot bring up an EKS data plane against the emulator at all here. No node ever becomes schedulable, so no workload runs; a user cannot verify that AmazonEC2ContainerRegistryReadOnly on the node role is what enables an ECR pull, nor tell 'the node role lacks the pull permission' apart from 'no node ever joined the cluster'. Any CI pipeline, CDK app or CloudFormation deployment gated on a Ready node hangs until its own timeout.

Fix: the EKS service's node-group state machine and its served cluster data plane — CreateNodegroup/DescribeNodegroup must settle a node group to ACTIVE promptly, the cluster's Kubernetes API must list the resulting node with a Ready=True condition, and a pod scheduled on it whose image names an ECR pull-through-cache repository must be pulled and run to a terminal phase — together with the CloudFormation AWS::EKS::Cluster / AWS::EKS::Nodegroup / AWS::ECR::PullThroughCacheRule resource handlers, which must reach CREATE_COMPLETE on the same timescale.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy

Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed'. No CloudFormation stack status, no DescribeNodegroup status, no GET /api/v1/nodes listing and no pod phase is produced — the check is cut off inside one of its waits. require_tools("kubectl", "aws") is the check's first call and it did not fail, so both tools were present.

Expected (AWS), in order:
1. The stack reaches CREATE_COMPLETE (cluster role, node role, AWS::EKS::Cluster, AWS::EKS::Nodegroup, AWS::ECR::PullThroughCacheRule).
2. DescribeNodegroup answers nodegroup.status ACTIVE.
3. `aws eks update-kubeconfig --name <cluster> --region <region>` succeeds.
4. `kubectl get nodes -o json` lists at least one node carrying condition {"type": "Ready", "status": "True"}.
5. `kubectl apply` of the test pod succeeds.
6. The pod reaches phase "Succeeded" (not "Failed"), having pulled <host>/<prefix>/amazonlinux/amazonlinux:latest, where <host> is the host part of ecr:GetAuthorizationToken's authorizationData[0].proxyEndpoint and <prefix> is the pull-through cache rule's EcrRepositoryPrefix — both per-run values filling that template, not literals.

The budgets the flow dies inside: stack terminal status up to 1800 s, node Ready up to 420 s, pod terminal phase up to 900 s, against a 60 s check budget — so the emulator must settle each stage in seconds.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite; observe ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy is killed at its 60 s budget with nothing graded.
2. By hand: create a CloudFormation stack containing an eks.amazonaws.com cluster role with AmazonEKSClusterPolicy; an ec2.amazonaws.com node role with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline allow of ecr:BatchImportUpstreamImage and ecr:CreateRepository on arn:<partition>:ecr:<region>:<account>:repository/<prefix>/*; an AWS::EKS::Cluster over two subnets in distinct AZs with EndpointPublicAccess true and AuthenticationMode API_AND_CONFIG_MAP; an AWS::EKS::Nodegroup with MinSize=MaxSize=DesiredSize=1, t3.medium, AL2023_x86_64_STANDARD; and an AWS::ECR::PullThroughCacheRule with EcrRepositoryPrefix <prefix> and UpstreamRegistryUrl public.ecr.aws. Time how long CREATE_COMPLETE takes.
3. Call DescribeNodegroup and expect nodegroup.status to reach ACTIVE within seconds.
4. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then `kubectl --kubeconfig <path> get nodes -o json`; expect a node with condition type=Ready status="True" within seconds.
5. Read ecr:GetAuthorizationToken's authorizationData[0].proxyEndpoint, build <host>/<prefix>/amazonlinux/amazonlinux:latest from it, and `kubectl apply` a pod with restartPolicy Never running `sh -c 'echo pulled-ok'` on that image.
6. Poll the pod phase; expect "Succeeded".
7. Re-replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy to confirm the fix.
