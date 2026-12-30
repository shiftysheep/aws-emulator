Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 1121c74f901901d4ba4682c73dd70e3a91fbfa72

# ec2__eks: an Auto Mode CreateCluster naming a node role IAM does not hold never answers — the whole auto-mode arm reaches no verdict inside a client session

> _Note: this issue was identified against the code base at commit `1121c74f901901d4ba4682c73dd70e3a91fbfa72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause in the eks crate's CreateCluster auto-mode (computeConfig) path, grounded in the only failing ec2__eks check this run that the report marks neither "ALREADY FILED" nor "OWNED by" (every other ec2__eks failure is owned by 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md, 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md or 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md).

Cause 1 of 1: an EKS Auto Mode cluster create — computeConfig {enabled: true, nodePools: [general-purpose], nodeRoleArn: <role>} together with kubernetesNetworkConfig.elasticLoadBalancing.enabled and storageConfig.blockStorage.enabled — produces no client-observable outcome in either arm: neither the positive control (a live node role, which must be accepted and read back) nor the negative arm (a node role IAM no longer holds, which must be refused) is ever reached. The client process is killed at its budget with nothing graded. Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
Related open issue of the same family: 20261217T212524Z-ec2-eks-eks-auto-mode-cluster-whose-node-role-does.md describes this same scenario, but the report marks this failure neither ALREADY FILED nor OWNED, so it does not carry its replay key; it is filed here so the cause is not lost.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster is POST /clusters, success code 200, with required name (ClusterName, length 1-100, pattern ^[0-9A-Za-z][A-Za-z0-9\-_]*$), roleArn and resourcesVpcConfig, optional computeConfig (ComputeConfigRequest), storageConfig and kubernetesNetworkConfig, and output member `cluster`; modelled errors ClientException 400, InvalidParameterException 400, ResourceInUseException 409, ResourceLimitExceededException 400, UnsupportedAvailabilityZoneException 400, ServerException 500, ServiceUnavailableException 503. The model does not state the node-role existence rule, so for that: recorded behavior only — the recording shows the accepted create answering 200 with cluster.status "CREATING" and cluster.computeConfig.nodeRoleArn echoing the request's node role, and the identical create whose computeConfig.nodeRoleArn names a role IAM does not hold refused 400 InvalidParameterException with the message "Provided NodeRole does not exist" (that whole sentence is fixed text, with no variable part), leaving no cluster behind — a subsequent DescribeCluster for that name answers ResourceNotFoundException (httpError 404) with the message "No cluster found for name: <name>.", whose fixed text is "No cluster found for name: " + the trailing period and whose variable part is the cluster name taken from the request. Both arms complete well inside one client session in the recording.
Emulator: no answer of any kind is observed. The replay detail is "the check timed out: its process outlived its 60s budget and was killed" — no 200 with CREATING, no InvalidParameterException refusal, and no terminal cluster status is ever read, so the call does not settle and the client is cut off mid-flow. (The 60s figure is this run's harness budget, a per-run value, not part of the requirement; the requirement is that the create answers and the cluster reaches a terminal status without further prompting.)
Why:      a client that creates an EKS Auto Mode cluster gets neither a cluster nor a diagnosis. The caller's own timeout and retry logic never fires because the operation never answers, so nothing can distinguish "the node role is wrong" from "the service is unreachable"; eksctl/cdk/`aws eks wait cluster-active` style orchestration hangs instead of converging, and the single rule this flow exists to prove — that Auto Mode validates computeConfig.nodeRoleArn against IAM before creating anything — is unobservable.
Fix:      the EKS CreateCluster handler's auto-mode (computeConfig) path in the eks crate — validate computeConfig.nodeRoleArn against IAM on the request and answer with InvalidParameterException "Provided NodeRole does not exist" without writing any cluster state; and the cluster activation/settlement machinery of the cluster slice, so an accepted auto-mode create reaches a terminal status promptly for a polling client instead of leaving the flow pending.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%). Service ec2__eks 8/22 (36%) with 14 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS, from the recording + Smithy):
  - Control arm: CreateCluster with computeConfig {enabled: true, nodePools: ["general-purpose"], nodeRoleArn: <live role>} -> HTTP 200, cluster.status == "CREATING", cluster.computeConfig.nodeRoleArn == the request's node role.
  - Negative arm: the identical request whose computeConfig.nodeRoleArn names a role deleted from IAM (iam.GetRole answers NoSuchEntity for it) -> HTTP 400 InvalidParameterException, Message == "Provided NodeRole does not exist" (all fixed text).
  - After the refusal: DescribeCluster(name=<refused name>) -> 404 ResourceNotFoundException, Message == "No cluster found for name: <name>." (fixed text around the request's cluster name).

Actual (emulator):
  Nothing is answered. The check is killed at its budget before any of the three outcomes above is observed — no status code, no error code, no terminal cluster status. The failure detail's fixed text is "the check timed out: its process outlived its 60s budget and was killed"; the 60s is this run's harness budget and the cluster/role names are per-run values.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/iam/eks clients at it.
1. Create a VPC with two subnets in distinct availability zones.
2. iam.create_role for the control plane (eks.amazonaws.com trust) with AmazonEKSClusterPolicy; iam.create_role twice for nodes (ec2.amazonaws.com trust) with AmazonEKSWorkerNodePolicy; delete the second node role and confirm iam.get_role answers NoSuchEntity for it.
3. Control arm: eks.create_cluster(name=<n1>, roleArn=<cluster role>, resourcesVpcConfig={subnetIds: [<2 subnets>]}, accessConfig={authenticationMode: "API"}, computeConfig={enabled: true, nodePools: ["general-purpose"], nodeRoleArn: <live node role>}, kubernetesNetworkConfig={elasticLoadBalancing:{enabled:true}}, storageConfig={blockStorage:{enabled:true}}, bootstrapSelfManagedAddons=False). Expect 200 with cluster.status "CREATING" and computeConfig.nodeRoleArn echoed.
4. Negative arm: the same request with name=<n2> and nodeRoleArn=<the deleted role's ARN>. Expect 400 InvalidParameterException "Provided NodeRole does not exist".
5. eks.describe_cluster(name=<n2>) -> expect 404 ResourceNotFoundException "No cluster found for name: <n2>.".
Against the emulator the client never gets past step 3/4 inside its session and is killed at its budget with nothing graded.
Replay: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
