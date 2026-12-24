Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.attach-cluster-node-volume-cluster-not-found sagemaker.attach-cluster-node-volume-missing-node-not-found
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.attach-cluster-node-volume-cluster-not-found|run#12|AssertionError|assert msg == expected, f"expected message {expected!r}, got {msg!r}"
Issue-Key: sagemaker.attach-cluster-node-volume-missing-node-not-found|run#12|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 26fd861b1dee283b2ea257bd1bd4c1b10781e598

# sagemaker: the HyperPod cluster-not-found refusal for an ARN-addressed cluster omits AWS's 'ClusterNotExistsException: ' prefix, so the message is 'Specified cluster not found' instead of 'ClusterNotExistsException: Specified cluster not found'

> _Note: this issue was identified against the code base at commit `26fd861b1dee283b2ea257bd1bd4c1b10781e598`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachClusterNodeVolume

## Description
Cause 1 of 1: the message SageMaker words a HyperPod cluster-not-found refusal with, when the cluster is addressed by ARN, is missing its leading error-class token.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) declares AttachClusterNodeVolume with exactly one modeled error, `ResourceNotFound` (errorKind client, HTTP 400, doc "Resource being access is not found."), and `ClusterArn` constrained to `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$`. DescribeCluster and DescribeClusterNode declare the same single `ResourceNotFound`. The model does not state the message text, so for the wording this is recorded behavior only: the recordings show AWS answering 400 with error code `ResourceNotFound` and the message `ClusterNotExistsException: Specified cluster not found` when the ARN names a cluster the account does not hold — both for AttachClusterNodeVolume and for the independent DescribeCluster read-back of the same ARN. The whole message is FIXED text for this error class; it interpolates nothing from the request (no ARN, no name, no id, no timestamp). The sibling node-not-found sentence, recorded as `Specified cluster node not found` (DescribeClusterNode), carries NO such prefix — so the prefix belongs specifically to the cluster-not-found class, and is what distinguishes the two conditions that share the `ResourceNotFound` code.

Emulator: the emulator answers the correct code (`ResourceNotFound`) and the correct status (400), but the message is `Specified cluster not found` — the fixed sentence with the leading `ClusterNotExistsException: ` dropped. Replay output for both grounded checks: "expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'". The emulator's node-not-found sentence is already correct, so only the cluster arm diverges.

Why: callers discriminate the two `ResourceNotFound` conditions of one HyperPod request — the cluster the request addresses versus the node it names inside it — by the message, because the code is identical for both. Client code and operator runbooks that match on AWS's recorded `ClusterNotExistsException:` class token (a substring match, a prefix split on ': ', or a parse of the class out of the message) see no match at all against the emulator, so a nonexistent cluster is silently treated as an unclassified not-found, or as the node-not-found case. Any log/alert grading that keys on the class token loses the cluster arm entirely.

Fix: the shared cluster-not-found wording helper in this service's state slice — the ARN branch of `crate::state::cluster_not_found`, which every cluster reader, the delete, the node-inventory, the node-batch and the node-volume operations route through. The ARN branch must emit the class-prefixed fixed sentence; the by-name branch and the node-not-found constant are unchanged, and the error code and 400 status already match. Nothing per-request is interpolated, so this is a wording change in one place, not a per-handler change.

Traces: the two failing checks below. Both fail on the AttachClusterNodeVolume call made with an ARN-form ClusterArn for a cluster that was never created; each check then re-asserts the same sentence through a second operation (DescribeCluster in the first, DescribeClusterNode in the second) that reaches the same helper.

## Evidence
Expected (recorded AWS), AttachClusterNodeVolume with ClusterArn naming a cluster the account does not hold, NodeId matching ^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$, VolumeId a volume the account does hold:
  HTTP 400, Error.Code = "ResourceNotFound",
  Error.Message = "ClusterNotExistsException: Specified cluster not found"   (entirely fixed text — no request value is interpolated)
The same ARN read back with DescribeCluster: HTTP 400, Code "ResourceNotFound", Message "ClusterNotExistsException: Specified cluster not found".
The node arm, DescribeClusterNode for a well-formed NodeId: HTTP 400, Code "ResourceNotFound", Message "Specified cluster node not found" (NO prefix).

Actual (emulator):
  HTTP 400, Error.Code = "ResourceNotFound"  (correct),
  Error.Message = "Specified cluster not found"  (the "ClusterNotExistsException: " prefix is absent)

Replay assertions:
  sagemaker.attach-cluster-node-volume-cluster-not-found
    check_sagemaker_attach_cluster_node_volume_cluster_not_found.py:41
    AssertionError: expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'
  sagemaker.attach-cluster-node-volume-missing-node-not-found
    check_sagemaker_attach_cluster_node_volume_missing_node_not_found.py:50
    AssertionError: expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'

Source of the divergence in the checkout:
  services/service-com-amazonaws-sagemaker-sagemaker/src/state.rs:4304  CLUSTER_NOT_FOUND = "Specified cluster not found"
  services/service-com-amazonaws-sagemaker-sagemaker/src/state.rs:4327-4332  cluster_not_found(): the ARN branch returns CLUSTER_NOT_FOUND unprefixed
  services/service-com-amazonaws-sagemaker-sagemaker/src/ops/attach_cluster_node_volume.rs:205-210  the ResourceNotFound raised from store.cluster_not_found(&input.cluster_arn)
  (contrast state.rs:4340 CLUSTER_NODE_NOT_FOUND = "Specified cluster node not found", which matches AWS as-is)

No existing open issue covers this wording; 20261208T000821Z-sagemaker-the-hyperpod-cluster-node-lifecycle-check-cannot.md concerns an IAM AttachRolePolicy 404 that prevents a different HyperPod check from starting, not the cluster-not-found message.

## Steps to Reproduce
1. Boot the emulator and point a botocore sagemaker/ec2/sts client at it.
2. Create a real EBS volume so the volume precondition passes:
     az = ec2.describe_availability_zones()['AvailabilityZones'][0]['ZoneName']
     vol = ec2.create_volume(AvailabilityZone=az, Size=1, VolumeType='gp3')['VolumeId']
3. Build an ARN for a cluster that was never created, using the caller's own account id:
     acct = sts.get_caller_identity()['Account']
     cluster_arn = f"arn:aws:sagemaker:{region}:{acct}:cluster/{uuid.uuid4().hex[:12]}"
4. Call sagemaker.attach_cluster_node_volume(ClusterArn=cluster_arn, NodeId='i-0123456789abcdef0', VolumeId=vol).
5. Observe the ClientError: Error.Code is 'ResourceNotFound' (correct) but Error.Message is 'Specified cluster not found'. AWS answers 'ClusterNotExistsException: Specified cluster not found'.
6. Read the same ARN back with sagemaker.describe_cluster(ClusterName=cluster_arn) — same code, same missing prefix.
7. For contrast, sagemaker.describe_cluster_node(ClusterName=cluster_arn, NodeId='i-0123456789abcdef0') returns 'Specified cluster node not found', which already matches AWS exactly.
8. Re-replay sagemaker.attach-cluster-node-volume-cluster-not-found and sagemaker.attach-cluster-node-volume-missing-node-not-found to confirm a fix.
