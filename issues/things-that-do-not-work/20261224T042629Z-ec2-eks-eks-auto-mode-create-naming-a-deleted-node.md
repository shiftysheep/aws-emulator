Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# EKS Auto Mode create naming a deleted node role never reaches an answer: the create/delete flow outlives the check budget

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS Auto Mode cluster flow this check drives never produces an answer — the check process outlived its 60 s budget and was killed, so nothing was compared.
AWS: recorded behavior only for the timing (the model does not state latencies), plus the modelled refusal. Against AWS the flow completes inside the budget: CreateCluster with computeConfig={enabled:true, nodePools:['general-purpose'], nodeRoleArn:<live role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, accessConfig.authenticationMode='API' and two subnets is ACCEPTED, returning cluster.status 'CREATING' and echoing computeConfig.nodeRoleArn; the identical request naming an IAM role that has been deleted is refused with InvalidParameterException and the message "Provided NodeRole does not exist" (fixed text, no variable part) and leaves no cluster, so DescribeCluster on that name answers ResourceNotFoundException with "No cluster found for name: <name>." (fixed text plus the requested name); DeleteCluster then makes the control cluster disappear from DescribeCluster.
Emulator: "the check timed out: its process outlived its 60s budget and was killed" — no status, no error code, no message. Hypothesis (neither the model nor a recording states which wait starves): either the positive-control CreateCluster is refused with InvalidParameterException, which sends the check into its eight-attempt exponential backoff (1+2+4+8+16+20+20 s, already past the budget), or DeleteCluster never removes the cluster so the cleanup poll of DescribeCluster never observes ResourceNotFoundException.
Why: a client creating an Auto Mode cluster and then tearing it down never gets a terminal answer — waiters hang, cleanup never completes, and a caller cannot distinguish 'still working' from 'will never finish'. The negative leg (a deleted nodeRoleArn) is never reached at all, so an invalid node role may be silently accepted.
Fix: the EKS CreateCluster handler's acceptance of the Auto Mode request shape (computeConfig / kubernetesNetworkConfig.elasticLoadBalancing / storageConfig.blockStorage) and its nodeRoleArn existence check, plus the DeleteCluster handler and cluster state machine that must make DescribeCluster answer ResourceNotFoundException. Related but NOT covering this check: open issues 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md, 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md and 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md own the sibling ec2__eks checks; the replay report does not list this check's key under any of them.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected [mismatch]:
  expected: control CreateCluster accepted with cluster.status == 'CREATING' and computeConfig.nodeRoleArn echoed; the same request with a deleted node role refused ('InvalidParameterException', 'Provided NodeRole does not exist'); DescribeCluster on the refused name answering 'No cluster found for name: <name>.'; cleanup DeleteCluster settling.
  actual:   "Error: the check timed out: its process outlived its 60s budget and was killed" — the flow never answered.

## Steps to Reproduce
1. CreateRole for eks.amazonaws.com with AmazonEKSClusterPolicy, and two roles for ec2.amazonaws.com with AmazonEKSWorkerNodePolicy; delete one of the node roles and confirm GetRole answers NoSuchEntity.
2. CreateCluster(name=<new>, roleArn=<cluster role>, resourcesVpcConfig={subnetIds:[two subnets in different zones]}, accessConfig={authenticationMode:'API'}, computeConfig={enabled:true, nodePools:['general-purpose'], nodeRoleArn:<live node role>}, kubernetesNetworkConfig={elasticLoadBalancing:{enabled:true}}, storageConfig={blockStorage:{enabled:true}}, bootstrapSelfManagedAddons=false).
3. Expect status 'CREATING' and the node role echoed back.
4. Repeat the identical CreateCluster with the DELETED node role ARN; expect ('InvalidParameterException', 'Provided NodeRole does not exist') and no cluster.
5. DescribeCluster the refused name; expect ResourceNotFoundException 'No cluster found for name: <name>.'
6. DeleteCluster the control cluster and poll DescribeCluster until it answers ResourceNotFoundException.
7. Observe the sequence never completes inside a 60 s budget.
