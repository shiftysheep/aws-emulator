Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: e37e57315e5566b21ceb8b40d6b60715c7c73123

# ec2__eks: the Auto Mode CreateCluster flow (live-node-role control arm + nonexistent nodeRoleArn refusal) reaches no verdict — the check outlives its 60 s budget

> _Note: this issue was identified against the code base at commit `e37e57315e5566b21ceb8b40d6b60715c7c73123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
One net-new root cause. The failing check is marked neither ALREADY FILED nor OWNED in the replay report, so no open issue carries its replay key.

=== Cause 1 of 1: an EKS Auto Mode CreateCluster never settles, so neither the control create nor the dead-node-role refusal is ever observed ===

AWS: Smithy models CreateCluster as POST /clusters with a `computeConfig` member (ComputeConfigRequest: enabled, nodePools, nodeRoleArn) and errors ClientException (400), InvalidParameterException (400), ResourceInUseException (409), ResourceLimitExceededException (400), ServerException (500), ServiceUnavailableException (503), UnsupportedAvailabilityZoneException (400). AWS answers CreateCluster SYNCHRONOUSLY: a well-formed Auto Mode request (computeConfig.enabled=true, nodePools=["general-purpose"], a live nodeRoleArn, elasticLoadBalancing.enabled=true, blockStorage.enabled=true, accessConfig.authenticationMode=API) returns 200 immediately with cluster.status `CREATING` and cluster.computeConfig.nodeRoleArn echoing the request, and the cluster then progresses to ACTIVE asynchronously. The identical request naming a node role IAM does not hold is REFUSED up front with HTTP 400 `InvalidParameterException` and the message `Provided NodeRole does not exist` — fixed text, no variable part — and leaves no cluster behind, so DescribeCluster on that name answers `ResourceNotFoundException` with the message `No cluster found for name: <name>.` (fixed text `No cluster found for name: ` plus the requested cluster name from the request and a trailing period). Recorded behavior only for the refusal sentence and the not-found sentence; the status codes and error shapes are modeled.

Emulator: nothing in that sequence is ever observed. The check is killed at its budget — `the check timed out: its process outlived its 60s budget and was killed` — before the nodeRoleArn refusal is reached. The create-and-poll prefix (create role, create the control cluster, wait for it to leave CREATING) consumes the caller's whole session: the emulator's CreateCluster/DescribeCluster path does not let an Auto Mode create settle, and the per-cluster teardown poll (delete_cluster, then DescribeCluster until ResourceNotFoundException) does not converge either, so the negative arm is never reached and no refusal code or sentence is ever produced.

Why: a client that validates its Auto Mode configuration by submitting it — the normal way to discover a stale nodeRoleArn before wiring a node pool — gets no answer at all. It cannot distinguish "accepted and provisioning" from "refused", cannot read back computeConfig.nodeRoleArn, and cannot rely on a refused create leaving no cluster, so a retry loop around CreateCluster either hangs or orphans clusters.

Fix: the EKS CreateCluster handler and the cluster state machine behind it — the Auto Mode create must answer synchronously with status CREATING, the nodeRoleArn must be validated against IAM at admission time and refused with InvalidParameterException / `Provided NodeRole does not exist` without creating state, and the CREATING→ACTIVE and DELETING→gone transitions must complete inside one client session instead of stalling.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

Related open issues that describe a similar-looking stall but do NOT carry this check's replay key (the report marks the check neither ALREADY FILED nor OWNED): 20261217T212524Z-ec2-eks-eks-auto-mode-cluster-whose-node-role-does.md, 20261224T042629Z-ec2-eks-eks-auto-mode-create-naming-a-deleted-node.md, 20261224T111700Z-ec2-eks-the-auto-mode-createcluster-flow-live-fdb009.md.

## Evidence
Expected: (a) CreateCluster with computeConfig {enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live role>} returns 200 with cluster.status == "CREATING" and cluster.computeConfig.nodeRoleArn == the live role ARN; (b) the same request with a nodeRoleArn IAM no longer holds is refused HTTP 400 InvalidParameterException with message exactly "Provided NodeRole does not exist"; (c) DescribeCluster on the refused name answers ResourceNotFoundException with message "No cluster found for name: <refused name>.".

Actual: no response at all for any of the three. The replay reports `Error: the check timed out: its process outlived its 60s budget and was killed`. The check never advanced past the control create/poll prefix, so the refusal code, the refusal message and the not-found message were never produced.

## Steps to Reproduce
1. Build and boot the emulator; replay the behavioral suite.
2. Replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
3. By hand: create an EKS cluster role (eks.amazonaws.com trust, AmazonEKSClusterPolicy) and two EC2 node roles (AmazonEKSWorkerNodePolicy); delete one of the node roles and confirm IAM GetRole answers NoSuchEntity.
4. Call CreateCluster with accessConfig.authenticationMode=API, computeConfig {enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false and two AZ-distinct subnets. Observe whether it returns promptly with status CREATING, and whether DescribeCluster ever reports it leaving CREATING.
5. Call the identical CreateCluster naming the DELETED node role and observe the response: expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist".
6. DescribeCluster the refused name and observe ResourceNotFoundException "No cluster found for name: <name>.".
