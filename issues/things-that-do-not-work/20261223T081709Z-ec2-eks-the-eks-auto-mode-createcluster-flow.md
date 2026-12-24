Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 105e7e79d0f8ad9edb876ce942240b732ad60ce6

# ec2__eks: the EKS Auto Mode CreateCluster flow naming a nonexistent node role reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `105e7e79d0f8ad9edb876ce942240b732ad60ce6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend), reached through an EC2+EKS flow. The failing check is marked neither "ALREADY FILED" nor "OWNED by" in the suite report.

Cause 1 of 1: the EKS Auto Mode CreateCluster flow never settles inside a client session, so neither its control arm nor the nodeRoleArn refusal it grades is ever observed.
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster (POST /clusters, 200) takes computeConfig (ComputeConfigRequest), storageConfig, kubernetesNetworkConfig and bootstrapSelfManagedAddons, and models InvalidParameterException (errorKind client, httpError 400) among its errors; DescribeCluster models ResourceNotFoundException (httpError 404). Recorded behavior: the create whose computeConfig.nodeRoleArn names a role IAM still holds is ACCEPTED, answering cluster.status 'CREATING' with computeConfig.nodeRoleArn echoed back; the identical create naming a node role that has been deleted is refused with InvalidParameterException and the message 'Provided NodeRole does not exist' (that sentence is entirely fixed text — it interpolates nothing from the request); and DescribeCluster on the refused name then answers ResourceNotFoundException 'No cluster found for name: <name>.', where only <name> is the requested cluster name.
Emulator: nothing is answered at all — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. No status, no refusal code and no message was ever asserted on. Hypothesis (the replay reports the exhausted budget, not which call held it): the control-arm CreateCluster keeps answering InvalidParameterException for a node/cluster role that already exists, so the check's bounded retry loop (backing off while only that code is answered) sleeps out its whole session before it ever sends the negative create. The CREATING→ACTIVE move itself is not the holder: services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs sets CLUSTER_ACTIVATION_DELAY to 500 ms and src/ops/describe_cluster.rs:191 materialises the owed move on read.
Why:      a client cannot create an Auto Mode cluster on this path at all, and never sees the InvalidParameterException that tells it the node role it named does not exist — it sees a hang instead of either a CREATING cluster or a 400. Auto Mode's whole nodeRoleArn validation contract is unverifiable against the emulator.
Fix:      the eks crate's CreateCluster handler and its computeConfig/nodeRoleArn validation — the create must be ACCEPTED promptly once the roles it names exist (it must stop answering InvalidParameterException for a live role), and must refuse an absent nodeRoleArn with InvalidParameterException 'Provided NodeRole does not exist' instead of leaving the caller retrying.
Related open issues of the same family, none of which carries this check's replay key (the suite marks it neither ALREADY FILED nor OWNED): 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md, 20261222T002908Z-ec2-eks-the-auto-mode-createcluster-negative-positive.md, 20261223T025706Z-ec2-eks-the-auto-mode-dead-node-role-d1e846.md and 20261223T050836Z-ec2-eks-eks-auto-mode-cluster-create-never-settles-the.md.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 378/441 passed (85.7%); service heading '### ec2__eks' 8/22 with 14 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
  create_cluster(accessConfig.authenticationMode='API', computeConfig={'enabled': True, 'nodePools': ['general-purpose'], 'nodeRoleArn': <live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=True, storageConfig.blockStorage.enabled=True, bootstrapSelfManagedAddons=False, two subnets in different zones)
    -> 200, cluster.status == 'CREATING' and cluster.computeConfig.nodeRoleArn == <live node role>
  the same create with nodeRoleArn=<a node role that has been deleted>
    -> 400 InvalidParameterException, message 'Provided NodeRole does not exist' (fixed text, no request values)
  describe_cluster(name=<the refused name>)
    -> 404 ResourceNotFoundException, message 'No cluster found for name: <name>.' (<name> is the requested cluster name)

Actual (emulator): none of those three responses is ever produced; the check's process is killed at its 60 s budget inside the create-and-wait prefix, so the Auto Mode refusal it exists to grade is never observed.

Code grounding: services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs (CLUSTER_ACTIVATION_DELAY = 500 ms) and services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_cluster.rs:191 (materialize_due_transitions on read) show the status move is prompt, so the session is consumed upstream of the first DescribeCluster poll — in the CreateCluster acceptance path.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 iam/ec2/eks clients at it.
1. iam.create_role for an eks.amazonaws.com cluster role with sts:AssumeRole + sts:TagSession, attach AmazonEKSClusterPolicy; iam.create_role for TWO ec2.amazonaws.com node roles, attaching AmazonEKSWorkerNodePolicy to each.
2. iam.delete_role one of the node roles and confirm iam.get_role on it answers NoSuchEntity.
3. ec2: a VPC with two subnets in two different availability zones that accept EKS control planes.
4. eks.create_cluster(name=<n1>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': [both subnets]}, accessConfig={'authenticationMode': 'API'}, computeConfig={'enabled': True, 'nodePools': ['general-purpose'], 'nodeRoleArn': <the LIVE node role>}, kubernetesNetworkConfig={'elasticLoadBalancing': {'enabled': True}}, storageConfig={'blockStorage': {'enabled': True}}, bootstrapSelfManagedAddons=False), retrying ONLY InvalidParameterException. MEASURE how long CreateCluster keeps answering InvalidParameterException for roles that already exist; expect status 'CREATING' and computeConfig.nodeRoleArn echoed back.
5. Repeat the identical create as <n2> with nodeRoleArn=<the DELETED node role> -> expect 400 InvalidParameterException 'Provided NodeRole does not exist'.
6. eks.describe_cluster(name=<n2>) -> expect 404 ResourceNotFoundException 'No cluster found for name: <n2>.'
Observed: the check never gets past step 4; its process is killed at the 60 s budget.
Replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
