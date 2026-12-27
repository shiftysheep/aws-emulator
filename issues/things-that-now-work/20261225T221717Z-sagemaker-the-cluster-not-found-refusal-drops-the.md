Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.attach-cluster-node-volume-cluster-not-found sagemaker.attach-cluster-node-volume-missing-node-not-found
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.attach-cluster-node-volume-cluster-not-found|run#12|AssertionError|assert msg == expected, f"expected message {expected!r}, got {msg!r}"
Issue-Key: sagemaker.attach-cluster-node-volume-missing-node-not-found|run#12|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 2ee3d9702019ec4969c7215e1221dc5fc2f2545d

# sagemaker: the cluster-not-found refusal drops the 'ClusterNotExistsException: ' class prefix AWS puts in the ResourceNotFound message

> _Note: this issue was identified against the code base at commit `2ee3d9702019ec4969c7215e1221dc5fc2f2545d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachClusterNodeVolume

## Description
Cause 1 of 1: every HyperPod cluster lookup that answers the modelled ResourceNotFound renders the message as the bare condition, dropping the exception-class prefix AWS carries inside that message. Failing checks: sagemaker.attach-cluster-node-volume-cluster-not-found, sagemaker.attach-cluster-node-volume-missing-node-not-found.

AWS: Smithy (com.amazonaws.sagemaker) — AttachClusterNodeVolume, DescribeCluster and DescribeClusterNode each declare exactly one error, ResourceNotFound (client error, HTTP 400), so the error CODE alone cannot tell a caller which reference failed; the discriminator AWS ships is the message. Recorded behavior: for a well-formed ClusterArn naming no cluster, both AttachClusterNodeVolume and DescribeCluster answer Error.Code=ResourceNotFound with Error.Message exactly 'ClusterNotExistsException: Specified cluster not found'. That whole sentence is FIXED text — the message interpolates nothing from the request (the ARN, the NodeId and the VolumeId are echoed nowhere), so there are no variable parts to fill in. The discriminating control in the same checks shows AWS keeps a malformed NodeId on a ValidationException with the standard constraint sentence ('1 validation error detected: Value ... at 'nodeId' failed to satisfy constraint: Member must satisfy regular expression pattern: i-[a-f0-9]{8}(?:[a-f0-9]{9})?'), which the emulator does answer correctly.

Emulator: the same call is refused with the right status and the right code (ResourceNotFound) but with Error.Message 'Specified cluster not found' — the leading 'ClusterNotExistsException: ' is omitted. The omission is deliberate in the handler: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/attach_cluster_node_volume.rs lines 196-211 build the refusal from store.node_scoped_cluster_not_found(&input.cluster_arn) and the comment states the class is 'left to the response's error-code field', which is not what AWS does — AWS keeps the generic ResourceNotFound code AND names the class in the message. The node-scoped half (crate::state::CLUSTER_NODE_NOT_FOUND, same file lines 258-270) is the sentence that must stay distinct from this one.

Why: a client cannot tell an absent cluster from an absent node or from any other missing cluster-scoped resource, because all of them arrive as ResourceNotFound and the only thing AWS varies is the message. Error handlers, retry/branch logic and runbooks that match on AWS's exact sentence (or parse the leading exception class out of it) take the wrong branch against the emulator, and a parity test that asserts the AWS message fails on a response that is otherwise correct.

Fix: the shared cluster-not-found refusal text in the SageMaker crate's cluster state slice — the helper the handlers call (node_scoped_cluster_not_found, and the cluster-lookup refusal DescribeCluster/DescribeClusterNode share) must render AWS's full sentence, with the node-not-found sentence kept distinct from it.

Traces: sagemaker.attach-cluster-node-volume-cluster-not-found and sagemaker.attach-cluster-node-volume-missing-node-not-found, both [mismatch] with AssertionError: expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'. No open issue carries either check's replay key.

## Evidence
Expected (AWS): AttachClusterNodeVolume(ClusterArn=<well-formed arn naming no cluster>, NodeId=i-<17 hex>, VolumeId=vol-...) -> HTTP 400, Error.Code='ResourceNotFound', Error.Message='ClusterNotExistsException: Specified cluster not found' (fixed text, nothing interpolated). DescribeCluster(ClusterName=<that arn>) -> the same code and the same message.
Actual (emulator): HTTP 400, Error.Code='ResourceNotFound' (correct), Error.Message='Specified cluster not found' — the 'ClusterNotExistsException: ' prefix is missing.
Control that already passes: the same call with NodeId='not-a-real-node-id' is refused ValidationException with AWS's exact constraint sentence, so only the not-found sentence diverges.

## Steps to Reproduce
1. Create an EBS volume with EC2 (any AZ, gp3, 1 GiB) so VolumeId is real.
2. Build a well-formed cluster ARN for a cluster that does not exist: arn:aws:sagemaker:<region>:<account>:cluster/<12 lowercase hex>.
3. Call sagemaker AttachClusterNodeVolume(ClusterArn=<that arn>, NodeId='i-0123456789abcdef0', VolumeId=<the volume>).
4. Read Error.Code and Error.Message: AWS answers ResourceNotFound / 'ClusterNotExistsException: Specified cluster not found'; the emulator answers ResourceNotFound / 'Specified cluster not found'.
5. Call DescribeCluster(ClusterName=<that arn>) and DescribeClusterNode(ClusterName=<that arn>, NodeId='i-0123456789abcdef0') and compare the same two fields.
