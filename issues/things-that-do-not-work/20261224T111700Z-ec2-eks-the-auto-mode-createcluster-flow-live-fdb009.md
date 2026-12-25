Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7931ecfa72bb42c6f4285474f6e71af72c7814d4

# ec2__eks: the Auto Mode CreateCluster flow (live-node-role control arm + nonexistent nodeRoleArn refusal) never settles — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `7931ecfa72bb42c6f4285474f6e71af72c7814d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1 — an EKS Auto Mode CreateCluster sequence never reaches an answer inside one client session, so neither the accepted control create nor the `Provided NodeRole does not exist` refusal can be observed. Failing check id: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS: Smithy (com-amazonaws-eks-awswesleyfrontend) models CreateCluster as POST /clusters -> 200 with `cluster`, errors ClientException/InvalidParameterException/ResourceInUseException/ResourceLimitExceededException/ServerException/ServiceUnavailableException/UnsupportedAvailabilityZoneException, and `computeConfig` of type ComputeConfigRequest (the Auto Mode member carrying `enabled`, `nodePools`, `nodeRoleArn`). On AWS an Auto Mode CreateCluster that names a cluster role and a node role IAM really holds is ACCEPTED synchronously: it answers 200 with cluster.status = "CREATING" and echoes computeConfig.nodeRoleArn, and the control-plane then settles to ACTIVE asynchronously. The same request naming a node role IAM no longer holds is REFUSED synchronously with HTTP 400 InvalidParameterException and the message `Provided NodeRole does not exist` — fixed text in full, no variable part — and leaves no cluster behind, so a follow-up DescribeCluster answers 404 ResourceNotFoundException with `No cluster found for name: <name>.` (fixed text `No cluster found for name: ` + the requested cluster name from the request + `.`). Every one of these answers is immediate; nothing in the model or the recording makes the caller wait for the cluster to settle before the next control-plane call is answered.

Emulator: the whole flow produces no answer at all. The replayed check is killed by the harness with `the check timed out: its process outlived its 60s budget and was killed`, so no verdict is reached on either arm. The emulator's control-plane calls in this sequence (CreateCluster with computeConfig + DescribeCluster + DeleteCluster) do not complete within the client session: Hypothesis: either the Auto Mode control create is not accepted on the first attempt and the check's bounded InvalidParameterException retry (sleeps of 1,2,4,8,16,20,20 s) consumes the session, or a created/deleted cluster never leaves its transitional state so the describe-poll never terminates. The recorded evidence is only the kill at 60 s; the status, error code and message of each individual call were never produced.

Why: a client cannot use EKS Auto Mode against the emulator at all. A create that AWS accepts in one round trip either never returns usable state or never becomes reachable, and the one negative that AWS answers in a single 400 (`Provided NodeRole does not exist`) is never delivered — so a client that validates node roles by issuing the create gets a hang instead of a refusal, and tooling that polls CreateCluster -> DescribeCluster -> ACTIVE/absent never terminates.

Fix: the EKS CreateCluster handler and its Auto Mode (computeConfig) validation must answer synchronously — accept a create whose nodeRoleArn exists in IAM (200, status CREATING, computeConfig echoed) and refuse one whose nodeRoleArn does not with 400 InvalidParameterException `Provided NodeRole does not exist` without recording a cluster; and the cluster-state component must advance CREATING -> ACTIVE and DELETING -> absent on a timescale a polling client can observe, rather than leaving the resource in a transitional state for the life of the session.

Note: several open issues describe this same auto-mode arm (most recently 20261224T042629Z-ec2-eks-eks-auto-mode-create-naming-a-deleted-node.md, 20261223T192355Z-ec2-eks-the-eks-auto-mode-createcluster-flow-d9af24.md and 20261222T002908Z-ec2-eks-the-auto-mode-createcluster-negative-positive.md), but the replay report does not mark this check as owned by any of them, so it is filed here and those are named for cross-reference.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Expected (AWS): CreateCluster with computeConfig {enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live role>} answers HTTP 200 with cluster.status == "CREATING" and cluster.computeConfig.nodeRoleArn == the requested role; the identical request with a node role IAM no longer holds answers HTTP 400 InvalidParameterException, Message == "Provided NodeRole does not exist"; DescribeCluster on the refused name then answers HTTP 404 ResourceNotFoundException, Message == "No cluster found for name: <requested name>."

Actual (emulator): no response is observed for any arm — the replayed check is killed: "the check timed out: its process outlived its 60s budget and was killed". Neither the acceptance nor the InvalidParameterException refusal is ever delivered within a client session.

## Steps to Reproduce
1. Create an EKS cluster role trusting eks.amazonaws.com with AmazonEKSClusterPolicy, and two EC2 node roles with AmazonEKSWorkerNodePolicy; delete the second node role and confirm IAM GetRole answers NoSuchEntity for it.
2. Call eks:CreateCluster with name=<new>, roleArn=<cluster role>, resourcesVpcConfig.subnetIds=[two subnets in distinct zones], accessConfig.authenticationMode=API, computeConfig={enabled:true,nodePools:["general-purpose"],nodeRoleArn:<live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false. Expect an immediate 200 with status CREATING.
3. Issue the identical request with nodeRoleArn=<the deleted node role>. Expect an immediate 400 InvalidParameterException "Provided NodeRole does not exist".
4. Call eks:DescribeCluster on the refused name. Expect 404 ResourceNotFoundException "No cluster found for name: <name>."
5. Observe instead that the sequence never completes inside a 60 s client session.
