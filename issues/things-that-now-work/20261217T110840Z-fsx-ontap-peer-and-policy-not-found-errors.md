Issue-Source: trace-sweep-divergence
Issue-Trace: fsx-cluster-peer-describe-scoping-and-absent-ids
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fsx-cluster-peer-describe-scoping-and-absent-ids fsx-ontap-peer-and-policy-absent-delete-guards fsx-snapmirror-policy-describe-scoping-and-absent-ids fsx-snapshot-policy-describe-scoping-and-absent-ids
Issue-Shape-Id: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Key: fsx|DescribeClusterPeers|4xx->4xx|$.Message
Issue-Key: fsx|DeleteClusterPeer|4xx->4xx|$.Message
Issue-Key: fsx|DeleteSnapshotPolicy|4xx->4xx|$.Message
Issue-Key: fsx|DeleteSnapmirrorPolicy|4xx->4xx|$.Message
Issue-Key: fsx|DescribeSnapmirrorPolicies|4xx->4xx|$.Message
Issue-Key: fsx|DescribeSnapshotPolicies|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: 78ffba4a40343319a24c4d210bbd1bd096de0a07

# fsx: ONTAP peer and policy not-found errors carry emulator-invented Message text instead of AWS's "Unable to <verb> ... because the ... is not found" wording

> _Note: this issue was identified against the code base at commit `78ffba4a40343319a24c4d210bbd1bd096de0a07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterPeers

## Description
Six net-new causes, one shared fault: every FSx ONTAP peer/policy not-found path in the emulator synthesizes its own error message of the form "<Resource> '<id>' does not exist." instead of the message AWS returns for these error classes, which is the fixed sentence "Unable to <operation verb> <resource> because the <resource> is not found" with NO id interpolated. The HTTP status (400) and the error code are already correct in each case; only the `Message` member diverges, so this is a message-construction fault in the shared FSx not-found error helper rather than six independent handler bugs.

In every cause below, the AWS message is entirely FIXED TEXT: there is no variable part at all, and in particular the requested id is NOT part of it. The emulator's message is the inverse — it is a template whose only content is the recorded id. The ids quoted below ('clusterpeer-82a2e3c9b7aecb3ca', 'snapshotpol-d8c81aa40e19492fd', 'snapmirrorpol-0e8d907dcbc5e498f', 'snapmirrorpol-f72f295736c5f2ba0', 'snapshotpol-037a57a2a2b4874cc') are per-run values from those recordings and are not themselves a requirement; the requirement is that no id appear in the message at all.

Cause 1 of 6: DescribeClusterPeers on an absent cluster-peer id (fixture fsx-cluster-peer-describe-scoping-and-absent-ids, step task#3).
  AWS:      Smithy: DescribeClusterPeers binds error ClusterPeerNotFound (client, httpError 400, doc "No Amazon FSx cluster peers were found based on the supplied parameters"); its Message member targets ErrorMessage @length 1..256. Recorded response: HTTP 400 with Message exactly "Unable to describe cluster peer because the cluster peer is not found".
  Emulator: HTTP 400 with Message "Cluster peer 'clusterpeer-82a2e3c9b7aecb3ca' does not exist."
  Why:      A client that matches or surfaces the AWS not-found sentence (log scraping, user-facing error text, message-based test assertions) sees text that never occurs on AWS, and sees a resource id echoed back where AWS deliberately does not echo one.
  Fix:      The DescribeClusterPeers handler's not-found branch / the shared FSx not-found error-message constructor.
  Traces:   fsx-cluster-peer-describe-scoping-and-absent-ids#task#3 (also task#4 in the same cluster).

Cause 2 of 6: DeleteClusterPeer on an absent cluster-peer id (fixture fsx-ontap-peer-and-policy-absent-delete-guards, step task#5).
  AWS:      Smithy: DeleteClusterPeer binds ClusterPeerNotFound (client, httpError 400). Recorded response: HTTP 400 with Message exactly "Unable to delete cluster peer because the cluster peer is not found".
  Emulator: HTTP 400 with Message "Cluster peer 'clusterpeer-33c99b277dfc035bb' does not exist."
  Why:      Same as Cause 1; additionally the delete guard's message no longer distinguishes the delete path from the describe path the way AWS's verb does.
  Fix:      The DeleteClusterPeer handler's existence guard / the shared FSx not-found error-message constructor.
  Traces:   fsx-ontap-peer-and-policy-absent-delete-guards#task#5.

Cause 3 of 6: DeleteSnapshotPolicy on an absent snapshot-policy id (fixture fsx-ontap-peer-and-policy-absent-delete-guards, step task#6).
  AWS:      Smithy: DeleteSnapshotPolicy binds SnapshotPolicyNotFound (client, httpError 400, doc "No Amazon FSx snapshot policies were found based on the supplied parameters"). Recorded response: HTTP 400 with Message exactly "Unable to delete snapshot policy because the snapshot policy is not found".
  Emulator: HTTP 400 with Message "Snapshot policy 'snapshotpol-d8c81aa40e19492fd' does not exist."
  Why:      Same as Cause 1.
  Fix:      The DeleteSnapshotPolicy handler's existence guard / the shared FSx not-found error-message constructor.
  Traces:   fsx-ontap-peer-and-policy-absent-delete-guards#task#6.

Cause 4 of 6: DeleteSnapmirrorPolicy on an absent SnapMirror-policy id (fixture fsx-ontap-peer-and-policy-absent-delete-guards, step task#7).
  AWS:      Smithy: DeleteSnapmirrorPolicy binds SnapmirrorPolicyNotFound (client, httpError 400, doc "No Amazon FSx SnapMirror policies were found based on the supplied parameters"). Recorded response: HTTP 400 with Message exactly "Unable to delete SnapMirror policy because the SnapMirror policy is not found" — note AWS's casing "SnapMirror" in prose, not "Snapmirror".
  Emulator: HTTP 400 with Message "SnapMirror policy 'snapmirrorpol-0e8d907dcbc5e498f' does not exist."
  Why:      Same as Cause 1.
  Fix:      The DeleteSnapmirrorPolicy handler's existence guard / the shared FSx not-found error-message constructor.
  Traces:   fsx-ontap-peer-and-policy-absent-delete-guards#task#7.

Cause 5 of 6: DescribeSnapmirrorPolicies with an absent SnapMirror-policy id (fixture fsx-snapmirror-policy-describe-scoping-and-absent-ids, step task#4).
  AWS:      Smithy: DescribeSnapmirrorPolicies binds SnapmirrorPolicyNotFound (client, httpError 400). Recorded response: HTTP 400 with Message exactly "Unable to describe SnapMirror policy because the SnapMirror policy is not found".
  Emulator: HTTP 400 with Message "SnapMirror policy 'snapmirrorpol-f72f295736c5f2ba0' does not exist."
  Why:      Same as Cause 1.
  Fix:      The DescribeSnapmirrorPolicies handler's id-resolution branch / the shared FSx not-found error-message constructor.
  Traces:   fsx-snapmirror-policy-describe-scoping-and-absent-ids#task#4 (also task#5 in the same cluster).

Cause 6 of 6: DescribeSnapshotPolicies with an absent snapshot-policy id (fixture fsx-snapshot-policy-describe-scoping-and-absent-ids, step task#4).
  AWS:      Smithy: DescribeSnapshotPolicies binds SnapshotPolicyNotFound (client, httpError 400). Recorded response: HTTP 400 with Message exactly "Unable to describe snapshot policy because the snapshot policy is not found".
  Emulator: HTTP 400 with Message "Snapshot policy 'snapshotpol-037a57a2a2b4874cc' does not exist."
  Why:      Same as Cause 1.
  Fix:      The DescribeSnapshotPolicies handler's id-resolution branch / the shared FSx not-found error-message constructor.
  Traces:   fsx-snapshot-policy-describe-scoping-and-absent-ids#task#4 (also task#5 in the same cluster).

No open issue covers these: the existing fsx-named issues are cloudformation__fsx, ec2__fsx, datasync and service-quotas findings, none of which touch the FSx ONTAP peer/policy error surface. The replay marked none of these clusters as stub-blocked or owned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). All six clusters are verdict=mismatch with expected_status 400 == actual_status 400 and the sole diverging key $.Message:

1. fsx|DescribeClusterPeers (fsx-cluster-peer-describe-scoping-and-absent-ids#task#3, affects task#3, task#4): expected 'Unable to describe cluster peer because the cluster peer is not found', got "Cluster peer 'clusterpeer-82a2e3c9b7aecb3ca' does not exist."
2. fsx|DeleteClusterPeer (fsx-ontap-peer-and-policy-absent-delete-guards#task#5): expected 'Unable to delete cluster peer because the cluster peer is not found', got "Cluster peer 'clusterpeer-33c99b277dfc035bb' does not exist."
3. fsx|DeleteSnapshotPolicy (fsx-ontap-peer-and-policy-absent-delete-guards#task#6): expected 'Unable to delete snapshot policy because the snapshot policy is not found', got "Snapshot policy 'snapshotpol-d8c81aa40e19492fd' does not exist."
4. fsx|DeleteSnapmirrorPolicy (fsx-ontap-peer-and-policy-absent-delete-guards#task#7): expected 'Unable to delete SnapMirror policy because the SnapMirror policy is not found', got "SnapMirror policy 'snapmirrorpol-0e8d907dcbc5e498f' does not exist."
5. fsx|DescribeSnapmirrorPolicies (fsx-snapmirror-policy-describe-scoping-and-absent-ids#task#4, affects task#4, task#5): expected 'Unable to describe SnapMirror policy because the SnapMirror policy is not found', got "SnapMirror policy 'snapmirrorpol-f72f295736c5f2ba0' does not exist."
6. fsx|DescribeSnapshotPolicies (fsx-snapshot-policy-describe-scoping-and-absent-ids#task#4, affects task#4, task#5): expected 'Unable to describe snapshot policy because the snapshot policy is not found', got "Snapshot policy 'snapshotpol-037a57a2a2b4874cc' does not exist."

Model grounding (services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json): ClusterPeerNotFound / SnapshotPolicyNotFound / SnapmirrorPolicyNotFound are client errors with httpError 400 and a single Message member targeting ErrorMessage @length 1..256; the model fixes the error shape and status (both already correct) but not the message text, so the required text is taken from the recorded responses above.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture fsx-cluster-peer-describe-scoping-and-absent-ids, step task#3 — DescribeClusterPeers with a ClusterPeerIds entry that is well-formed (^(clusterpeer-[0-9a-f]{17})$) but names no existing cluster peer. Observe HTTP 400 and compare $.Message against 'Unable to describe cluster peer because the cluster peer is not found'.
3. Cause 2: replay fsx-ontap-peer-and-policy-absent-delete-guards#task#5 — DeleteClusterPeer with an absent ClusterPeerId; compare $.Message against 'Unable to delete cluster peer because the cluster peer is not found'.
4. Cause 3: replay fsx-ontap-peer-and-policy-absent-delete-guards#task#6 — DeleteSnapshotPolicy with an absent SnapshotPolicyId; compare $.Message against 'Unable to delete snapshot policy because the snapshot policy is not found'.
5. Cause 4: replay fsx-ontap-peer-and-policy-absent-delete-guards#task#7 — DeleteSnapmirrorPolicy with an absent SnapmirrorPolicyId; compare $.Message against 'Unable to delete SnapMirror policy because the SnapMirror policy is not found'.
6. Cause 5: replay fsx-snapmirror-policy-describe-scoping-and-absent-ids#task#4 — DescribeSnapmirrorPolicies with an absent SnapmirrorPolicyIds entry; compare $.Message against 'Unable to describe SnapMirror policy because the SnapMirror policy is not found'.
7. Cause 6: replay fsx-snapshot-policy-describe-scoping-and-absent-ids#task#4 — DescribeSnapshotPolicies with an absent SnapshotPolicyIds entry; compare $.Message against 'Unable to describe snapshot policy because the snapshot policy is not found'.
8. In each case the status and error code match but the message is the emulator's "<Resource> '<id>' does not exist." template. All six must return AWS's fixed sentence, with no id interpolated, before this issue is closed.
