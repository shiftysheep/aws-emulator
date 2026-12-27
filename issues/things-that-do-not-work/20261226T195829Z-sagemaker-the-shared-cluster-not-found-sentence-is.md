Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.attach-cluster-node-volume-unknown-node-not-found
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.attach-cluster-node-volume-unknown-node-not-found|run#34|AssertionError|assert bogus_message == expected_bogus, f"expected message {expected_bogus!r}, got {bogus_message!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 337c830ccc14c3f99ee4cf69603bb52b50568004

# sagemaker: the shared cluster-not-found sentence is prefixed with the internal exception class name ("ClusterNotExistsException: Specified cluster not found")

> _Note: this issue was identified against the code base at commit `337c830ccc14c3f99ee4cf69603bb52b50568004`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachClusterNodeVolume

## Description
Cause 1 of 1: every SageMaker operation that resolves a HyperPod cluster identifier and finds no cluster answers a ResourceNotFound whose message carries an internal exception class name in front of AWS's sentence. Failing check: sagemaker.attach-cluster-node-volume-unknown-node-not-found.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): AttachClusterNodeVolume declares exactly one error, ResourceNotFound (client, HTTP 400, "Resource being access is not found."); ClusterArn is documented as "The Amazon Resource Name (ARN) of your SageMaker HyperPod cluster containing the target node." Recorded behavior: a ClusterArn that is well formed but names no cluster of the account is refused with code ResourceNotFound and the message body `Specified cluster not found` — fixed text in full, with NO variable part: the sentence echoes neither the ARN nor the cluster name, and carries no trailing period and no error-class prefix. The node-level refusal on a real cluster is the DIFFERENT fixed sentence `Specified cluster node not found` under the same code, which is how a caller tells an unknown cluster from an unknown node; the emulator already words that one correctly.

Emulator: the code and status are right (ResourceNotFound/400) but the message is `ClusterNotExistsException: Specified cluster not found` — AWS's sentence with the internal exception class name and `: ` prepended. The handler's own documentation states this composition deliberately ("the class, then the condition, with the ARN echoed nowhere"), so this is not a one-off: the sentence comes from the single shared helper every cluster lookup refuses through, so the readers, the delete, the node inventory, the node batches and the node-volume attachment all emit the class-prefixed form.

Why: the error code is the same for "unknown cluster" and "unknown node", so the MESSAGE is the only discriminator AWS gives a client. A client that matches AWS's sentence (equality, or a prefix/startswith test, which is what the recorded flow does) stops recognising the unknown-cluster case against the emulator, and retry/branching logic keyed on it falls through to a generic failure. A client that logs or surfaces the message shows users an exception class name AWS never puts on the wire.

Fix: the shared cluster-identifier not-found message builder — `ComAmazonawsSagemakerSagemakerState::cluster_not_found` and the free `cluster_not_found` it delegates to — must emit AWS's fixed sentence alone, with no error-class prefix and no separator; the ResourceNotFound construction in the AttachClusterNodeVolume handler (and every other operation resolving a cluster ARN/name through that helper) then needs no change. The distinct node-lookup sentence must stay distinct.

Traces: sagemaker.attach-cluster-node-volume-unknown-node-not-found (mismatch). Citations: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/attach_cluster_node_volume.rs lines 197-210 (the refusal, `store.cluster_not_found(&input.cluster_arn)`) and lines 257-269 (the node sentence, which is correct); services/service-com-amazonaws-sagemaker-sagemaker/src/state/resource_lookups.rs lines 52-61 (the shared helper).

## Evidence
Check sagemaker.attach-cluster-node-volume-unknown-node-not-found, AttachClusterNodeVolume with a well-formed ClusterArn naming no cluster (NodeId i-00000000, a VolumeId EC2 does hold):
  expected: Code=ResourceNotFound, Message='Specified cluster not found'
  actual:   Code=ResourceNotFound, Message='ClusterNotExistsException: Specified cluster not found'
AssertionError (check_sagemaker_attach_cluster_node_volume_unknown_node_not_found.py line 121): "expected message 'Specified cluster not found', got 'ClusterNotExistsException: Specified cluster not found'".
The same check's earlier assertions PASSED: an unknown NodeId on a real InService cluster returned ResourceNotFound / 'Specified cluster node not found' (both AttachClusterNodeVolume and DescribeClusterNode), so only the cluster-lookup sentence diverges. Fixed text: the whole sentence 'Specified cluster not found' — nothing in it is taken from the request or from state; the divergence is the added leading 'ClusterNotExistsException: '.

## Steps to Reproduce
1. Create a HyperPod cluster (CreateCluster, one Slurm controller instance group) and wait for it to be describable.
2. Call AttachClusterNodeVolume with ClusterArn = a syntactically valid cluster ARN for the account/region that names no existing cluster (e.g. arn:aws:sagemaker:<region>:<account>:cluster/<12 random hex chars>), NodeId=i-00000000 and a VolumeId for an EBS volume the account really holds in the available state.
3. Read the ClientError: code is ResourceNotFound (correct) but Message is 'ClusterNotExistsException: Specified cluster not found' instead of AWS's 'Specified cluster not found'.
4. Compare with the node-level refusal (same call against the real cluster ARN with NodeId=i-00000000), which correctly returns 'Specified cluster node not found'.
