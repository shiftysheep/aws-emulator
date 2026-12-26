Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d3782edc3e699272166c1654d2a214be4a566489

# ec2__eks: the Auto Mode CreateCluster control arm is never accepted, so the dead-node-role refusal reaches no verdict (killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `d3782edc3e699272166c1654d2a214be4a566489`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an EKS Auto Mode CreateCluster whose IAM roles were just created is never accepted inside a client session, so the nodeRoleArn-does-not-exist refusal it guards is never reached and nothing at all is graded.

This is the only failing check listed under '### ec2__eks' that the suite report marks neither 'ALREADY FILED' nor 'OWNED by', so it is filed here rather than dropped.

AWS:      Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json) models CreateCluster as POST /clusters -> 200 {cluster: Cluster}, with name (required, @length 1-100, pattern ^[0-9A-Za-z][A-Za-z0-9\-_]*$), roleArn (required), resourcesVpcConfig (required), computeConfig (ComputeConfigRequest), storageConfig, kubernetesNetworkConfig, accessConfig, bootstrapSelfManagedAddons, and errors ClientException / InvalidParameterException / ResourceLimitExceededException / UnsupportedAvailabilityZoneException (400), ResourceInUseException (409), ServerException (500), ServiceUnavailableException (503). The message wording is recorded behavior only (the model declares the errors but no message text). Recorded behavior: a CreateCluster carrying roleArn = a live role trusting eks.amazonaws.com with AmazonEKSClusterPolicy, resourcesVpcConfig.subnetIds = two subnets in two zones, accessConfig.authenticationMode='API', computeConfig {enabled:true, nodePools:['general-purpose'], nodeRoleArn: a live role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false is ACCEPTED and answers cluster.status 'CREATING' with computeConfig.nodeRoleArn echoed as the ARN passed in. The identical request naming a nodeRoleArn IAM no longer holds is refused HTTP 400 InvalidParameterException with message 'Provided NodeRole does not exist' — that sentence is entirely fixed text, it interpolates no request value. DescribeCluster for that refused name then answers ResourceNotFoundException with 'No cluster found for name: <name>.', whose only variable part is <name>, the cluster name from the refused request; the rest of the sentence and the trailing period are fixed text.
Emulator: neither assertion is graded. The replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — no HTTP status, no error code and no message is produced for either arm. The check's only unbounded work is the positive control, which retries CreateCluster up to 8 times and ONLY on InvalidParameterException, sleeping min(2**attempt, 20) s between attempts (1+2+4+8+16+20+20 s of sleeps alone exceeds the 60 s process budget). Hypothesis (neither the model nor the recording states this): the emulator keeps answering InvalidParameterException for the valid Auto Mode create — most plausibly its roleArn/computeConfig.nodeRoleArn validation does not see the IAM roles created moments earlier, or the create never settles — so the retry ladder consumes the whole session and the dead-role request is never issued.
Why:      a client cannot create an EKS Auto Mode cluster against this emulator at all, and the negative contract it anchors — distinguishing 'Provided NodeRole does not exist' from an accepted create, and the follow-up read-back proving a refused create left no cluster — can never be exercised. A client that polls a create it believes is in flight burns its whole session and gets no verdict, instead of a 400 it could branch on.
Fix:      the eks crate's CreateCluster handler, its roleArn / computeConfig.nodeRoleArn validation against IAM state, and the cluster-activation state machine behind it: the control create must be accepted and answer cluster.status 'CREATING' with the node role echoed, the dead-role create must answer HTTP 400 InvalidParameterException with AWS's sentence and leave no cluster, and DescribeCluster for that name must answer ResourceNotFoundException. Nothing may hang: an unserved path must answer with a modelled error. Several open issues describe this same symptom class and name this check in their own Traces but carry no replay key the report can join (so the check is reported unowned, not covered): 20261220T042753Z-ec2-eks-the-auto-mode-dead-node-role-bc7256.md, 20261220T002419Z-ec2-eks-the-auto-mode-noderolearn-refusal-is.md, 20261219T224535Z-ec2-eks-the-auto-mode-dead-node-role.md and 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md; closing them closes this one.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 369/441 passed (83.7%); service ec2__eks 8/22 (36%) with 14 failures, of which this is the only one marked neither 'ALREADY FILED' nor 'OWNED by'.

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — nothing graded at all; no response was reached for either arm.
  Expected (AWS/recording): (1) control CreateCluster -> 200 with cluster.status 'CREATING' and computeConfig.nodeRoleArn == the live node-role ARN passed in; (2) the same request naming the deleted node role -> HTTP 400 InvalidParameterException, message 'Provided NodeRole does not exist' (fixed text, no interpolation); (3) DescribeCluster(<refused name>) -> ResourceNotFoundException, message 'No cluster found for name: <refused name>.' (fixed text around the one variable, the requested cluster name).
  The only budget-consuming loop in the check is: for attempt in range(8): try: eks.create_cluster(**request); break; except ClientError as exc: if exc code != 'InvalidParameterException' or attempt == 7: raise; time.sleep(min(2**attempt, 20)) — i.e. the control create was still being answered InvalidParameterException (or not answering) when the budget ran out.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite; ec2__eks.auto-mode-node-role-that-does-not-exist-rejected is killed at its 60 s budget with no assertion graded.
2. By hand: create an IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy attached, and a role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy attached.
3. Immediately call EKS CreateCluster with name=<unique>, roleArn=<cluster role>, resourcesVpcConfig.subnetIds=[two subnets in two different zones], accessConfig.authenticationMode='API', computeConfig={enabled:true, nodePools:['general-purpose'], nodeRoleArn:<node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false. AWS answers 200 with cluster.status 'CREATING' and the node role echoed; record what the emulator answers (per the replay it is not accepted, or does not answer, within the session).
4. Create a third node role, delete it, confirm iam.get_role answers NoSuchEntity, then repeat the same CreateCluster naming that deleted role: expect HTTP 400 InvalidParameterException 'Provided NodeRole does not exist'.
5. Call DescribeCluster on that refused cluster name: expect ResourceNotFoundException 'No cluster found for name: <name>.'
6. Re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
