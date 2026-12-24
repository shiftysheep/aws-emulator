Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: fe777cee7f39a63683dcaa7311f26bfd1d6276a6

# ec2__eks: the EKS Auto Mode CreateCluster flow (live node role control arm + nonexistent nodeRoleArn refusal) still reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `fe777cee7f39a63683dcaa7311f26bfd1d6276a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE root cause behind the only failing ec2__eks check the suite report marks neither "ALREADY FILED" nor "OWNED by".

=== Cause 1 of 1: an Auto Mode CreateCluster never answers inside one client session, so neither the accepted control create nor the dead-node-role refusal is graded ===
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster is POST /clusters with required name, roleArn and resourcesVpcConfig and optional accessConfig, computeConfig (ComputeConfigRequest: enabled / nodePools / nodeRoleArn), kubernetesNetworkConfig, storageConfig and bootstrapSelfManagedAddons; its modeled client errors include InvalidParameterException (HTTP 400) and ResourceNotFoundException (HTTP 404). Recorded behavior for this flow: an Auto Mode create (computeConfig.enabled=true, nodePools=["general-purpose"], nodeRoleArn=<a role IAM holds>, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, accessConfig.authenticationMode="API", bootstrapSelfManagedAddons=false) over two subnets in two zones is ACCEPTED synchronously — cluster.status "CREATING", cluster.computeConfig.nodeRoleArn echoing the requested ARN — while the identical request whose computeConfig.nodeRoleArn names a role IAM no longer holds is refused HTTP 400, code InvalidParameterException, message "Provided NodeRole does not exist" (fixed text in full, no variable part), and creates nothing: DescribeCluster for that name then answers ResourceNotFoundException "No cluster found for name: <name>." — fixed text apart from the cluster name taken from the request. All three answers are synchronous and fit in one short client session.
Emulator: nothing is graded at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Not the control create's CREATING status, not its nodeRoleArn echo, not the refusal's status/code/sentence, not the absence of a cluster afterwards. Hypothesis (neither the model nor the recording says which call held the budget): the control CreateCluster is the only retried call in the flow — the check re-attempts it with backoff while it keeps answering InvalidParameterException (to absorb IAM propagation) — so an Auto Mode create the emulator keeps refusing, or that never answers, consumes the whole session before the negative arm is reached.
Why:      a client provisioning an EKS Auto Mode cluster gets no usable answer: a valid Auto Mode request is never confirmed accepted (no CREATING cluster and no echoed nodeRoleArn to poll on), and the one documented refusal that says WHY the cluster did not come up — InvalidParameterException "Provided NodeRole does not exist" — is never produced, so a bad nodeRoleArn is indistinguishable from an unresponsive service and create-then-poll automation hangs until its own deadline.
Fix:      the eks crate's CreateCluster handler and its computeConfig/nodeRoleArn validation (services/service-com-amazonaws-eks-awswesleyfrontend), plus whatever in the create → describe path does not answer promptly: the Auto Mode request must be accepted synchronously with status CREATING and the echoed nodeRoleArn; a nodeRoleArn IAM does not hold must be refused synchronously HTTP 400 InvalidParameterException "Provided NodeRole does not exist" and must create nothing; DescribeCluster for that name must answer ResourceNotFoundException "No cluster found for name: <name>.". Several OPEN issues describe this same scenario and the suite report does not mark this check as owned by any of them, so they are named here rather than relied on: 20261223T182528Z-ec2-eks-the-eks-auto-mode-createcluster-flow-24f260.md, 20261223T125832Z-ec2-eks-the-eks-auto-mode-createcluster-flow-1172fd.md and 20261223T081709Z-ec2-eks-the-eks-auto-mode-createcluster-flow.md.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2344/3271 passed (71.7%); service ec2__eks 8/22 (36%) with 14 failures, of which this is the only one marked neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded — no response reached an assertion.

Expected (AWS):
  1. Control arm — CreateCluster(name=<n1>, roleArn=<cluster role>, resourcesVpcConfig={"subnetIds": [<two subnets in two zones>]}, accessConfig={"authenticationMode": "API"}, computeConfig={"enabled": true, "nodePools": ["general-purpose"], "nodeRoleArn": <live node role ARN>}, kubernetesNetworkConfig={"elasticLoadBalancing": {"enabled": true}}, storageConfig={"blockStorage": {"enabled": true}}, bootstrapSelfManagedAddons=false) answers 200 with cluster.status == "CREATING" and cluster.computeConfig.nodeRoleArn == the requested ARN.
  2. Negative arm — the identical request whose nodeRoleArn names a role deleted from IAM (iam.GetRole answers NoSuchEntity for it) is refused: HTTP 400, code InvalidParameterException, message "Provided NodeRole does not exist" (fixed text in full).
  3. DescribeCluster(name=<n2>) afterwards answers ResourceNotFoundException "No cluster found for name: <n2>." — fixed text apart from the name taken from the request.

Actual (emulator): no response graded; the client process was killed at the 60 s budget. The only retried call in the flow is the control CreateCluster, which the check re-attempts with exponential backoff while it answers InvalidParameterException.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks, ec2 and iam clients at it, with a VPC that has subnets in two availability zones.

1. iam.create_role for a cluster role trusting eks.amazonaws.com (attach AmazonEKSClusterPolicy) and two node roles trusting ec2.amazonaws.com (attach AmazonEKSWorkerNodePolicy). Delete one node role and confirm iam.get_role on it answers NoSuchEntity.
2. eks.create_cluster(name=<n1>, roleArn=<cluster role ARN>, resourcesVpcConfig={"subnetIds": [<subnet-a>, <subnet-b>]}, accessConfig={"authenticationMode": "API"}, computeConfig={"enabled": true, "nodePools": ["general-purpose"], "nodeRoleArn": <live node role ARN>}, kubernetesNetworkConfig={"elasticLoadBalancing": {"enabled": true}}, storageConfig={"blockStorage": {"enabled": true}}, bootstrapSelfManagedAddons=false) — expect a prompt 200 with cluster.status "CREATING" and the echoed nodeRoleArn.
3. Repeat the identical call as <n2> with nodeRoleArn = the DELETED node role's ARN — expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist" and no cluster created.
4. eks.describe_cluster(name=<n2>) — expect ResourceNotFoundException "No cluster found for name: <n2>.".
Time steps 2-4: against the emulator the client's 60 s session is consumed before step 3 is ever reached.

Re-replay check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
