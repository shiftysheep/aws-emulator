Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-capabilities-out-of-step-rejected-by-create-and-update-cluster
Issue-Key: ec2__eks.auto-mode-capabilities-out-of-step-rejected-by-create-and-update-cluster|run#9|AssertionError|assert got == ("InvalidParameterException", _OUT_OF_STEP), (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# ec2__eks: UpdateClusterConfig looks the cluster up before validating an out-of-step EKS Auto Mode triple, answering ResourceNotFoundException where AWS answers InvalidParameterException

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateClusterConfig

## Description
One net-new root cause grounded in a behavioral check the replay report lists under '### ec2__eks' and marks neither ALREADY FILED nor OWNED by an open issue's replay key. It is not a REOPENS.

Cause 1 of 1: UpdateClusterConfig does not validate the EKS Auto Mode capability triple (computeConfig.enabled / storageConfig.blockStorage.enabled / kubernetesNetworkConfig.elasticLoadBalancing.enabled) ahead of the cluster lookup, so a request whose three flags are out of step is answered with the not-found error instead of the parameter refusal.
AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json) models UpdateClusterConfig as POST /clusters/{name}/update-config with computeConfig, storageConfig and kubernetesNetworkConfig members and errors InvalidParameterException (400), InvalidRequestException (400), ResourceNotFoundException (404) among others. Recorded behavior: when the three Auto Mode flags are NOT all-enabled or all-disabled, UpdateClusterConfig is refused with InvalidParameterException and the message 'For EKS Auto Mode, please ensure that all required configs, including computeConfig, kubernetesNetworkConfig, and blockStorage are all either fully enabled or fully disabled.' — the whole message is fixed text, with no request-derived part — and this refusal is produced BEFORE the cluster named in the path is resolved: the same call with an in-step triple (all three true, or all three false) against the same nonexistent name is refused ResourceNotFoundException 'No cluster found for name: <name>.' (fixed text 'No cluster found for name: ' + the requested name + '.'). CreateCluster orders the two the same way and the emulator already gets CreateCluster right.
Emulator: for every out-of-step triple — (compute, storage, balancing) = (true,false,false), (false,false,true), (true,true,false) — UpdateClusterConfig against a name that does not exist answers ('ResourceNotFoundException', 'No cluster found for name: <name>.') instead of ('InvalidParameterException', the Auto Mode sentence). The in-step arm of the same check passes, so the lookup is correct; only the validation ORDER (and hence the refusal a client sees) diverges.
Why: a client that sends a partially enabled Auto Mode update is told its cluster does not exist. It retries or re-creates the cluster instead of fixing the three flags, and never sees the sentence that names the rule; conversely a genuinely missing cluster and a malformed body become indistinguishable.
Fix: the eks crate's UpdateClusterConfig handler (its input-validation stage) must apply the Auto Mode all-or-nothing rule across computeConfig.enabled, storageConfig.blockStorage.enabled and kubernetesNetworkConfig.elasticLoadBalancing.enabled before resolving the cluster named in the path label, returning InvalidParameterException with AWS's fixed sentence, and only then fall through to the ResourceNotFoundException lookup.
Traces: ec2__eks.auto-mode-capabilities-out-of-step-rejected-by-create-and-update-cluster.

## Evidence
[mismatch] ec2__eks.auto-mode-capabilities-out-of-step-rejected-by-create-and-update-cluster:
  Actual (emulator): UpdateClusterConfig with compute/storage/balancing (True, False, False) answered ('ResourceNotFoundException', 'No cluster found for name: <cluster name>.').
  Expected (AWS): ('InvalidParameterException', 'For EKS Auto Mode, please ensure that all required configs, including computeConfig, kubernetesNetworkConfig, and blockStorage are all either fully enabled or fully disabled.') for each of (True,False,False), (False,False,True) and (True,True,False) — refused before the cluster lookup — while the in-step triples (True,True,True) and (False,False,False) against the same name give ResourceNotFoundException 'No cluster found for name: <name>.'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. By hand: pick a cluster name that does not exist. Call eks UpdateClusterConfig(name=<that name>, computeConfig={'enabled': true}, storageConfig={'blockStorage': {'enabled': false}}, kubernetesNetworkConfig={'elasticLoadBalancing': {'enabled': false}}) and observe ResourceNotFoundException instead of InvalidParameterException with the Auto Mode sentence. Repeat for (false,false,true) and (true,true,false).
3. Control: the same call with all three enabled, and with all three disabled, must still answer ResourceNotFoundException 'No cluster found for name: <name>.'.
4. Re-replay ec2__eks.auto-mode-capabilities-out-of-step-rejected-by-create-and-update-cluster to confirm the fix.
