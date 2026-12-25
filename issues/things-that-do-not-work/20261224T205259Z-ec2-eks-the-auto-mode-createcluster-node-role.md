Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ec2__eks: the Auto Mode CreateCluster node-role refusal reaches no verdict — the flow is killed at its budget with nothing graded

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE root cause, grounded in the single check the suite report lists under '### ec2__eks' and marks neither ALREADY FILED nor OWNED by any open issue's replay key. Number of causes to close before submitting: 1. (The other thirteen ec2__eks failures are marked OWNED and are not part of this issue.)

=== Cause 1 of 1: an EKS Auto Mode create naming a node role IAM no longer holds never produces a graded answer ===
Failing check id: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
AWS:      Smithy models CreateCluster (POST /clusters -> 200 {cluster: Cluster}) with resourcesVpcConfig, accessConfig, computeConfig (enabled, nodePools, nodeRoleArn), kubernetesNetworkConfig and storageConfig, erroring ResourceInUseException (409), ResourceLimitExceededException (400), InvalidParameterException (400), ClientException (400), ServerException (500), ServiceUnavailableException (503), UnsupportedAvailabilityZoneException (400); DescribeCluster (GET /clusters/{name}) errors ResourceNotFoundException (404). Recorded behavior: an Auto Mode create whose computeConfig.nodeRoleArn names a role IAM does NOT hold is refused InvalidParameterException with the message 'Provided NodeRole does not exist' — entirely fixed text, no variable parts — and leaves NO cluster behind, so DescribeCluster of that name answers ResourceNotFoundException 'No cluster found for name: <name>.' ('No cluster found for name: ' is fixed; <name> is the requested name). The identical create with a LIVE node role is accepted, returns cluster.status 'CREATING' and reads computeConfig.nodeRoleArn back verbatim.
Emulator: nothing in that sequence is graded. The replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — no status code, no error code and no message for the accepted control create, for the refused create, or for the post-refusal DescribeCluster. Hypothesis (neither the model nor the recording states where it stalls): either the positive-control create is answered InvalidParameterException and spun through its eight-attempt propagation retry, or the cleanup's DeleteCluster never makes the cluster leave DescribeCluster, and one of those consumes the whole client session.
Why:      this is the misconfiguration an operator hits every time an Auto Mode cluster is created from a template whose node role was renamed or deleted. A client gets neither AWS's refusal nor an accepted create but a call that never settles, so its own timeout and retry logic never fires; worse, because the flow never completes, there is no way to confirm that a refused create leaves no half-built, billable control plane behind.
Fix:      the eks crate's CreateCluster handler and its computeConfig/nodeRoleArn validation (the refusal must be answered promptly as InvalidParameterException 'Provided NodeRole does not exist' with no cluster persisted), together with the cluster activation and DeleteCluster state machine that must settle inside one client session so DescribeCluster of a deleted or never-created cluster answers ResourceNotFoundException instead of being polled forever. Anything unserved must answer a modelled error rather than hang.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected. No open issue names this check or the Auto Mode node-role refusal; the related open issue 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md covers managed node groups, not the Auto Mode computeConfig path.

## Evidence
Suite simparity-behavioral-aws-v1: 383/441 passed (86.8%); ec2__eks 8/22 (36%) with 14 failures, 13 of them marked OWNED by open issues. The one below is the remainder.

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  Error: the check timed out: its process outlived its 60s budget and was killed — no status, no error code, no message, no assertion graded.

Expected (AWS), the three graded steps:
  1. CreateCluster with computeConfig {enabled: true, nodePools: ['general-purpose'], nodeRoleArn: <live role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled true, storageConfig.blockStorage.enabled true, accessConfig.authenticationMode 'API', bootstrapSelfManagedAddons false -> 200 with cluster.status 'CREATING' and computeConfig.nodeRoleArn equal to the role passed.
  2. The identical request naming a node role IAM no longer holds (created, then deleted, with iam.get_role confirming NoSuchEntity) -> InvalidParameterException with the message 'Provided NodeRole does not exist' (fixed text).
  3. DescribeCluster of that refused name -> ResourceNotFoundException 'No cluster found for name: <name>.', proving the refused create left no cluster.
Actual: none of the three produced a response the replay could read; the process was killed at its budget.

This is not a runner artefact: the failure is reported as a killed process, not as a transport, DNS or missing-tool error, and the check's own internal budgets (1200 s for the delete wait) are far larger than the session it was given, so the stall is in how long the emulator takes to answer or settle.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks/ec2/iam clients at it.
1. Create an EKS cluster role (trust eks.amazonaws.com, AmazonEKSClusterPolicy) and two EC2 node roles (trust ec2.amazonaws.com, AmazonEKSWorkerNodePolicy); delete one of the node roles and confirm iam.get_role on it answers NoSuchEntity.
2. eks.create_cluster(name=<a>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': [s1, s2]}, accessConfig={'authenticationMode': 'API'}, computeConfig={'enabled': True, 'nodePools': ['general-purpose'], 'nodeRoleArn': <live node role>}, kubernetesNetworkConfig={'elasticLoadBalancing': {'enabled': True}}, storageConfig={'blockStorage': {'enabled': True}}, bootstrapSelfManagedAddons=False) — expect 200 with status 'CREATING' and the node role read back; time how long it takes to answer and whether it needs propagation retries.
3. Repeat the identical call with nodeRoleArn = the DELETED role — expect InvalidParameterException 'Provided NodeRole does not exist'.
4. eks.describe_cluster(name=<the refused name>) — expect ResourceNotFoundException 'No cluster found for name: <name>.'
5. eks.delete_cluster(name=<a>) and poll DescribeCluster until it answers ResourceNotFoundException; confirm that happens inside a client session rather than outliving it.
6. Re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
