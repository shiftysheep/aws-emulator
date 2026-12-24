Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: a300498405c9eeed4fc13c1cad56e26d053b15da

# ec2__eks: the EKS Auto Mode CreateCluster flow naming a node role IAM does not hold reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `a300498405c9eeed4fc13c1cad56e26d053b15da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause behind the only failing ec2__eks check the suite report marks neither "ALREADY FILED" nor "OWNED by", so no open issue carries its replay key.

=== Cause 1 of 1: an Auto Mode CreateCluster never answers inside a client session, so neither the accepted control create nor the dead-node-role refusal is graded ===
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster is POST /clusters with required name, roleArn and resourcesVpcConfig, plus accessConfig, computeConfig (ComputeConfigRequest, carrying enabled/nodePools/nodeRoleArn), kubernetesNetworkConfig, storageConfig and bootstrapSelfManagedAddons; its modeled client errors include InvalidParameterException (HTTP 400) and ResourceNotFoundException. Recorded behavior for this flow: an Auto Mode create (computeConfig.enabled=true, nodePools=['general-purpose'], nodeRoleArn=<a live role>, elasticLoadBalancing.enabled=true, blockStorage.enabled=true, accessConfig.authenticationMode='API', bootstrapSelfManagedAddons=false) over two subnets in two zones is ACCEPTED — the response's cluster.status is "CREATING" and cluster.computeConfig.nodeRoleArn echoes the requested role ARN — while the IDENTICAL request whose computeConfig.nodeRoleArn names a role IAM no longer holds is refused with HTTP 400, code InvalidParameterException and the message "Provided NodeRole does not exist" (entirely fixed text), and leaves no cluster: DescribeCluster on that name answers ResourceNotFoundException with "No cluster found for name: <name>." — fixed text apart from <name>, the cluster name from the request. All of this is answered synchronously, so one client session covers the control create, the refusal and the describe.
Emulator: the check reaches no verdict at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Nothing in the flow is graded: not the control create's CREATING status, not its nodeRoleArn echo, not the refusal's code or sentence, not the absence of a cluster afterwards. Hypothesis (neither model nor recording states which call held the budget): the control create is the only call the check retries — it backs off over eight attempts whenever CreateCluster answers InvalidParameterException (to absorb IAM propagation), which alone spans more than the 60 s budget, so an Auto Mode create that the emulator keeps refusing, or that never answers, consumes the whole session before the negative arm is ever reached.
Why:      a client that provisions an EKS Auto Mode cluster gets no usable answer: a valid Auto Mode request is not confirmed accepted (no CREATING cluster, no nodeRoleArn echo to key off), and the one documented refusal that tells an operator WHY their cluster did not come up — "Provided NodeRole does not exist" with InvalidParameterException — is never produced, so a bad nodeRoleArn is indistinguishable from an unresponsive service. Automation that creates and then polls hangs until its own deadline instead of failing fast.
Fix:      the eks crate's CreateCluster handler and its computeConfig/nodeRoleArn validation (services/service-com-amazonaws-eks-awswesleyfrontend), plus whatever in the create → describe path does not answer promptly: the Auto Mode request must be accepted with status CREATING and the echoed nodeRoleArn, a nodeRoleArn that IAM does not hold must be refused synchronously with InvalidParameterException "Provided NodeRole does not exist" and must create nothing, and DescribeCluster for that name must answer ResourceNotFoundException "No cluster found for name: <name>.". A long list of OPEN issues describes this same scenario without carrying this check's replay key — most recently 20261223T081709Z-ec2-eks-the-eks-auto-mode-createcluster-flow.md, 20261223T050836Z-ec2-eks-eks-auto-mode-cluster-create-never-settles-the.md and 20261222T114535Z-ec2-eks-the-auto-mode-createcluster-flow-live.md — none of which covers this check.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2342/3271 passed (71.6%); service ec2__eks 8/22 (36%) with 14 failures, of which this is the only one marked neither "ALREADY FILED" nor "OWNED by" (it is also one of only two such failures in the entire report).

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded.

Expected (AWS):
  1. Control arm — CreateCluster(name=<n1>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': [<two subnets in two zones>]}, accessConfig={'authenticationMode':'API'}, computeConfig={'enabled':True,'nodePools':['general-purpose'],'nodeRoleArn':<live role ARN>}, kubernetesNetworkConfig={'elasticLoadBalancing':{'enabled':True}}, storageConfig={'blockStorage':{'enabled':True}}, bootstrapSelfManagedAddons=False) returns cluster.status == 'CREATING' and cluster.computeConfig.nodeRoleArn == the requested ARN.
  2. Negative arm — the identical request with nodeRoleArn naming a role that was deleted from IAM (IAM GetRole answers NoSuchEntity for it) is refused: HTTP 400, code InvalidParameterException, message "Provided NodeRole does not exist" (fixed text).
  3. DescribeCluster(name=<n2>) afterwards answers ResourceNotFoundException "No cluster found for name: <n2>." — fixed text apart from the name from the request.

Actual (emulator): no response graded; the client process was killed at the 60 s budget. The only retried call in the flow is the control CreateCluster, which the check re-attempts up to eight times with exponential backoff while it answers InvalidParameterException.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks and iam clients at it, with a VPC that has subnets in two availability zones.

1. iam.create_role for a cluster role trusting eks.amazonaws.com (attach AmazonEKSClusterPolicy) and two node roles trusting ec2.amazonaws.com (attach AmazonEKSWorkerNodePolicy); delete one of the node roles and confirm iam.get_role on it answers NoSuchEntity.
2. eks.create_cluster(name=<n1>, roleArn=<cluster role ARN>, resourcesVpcConfig={'subnetIds': [<subnet-a>, <subnet-b>]}, accessConfig={'authenticationMode': 'API'}, computeConfig={'enabled': True, 'nodePools': ['general-purpose'], 'nodeRoleArn': <live node role ARN>}, kubernetesNetworkConfig={'elasticLoadBalancing': {'enabled': True}}, storageConfig={'blockStorage': {'enabled': True}}, bootstrapSelfManagedAddons=False). Expect a prompt 200 with cluster.status 'CREATING' and cluster.computeConfig.nodeRoleArn equal to the live node role ARN.
3. Repeat the identical call as <n2> with nodeRoleArn = the DELETED node role's ARN. Expect HTTP 400 InvalidParameterException with message "Provided NodeRole does not exist".
4. eks.describe_cluster(name=<n2>) — expect ResourceNotFoundException "No cluster found for name: <n2>.".
Time steps 2-4: against the emulator the client's 60 s session is consumed before step 3 is ever reached.

Re-replay check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
