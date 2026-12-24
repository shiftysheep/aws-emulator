Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: a97e3c8ac465feab2481e8e4309f7a1e2175d2a4

# EKS Auto Mode cluster create never settles: the node-role refusal check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `a97e3c8ac465feab2481e8e4309f7a1e2175d2a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS Auto Mode create flow does not complete inside the check's budget, so the node-role refusal is never reached.
AWS: the EKS Smithy model declares CreateCluster with InvalidParameterException among its errors, and the recording shows the flow completing promptly: a create whose computeConfig.nodeRoleArn names a role IAM still holds returns cluster.status "CREATING" with computeConfig.nodeRoleArn echoed back, while the identical create naming a node role that has been deleted is refused with InvalidParameterException and the message "Provided NodeRole does not exist" (fixed text, no request values), after which DescribeCluster on the refused name answers ResourceNotFoundException "No cluster found for name: <name>." (<name> is the requested cluster name).
Emulator: the replay reports "the check timed out: its process outlived its 60s budget and was killed" — no response was ever asserted on. Hypothesis: one of the calls the flow makes (iam CreateRole/AttachRolePolicy/GetRole, or the eks CreateCluster that the check retries up to 8 times while InvalidParameterException is answered) never returns a settled answer, so the check spends its whole budget retrying or waiting.
Why: a client cannot create an Auto Mode cluster at all on this path, and never sees the InvalidParameterException that tells it the node role is wrong — it sees a hang instead.
Fix: the EKS CreateCluster handler and its computeConfig/nodeRoleArn validation (it must answer the create and refuse an absent node role instead of leaving the caller retrying).
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Replay report, service heading '### ec2__eks' (not marked ALREADY FILED or OWNED):

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected by the check (AWS behavior):
  create_cluster(computeConfig={enabled:true, nodePools:['general-purpose'], nodeRoleArn:<live role>}) -> cluster.status == 'CREATING', computeConfig.nodeRoleArn == <live role>
  create_cluster(... nodeRoleArn=<deleted role>) -> ('InvalidParameterException', 'Provided NodeRole does not exist')
  describe_cluster(name=<refused name>) -> ResourceNotFoundException 'No cluster found for name: <refused name>.'

## Steps to Reproduce
1. iam CreateRole for an eks.amazonaws.com cluster role (AmazonEKSClusterPolicy) and two ec2.amazonaws.com node roles (AmazonEKSWorkerNodePolicy); delete one node role and confirm GetRole answers NoSuchEntity.
2. eks CreateCluster with accessConfig.authenticationMode=API, computeConfig {enabled:true, nodePools:['general-purpose'], nodeRoleArn:<live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false, two subnets in different zones -> expect status CREATING.
3. Repeat the same create with nodeRoleArn=<deleted node role> -> expect InvalidParameterException 'Provided NodeRole does not exist' and no cluster.
Observed: the check never gets this far; its process is killed at the 60s budget.
