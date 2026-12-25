Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b

# ec2__eks: the Auto Mode create/delete cycle never settles — the node-role refusal check is killed at its replay budget with no verdict

> _Note: this issue was identified against the code base at commit `0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause (Cause 1 of 1) observed on behavioral corpus simparity-behavioral-aws-v1 under the suite heading `### ec2__eks`. The failing check was not marked "ALREADY FILED" (no unimplemented scaffold stub blocks it) and was not marked "OWNED by" an open issue, so nothing already filed carries its replay key. It fails as a harness kill at the 60 s per-check budget: no assertion is reached, so none of the behavior it grades is exercised.

RELATED OPEN ISSUES, named so the fixer reconciles rather than duplicates: 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md and 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md own most other failures under this heading (CreateCluster accepting invalid VPC/tag inputs, and node-group instances), and 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md owns two more. None of them carries the check id below.

=== Cause 1 of 1: an Auto Mode CreateCluster with a live node role does not settle into a readable CREATING cluster that DeleteCluster can then retire, so the check burns its budget in a poll/retry loop instead of reaching a verdict ===
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): CreateCluster is POST /clusters (success 200) with required name (@length 1..100, @pattern ^[0-9A-Za-z][A-Za-z0-9\-_]*$), roleArn and resourcesVpcConfig, plus computeConfig / kubernetesNetworkConfig / storageConfig (the Auto Mode trio) and accessConfig; its modeled errors include InvalidParameterException (400) and ResourceInUseException (409). DescribeCluster is GET /clusters/{name} with ResourceNotFoundException (404); DeleteCluster is DELETE /clusters/{name} with ResourceNotFoundException (404) and ResourceInUseException (409). The recording requires: the Auto Mode create naming a LIVE node role is accepted and the returned cluster has status CREATING with computeConfig.nodeRoleArn echoing the role it named; the identical create naming a node role IAM no longer holds is refused InvalidParameterException with the message "Provided NodeRole does not exist" (fixed text, no variable part) and leaves no cluster, so DescribeCluster on that name is refused ResourceNotFoundException with "No cluster found for name: <name>." (fixed text around the requested name); and DeleteCluster on the accepted cluster eventually makes DescribeCluster answer that same not-found refusal.

Emulator: the check produces no verdict at all — the replay reports "the check timed out: its process outlived its 60s budget and was killed". Every wait in this check is driven by emulator answers: the positive control wraps CreateCluster in up to 8 attempts that retry ONLY on InvalidParameterException with exponential backoff (2,4,8,16,20,20,20 s — over 90 s on its own, already past the budget), and the registered cleanup `_remove_cluster` calls DeleteCluster and then re-reads DescribeCluster until it answers ResourceNotFoundException, backing off to 30 s intervals. Hypothesis (neither the model nor the recording states which of these stalls, and the replay names no operation or status): either the Auto Mode control create is persistently refused InvalidParameterException — the check's own comment says that retry exists only to absorb IAM propagation of roles created moments earlier, so a standing refusal turns it into a >90 s loop — or the created cluster never disappears after DeleteCluster, so the removal poll runs to its budget. Re-running the check with per-call output distinguishes the two.

Why: a client cannot create an EKS Auto Mode cluster and wait for it, nor delete one and wait for it to go, against this emulator: both are poll loops that never converge, so an operator or CI job hangs rather than finishing. The refusal this check exists to grade — InvalidParameterException "Provided NodeRole does not exist" for a node role IAM no longer holds, with no cluster left behind — is never exercised at all, so the emulator may also be accepting that create silently.

Fix: the eks service crate's cluster lifecycle — the CreateCluster handler's validation of computeConfig.nodeRoleArn against IAM and its initial status, and the DeleteCluster/DescribeCluster state transition that must retire a cluster without an external clock. Identify which of the two loops stalls from the check's per-call output before changing anything.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected (verdict: 60 s budget kill, no assertion reached; candidate stalls are the 8-attempt InvalidParameterException retry around the control CreateCluster and the `_remove_cluster` DescribeCluster poll after DeleteCluster).

## Evidence
One replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 2377/3271 passed (72.7%), 699 mismatched, 195 errored, 0 skipped, 0 unloadable; bootstrap_signal false. The heading `### ec2__eks` reports 8/22 (36%) passing, so these services answer and this is a fidelity divergence, not a bootstrap gap. Of its 14 failures, 13 are marked OWNED by open issues (20261217T004949Z x2, 20261217T141759Z) and are not part of this issue; the one below is the unowned remainder.

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  No assertion was reached and the report names no operation. Sequence the check replays: iam CreateRole + AttachRolePolicy for an eks.amazonaws.com cluster role (AmazonEKSClusterPolicy) and two ec2.amazonaws.com node roles (AmazonEKSWorkerNodePolicy); DeleteRole on one of them, confirmed by iam GetRole answering NoSuchEntity (this assertion is before the stall and does not fire); then the positive control eks CreateCluster with accessConfig.authenticationMode API, computeConfig {enabled true, nodePools [general-purpose], nodeRoleArn <live role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled true, storageConfig.blockStorage.enabled true, bootstrapSelfManagedAddons false — retried up to 8 times on InvalidParameterException with sleeps of min(2**attempt, 20) s, i.e. >90 s of sleeping if the refusal stands; then the same request with the deleted node role, expected ('InvalidParameterException', 'Provided NodeRole does not exist'); then DescribeCluster on the refused name, expected ResourceNotFoundException with "No cluster found for name: <name>."; and on cleanup DeleteCluster followed by a DescribeCluster poll (2 s doubling to 30 s) until the cluster is gone.
  Both the control-create retry loop and the delete poll wait only on emulator answers, and either exceeds a 60 s budget on its own, so exhausting the budget means a condition the emulator never reaches rather than one slow response. The role names and cluster names in any one run are generated and are not part of the requirement.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Create an IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy attached, and two roles trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy attached. Delete one of the node roles and confirm GetRole answers NoSuchEntity.
3. Call eks CreateCluster with two subnets in different zones, accessConfig.authenticationMode API, computeConfig {enabled true, nodePools [general-purpose], nodeRoleArn <the LIVE node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled true, storageConfig.blockStorage.enabled true, bootstrapSelfManagedAddons false.
   Expected (this recording): accepted, cluster.status CREATING and cluster.computeConfig.nodeRoleArn equal to the role named. A client must not have to retry this past IAM propagation.
4. Call the identical CreateCluster with nodeRoleArn = the DELETED node role.
   Expected: refused InvalidParameterException with message "Provided NodeRole does not exist", and DescribeCluster on that name refused ResourceNotFoundException with "No cluster found for name: <name>."
5. DeleteCluster the accepted cluster and poll DescribeCluster until it answers ResourceNotFoundException.
   Expected: it converges within seconds.
   Observed: the check never reaches a verdict and is killed at the 60 s replay budget — either step 3 is persistently refused InvalidParameterException (driving the check's 8-attempt, >90 s backoff) or step 5 never converges.
6. Re-run the check with per-call output to pin which loop stalls, fix the cluster lifecycle behind it, then re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
