Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.attach-cluster-node-volume-cluster-not-found sagemaker.attach-cluster-node-volume-missing-node-not-found
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.attach-cluster-node-volume-cluster-not-found|run#12|AssertionError|assert msg == expected, f"expected message {expected!r}, got {msg!r}"
Issue-Key: sagemaker.attach-cluster-node-volume-missing-node-not-found|run#12|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 6683786221b41fe9cb4e6845890c898ee01b31d6

# sagemaker: the HyperPod cluster-not-found refusal drops the 'ClusterNotExistsException: ' prefix AWS carries inside the ResourceNotFound message (regression of a fixed issue)

> _Note: this issue was identified against the code base at commit `6683786221b41fe9cb4e6845890c898ee01b31d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachClusterNodeVolume

## Description
Cause 1 of 1: every SageMaker HyperPod cluster-identifier lookup that finds no cluster answers the modelled ResourceNotFound with the bare condition sentence, dropping the exception-class prefix AWS carries inside that message. Failing checks: sagemaker.attach-cluster-node-volume-cluster-not-found, sagemaker.attach-cluster-node-volume-missing-node-not-found.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) — AttachClusterNodeVolume, DescribeCluster and DescribeClusterNode each declare exactly ONE error, ResourceNotFound (client error, httpError 400, defaulted); AttachClusterNodeVolume.ClusterArn is @required with pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$ and NodeId with pattern ^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$. Because the code is identical for every missing cluster-scoped reference, the MESSAGE is the only discriminator AWS ships. The model does not state the message text, so this is recorded behavior only: for a well-formed ClusterArn that names no cluster of the account, both AttachClusterNodeVolume and DescribeCluster answer HTTP 400, Error.Code=ResourceNotFound, Error.Message='ClusterNotExistsException: Specified cluster not found'. That whole sentence is FIXED text — it interpolates nothing from the request or from state (the ARN, the NodeId and the VolumeId are echoed nowhere), so there is no variable part, and there is no trailing period. The node-level refusal on the same code is the DIFFERENT fixed sentence 'Specified cluster node not found' (no class prefix), which is how a caller tells an unknown cluster from an unknown node; the emulator already words that one correctly and the checks' assertions on it pass.

Emulator: the status and the code are right (HTTP 400 / ResourceNotFound) but Error.Message is 'Specified cluster not found' — AWS's sentence with the leading 'ClusterNotExistsException: ' omitted. Both checks fail on their FIRST assertion over this message, so the DescribeCluster leg of sagemaker.attach-cluster-node-volume-cluster-not-found (which asserts the same sentence) was never reached and is expected to diverge identically, since the sentence comes from one shared cluster-lookup refusal helper.

REGRESSION / conflicting prior work (read before fixing): the fixed issue 20261225T221717Z-sagemaker-the-cluster-not-found-refusal-drops-the.md carries the replay keys of BOTH of these checks and claimed exactly this fix; the behavior is diverging again, so that fix did not hold. The still-open issue 20261226T195829Z-sagemaker-the-shared-cluster-not-found-sentence-is.md asserts the OPPOSITE for a third check (sagemaker.attach-cluster-node-volume-unknown-node-not-found), namely that the prefix must NOT be emitted; that check currently PASSES against the prefix-less sentence. The two demands cannot both be satisfied by one shared helper, and this issue is grounded in the two checks above, which both require the prefixed sentence. A fixer must reconcile the two, not flip the single shared helper back and forth.

Why: ResourceNotFound is the one error code AttachClusterNodeVolume / DescribeCluster / DescribeClusterNode declare, so a client cannot distinguish an absent cluster from an absent node by code. Clients that match AWS's exact sentence (equality or a startswith test on the exception-class prefix) stop recognising the unknown-cluster case against the emulator and fall through to a generic failure; retry/branch logic and runbooks keyed on it take the wrong branch.

Fix: the shared cluster-identifier not-found message in the SageMaker crate's cluster state slice — the helper every cluster lookup refuses through (used by the AttachClusterNodeVolume handler and by the cluster readers) must render AWS's full sentence including the class prefix and separator, while the distinct node-lookup sentence stays unprefixed. The refusal construction in the individual handlers then needs no change.

Traces: sagemaker.attach-cluster-node-volume-cluster-not-found, sagemaker.attach-cluster-node-volume-missing-node-not-found. Prior citations named services/service-com-amazonaws-sagemaker-sagemaker/src/ops/attach_cluster_node_volume.rs (the cluster refusal, and the correct node sentence next to it) and services/service-com-amazonaws-sagemaker-sagemaker/src/state/resource_lookups.rs (the shared helper); the checkout may have drifted.

## Evidence
Expected (AWS, from the recordings both checks replay):
  AttachClusterNodeVolume(ClusterArn=<well-formed ARN naming no cluster>, NodeId=i-<8..17 hex>, VolumeId=vol-<real EBS volume>)
    -> HTTP 400, Error.Code='ResourceNotFound', Error.Message='ClusterNotExistsException: Specified cluster not found'
  DescribeCluster(ClusterName=<that same ARN>)
    -> HTTP 400, Error.Code='ResourceNotFound', Error.Message='ClusterNotExistsException: Specified cluster not found'
Actual (emulator): HTTP 400, Error.Code='ResourceNotFound' (correct), Error.Message='Specified cluster not found' — the leading 'ClusterNotExistsException: ' is missing.

Message anatomy: the entire string 'ClusterNotExistsException: Specified cluster not found' is fixed text; NO part of it is taken from the request or from emulator state. The divergence is solely the dropped 'ClusterNotExistsException: ' prefix.

Replay output:
  [mismatch] sagemaker.attach-cluster-node-volume-cluster-not-found —
    check_sagemaker_attach_cluster_node_volume_cluster_not_found.py line 41:
    AssertionError: expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'
  [mismatch] sagemaker.attach-cluster-node-volume-missing-node-not-found —
    check_sagemaker_attach_cluster_node_volume_missing_node_not_found.py line 50:
    AssertionError: expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'

Controls in the same checks that already pass (so only the cluster-lookup sentence diverges):
  - the same call with NodeId='not-a-real-node-id' is refused ValidationException with AWS's exact constraint sentence "1 validation error detected: Value 'not-a-real-node-id' at 'nodeId' failed to satisfy constraint: Member must satisfy regular expression pattern: i-[a-f0-9]{8}(?:[a-f0-9]{9})?";
  - the node-scoped sentence 'Specified cluster node not found' (DescribeClusterNode) is emitted unprefixed, as AWS words it.

## Steps to Reproduce
1. Create an EBS volume with EC2 (first available AZ, gp3, 1 GiB) so VolumeId names a real volume.
2. Build a well-formed but nonexistent cluster ARN: arn:aws:sagemaker:<region>:<account>:cluster/<12 lowercase hex chars>.
3. Call sagemaker AttachClusterNodeVolume(ClusterArn=<that ARN>, NodeId='i-0123456789abcdef0', VolumeId=<the volume>).
4. Read Error.Code and Error.Message from the ClientError: AWS answers ResourceNotFound / 'ClusterNotExistsException: Specified cluster not found'; the emulator answers ResourceNotFound / 'Specified cluster not found'.
5. Call DescribeCluster(ClusterName=<that ARN>) and compare the same two fields — the same prefixed sentence is expected.
6. Call DescribeClusterNode(ClusterName=<that ARN>, NodeId='i-0123456789abcdef0') to confirm the node sentence ('Specified cluster node not found') stays distinct and unprefixed.
7. Re-replay sagemaker.attach-cluster-node-volume-cluster-not-found and sagemaker.attach-cluster-node-volume-missing-node-not-found, and also sagemaker.attach-cluster-node-volume-unknown-node-not-found (which currently passes and demands the opposite wording) to confirm the reconciliation.
