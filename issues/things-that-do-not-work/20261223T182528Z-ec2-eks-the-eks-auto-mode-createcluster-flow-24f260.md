Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 0b4ff0775b07369588dfa130f87d5173dfc80bfa

# ec2__eks: the EKS Auto Mode CreateCluster flow (live-node-role control arm + nonexistent nodeRoleArn refusal) reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `0b4ff0775b07369588dfa130f87d5173dfc80bfa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE root cause behind the only failing ec2__eks check that the suite report marks neither "ALREADY FILED" nor "OWNED by", so no open issue carries its replay key.

=== Cause 1 of 1: an Auto Mode CreateCluster never answers inside one client session, so neither the accepted control create nor the dead-node-role refusal is graded ===
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster is POST /clusters, required members name, roleArn, resourcesVpcConfig, with optional accessConfig, computeConfig (ComputeConfigRequest: enabled / nodePools / nodeRoleArn), kubernetesNetworkConfig, storageConfig, bootstrapSelfManagedAddons; modeled client errors include InvalidParameterException (HTTP 400) and ResourceNotFoundException (HTTP 404). Recorded behavior for this flow: an Auto Mode create (computeConfig.enabled=true, nodePools=["general-purpose"], nodeRoleArn=<a role IAM holds>, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, accessConfig.authenticationMode="API", bootstrapSelfManagedAddons=false) over two subnets in two zones is ACCEPTED synchronously — cluster.status is "CREATING" and cluster.computeConfig.nodeRoleArn echoes the requested ARN — while the IDENTICAL request whose computeConfig.nodeRoleArn names a role IAM no longer holds is refused with HTTP 400, code InvalidParameterException and message "Provided NodeRole does not exist" (entirely fixed text, no variable part), creating nothing: DescribeCluster on that name then answers ResourceNotFoundException with "No cluster found for name: <name>." — fixed text apart from <name>, the cluster name taken from the request. All three answers are synchronous, so one client session covers the control create, the refusal and the describe.
Emulator: the check reaches no verdict at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Nothing is graded: not the control create's CREATING status, not its nodeRoleArn echo, not the refusal's status/code/sentence, not the absence of a cluster afterwards. Hypothesis (neither the model nor the recording says which call held the budget): the control CreateCluster is the only retried call in the flow — the check re-attempts it up to eight times with exponential backoff while it keeps answering InvalidParameterException (to absorb IAM propagation), which alone outruns the 60 s budget — so an Auto Mode create the emulator keeps refusing, or that never answers, consumes the whole session before the negative arm is reached.
Why:      a client provisioning an EKS Auto Mode cluster gets no usable answer. A valid Auto Mode request is never confirmed accepted (no CREATING cluster and no nodeRoleArn echo to poll on), and the one documented refusal that tells an operator WHY the cluster did not come up — InvalidParameterException "Provided NodeRole does not exist" — is never produced, so a bad nodeRoleArn is indistinguishable from an unresponsive service; create-then-poll automation hangs until its own deadline instead of failing fast.
Fix:      the eks crate's CreateCluster handler and its computeConfig/nodeRoleArn validation (services/service-com-amazonaws-eks-awswesleyfrontend), plus whatever in the create → describe path does not answer promptly. The Auto Mode request must be accepted synchronously with status CREATING and the echoed nodeRoleArn; a nodeRoleArn IAM does not hold must be refused synchronously with HTTP 400 InvalidParameterException "Provided NodeRole does not exist" and must create nothing; DescribeCluster for that name must answer ResourceNotFoundException "No cluster found for name: <name>.". A long list of OPEN issues describes this same scenario without carrying this check's replay key — most recently 20261223T125832Z-ec2-eks-the-eks-auto-mode-createcluster-flow-1172fd.md, 20261223T081709Z-ec2-eks-the-eks-auto-mode-createcluster-flow.md and 20261223T050836Z-ec2-eks-eks-auto-mode-cluster-create-never-settles-the.md — none of which covers this check, so it is filed here and those are named rather than relied on.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 378/441 passed (85.7%); service ec2__eks 8/22 (36%) with 14 failures, of which this is the only one marked neither "ALREADY FILED" nor "OWNED by" (one of only two such failures in the whole report).

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded — no response reached an assertion.

Expected (AWS):
  1. Control arm — CreateCluster(name=<n1>, roleArn=<cluster role>, resourcesVpcConfig={"subnetIds": [<two subnets in two zones>]}, accessConfig={"authenticationMode": "API"}, computeConfig={"enabled": true, "nodePools": ["general-purpose"], "nodeRoleArn": <live node role ARN>}, kubernetesNetworkConfig={"elasticLoadBalancing": {"enabled": true}}, storageConfig={"blockStorage": {"enabled": true}}, bootstrapSelfManagedAddons=false) answers 200 with cluster.status == "CREATING" and cluster.computeConfig.nodeRoleArn == the requested ARN.
  2. Negative arm — the identical request whose nodeRoleArn names a role deleted from IAM (iam.GetRole answers NoSuchEntity for it) is refused: HTTP 400, code InvalidParameterException, message "Provided NodeRole does not exist" (fixed text in full).
  3. DescribeCluster(name=<n2>) afterwards answers ResourceNotFoundException "No cluster found for name: <n2>." — fixed text apart from the name from the request.

Actual (emulator): no response graded; the client process was killed at the 60 s budget. The only retried call in the flow is the control CreateCluster, which the check re-attempts up to eight times with exponential backoff while it answers InvalidParameterException.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks, ec2 and iam clients at it, with a VPC that has subnets in two availability zones.

1. iam.create_role for a cluster role trusting eks.amazonaws.com (attach AmazonEKSClusterPolicy) and two node roles trusting ec2.amazonaws.com (attach AmazonEKSWorkerNodePolicy). Delete one node role and confirm iam.get_role on it answers NoSuchEntity.
2. eks.create_cluster(name=<n1>, roleArn=<cluster role ARN>, resourcesVpcConfig={"subnetIds": [<subnet-a>, <subnet-b>]}, accessConfig={"authenticationMode": "API"}, computeConfig={"enabled": true, "nodePools": ["general-purpose"], "nodeRoleArn": <live node role ARN>}, kubernetesNetworkConfig={"elasticLoadBalancing": {"enabled": true}}, storageConfig={"blockStorage": {"enabled": true}}, bootstrapSelfManagedAddons=false) — expect a prompt 200 with cluster.status "CREATING" and the echoed nodeRoleArn.
3. Repeat the identical call as <n2> with nodeRoleArn = the DELETED node role's ARN — expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist".
4. eks.describe_cluster(name=<n2>) — expect ResourceNotFoundException "No cluster found for name: <n2>.".
Time steps 2-4: against the emulator the client's 60 s session is consumed before step 3 is ever reached.

Re-replay check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
