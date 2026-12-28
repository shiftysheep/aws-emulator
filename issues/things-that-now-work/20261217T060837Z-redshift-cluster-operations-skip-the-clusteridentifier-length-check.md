Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cancel-resize-identifier-length-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cancel-resize-identifier-length-edge redshift-delete-cluster-identifier-length-edge redshift-describe-cluster-db-revisions-identifier-and-marker-edges redshift-failover-primary-compute-identifier-length-edge redshift-maintenance-cluster-identifier-length-edge redshift-modify-cluster-db-revision-identifier-length-edge redshift-modify-cluster-identifier-length-edge redshift-pause-cluster-identifier-length-edge redshift-reboot-cluster-identifier-length-edge redshift-resize-cluster-identifier-length-edge
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|CancelResize|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|CancelResize|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|CancelResize|4xx->4xx|status
Issue-Key: redshift|DeleteCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|DeleteCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DeleteCluster|4xx->4xx|status
Issue-Key: redshift|DescribeClusterDbRevisions|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|DescribeClusterDbRevisions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeClusterDbRevisions|4xx->4xx|status
Issue-Key: redshift|FailoverPrimaryCompute|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|FailoverPrimaryCompute|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|FailoverPrimaryCompute|4xx->4xx|status
Issue-Key: redshift|ModifyClusterMaintenance|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|ModifyClusterMaintenance|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ModifyClusterMaintenance|4xx->4xx|status
Issue-Key: redshift|ModifyClusterDbRevision|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|ModifyClusterDbRevision|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ModifyClusterDbRevision|4xx->4xx|status
Issue-Key: redshift|ModifyCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|ModifyCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ModifyCluster|4xx->4xx|status
Issue-Key: redshift|PauseCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|PauseCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|PauseCluster|4xx->4xx|status
Issue-Key: redshift|RebootCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|RebootCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|RebootCluster|4xx->4xx|status
Issue-Key: redshift|ResizeCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|ResizeCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ResizeCluster|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 4170033812428dc023f4bb1838c9cb103c070f22

# redshift cluster operations skip the ClusterIdentifier length check and answer 404 ClusterNotFound instead of 400 InvalidParameterValue

> _Note: this issue was identified against the code base at commit `4170033812428dc023f4bb1838c9cb103c070f22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyCluster

## Description
Ten net-new root causes on the Redshift provisioned control plane, all the same shape: an operation that takes a ClusterIdentifier performs NO syntactic pre-validation of that identifier. Amazon Redshift validates the identifier's documented syntax BEFORE it looks a cluster up, so an identifier longer than 63 characters is refused as a malformed PARAMETER (HTTP 400, awsQuery code InvalidParameterValue) and the cluster store is never consulted. The emulator goes straight to the lookup, misses, and answers the operation's not-found fault (HTTP 404, ClusterNotFound) instead. Status, error code and message all diverge, on every one of these operations.

The requirement in every cause below is identical: for a ClusterIdentifier longer than the documented 63-character maximum, answer HTTP 400 with awsQuery code InvalidParameterValue and the message 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.' — fixed text in full, with the PARAMETER NAME as the only part that varies by operation (two operations below name a different parameter in the sentence, as recorded) and the limit stated as the documented 63. The offending identifier is NOT echoed in this message. Nothing is looked up, so no not-found fault can be reached on this path.

=== Cause 1 of 10: CancelResize ===
AWS: Smithy (com.amazonaws.redshift): CancelResize$ClusterIdentifier -> String, required; CreateCluster$ClusterIdentifier documents 'Must contain from 1 to 63 alphanumeric characters or hyphens', and the operation models ClusterNotFoundFault (404, ClusterNotFound) and InvalidClusterStateFault (400). The 400/InvalidParameterValue refusal for an over-long identifier is recorded behavior only: the recording shows HTTP 400, Error.Type Sender, Error.Code 'InvalidParameterValue', Error.Message 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: HTTP 404, Error.Code 'ClusterNotFound', Error.Message 'Cluster <identifier> not found.' — i.e. the identifier reached the store lookup.
Why: a client cannot distinguish 'you sent a malformed identifier' (never retryable, a client-side bug) from 'no such cluster' (a legitimate 404 a poller or a delete-if-exists path treats as success). An SDK retry/ignore-404 wrapper silently swallows a malformed request.
Fix: the ClusterIdentifier validation step of the CancelResize handler, ahead of the store lookup; the service needs one shared identifier-syntax check (a documented-syntax rule in the Redshift crate's state, alongside the existing cluster_not_found_message wordings) that every ClusterIdentifier-taking operation calls FIRST.

=== Cause 2 of 10: DeleteCluster ===
AWS: same model basis (DeleteCluster$ClusterIdentifier required, 'Must contain lowercase characters' / 1-63 character identifier syntax; ClusterNotFoundFault 404). Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / 'Cluster <identifier> not found.'
Why: as cause 1, and worse for a delete: a delete-if-exists script reads the 404 as 'already gone' and reports success for a request AWS rejects outright.
Fix: the DeleteCluster handler's parameter validation, ahead of the lookup.

=== Cause 3 of 10: DescribeClusterDbRevisions ===
AWS: Smithy: DescribeClusterDbRevisions$ClusterIdentifier -> String (optional), errors ClusterNotFoundFault (404, ClusterNotFound) and InvalidClusterStateFault (400). Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / 'Cluster <identifier> not found.'
Why: as cause 1, on a read a client uses to discover revisions before calling ModifyClusterDbRevision.
Fix: the DescribeClusterDbRevisions handler's parameter validation, ahead of the lookup.

=== Cause 4 of 10: FailoverPrimaryCompute ===
AWS: Smithy: FailoverPrimaryCompute$ClusterIdentifier required; models ClusterNotFoundFault (404). Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / 'Cluster not found: <identifier>'
Why: as cause 1.
Fix: the FailoverPrimaryCompute handler's parameter validation, ahead of the lookup.

=== Cause 5 of 10: ModifyClusterMaintenance ===
AWS: Smithy: ModifyClusterMaintenance$ClusterIdentifier required; models ClusterNotFoundFault (404). Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / 'Cluster <identifier> not found.'
Why: as cause 1.
Fix: the ModifyClusterMaintenance handler's parameter validation, ahead of the lookup.

=== Cause 6 of 10: ModifyClusterDbRevision ===
AWS: Smithy: ModifyClusterDbRevision$ClusterIdentifier required; models ClusterNotFoundFault (404), ClusterOnLatestRevisionFault, InvalidClusterStateFault. Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / 'Cluster <identifier> not found.'
Why: as cause 1.
Fix: the ModifyClusterDbRevision handler's parameter validation, ahead of the lookup.

=== Cause 7 of 10: ModifyCluster ===
AWS: Smithy: ModifyCluster$ClusterIdentifier required ('Must contain from 1 to 63 alphanumeric characters or hyphens'); models ClusterNotFoundFault (404) among many 400s. Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / 'Cluster not found: <identifier>'
Why: as cause 1.
Fix: the ModifyCluster handler's parameter validation, ahead of the lookup.

=== Cause 8 of 10: PauseCluster ===
AWS: Smithy: PauseCluster$ClusterIdentifier required; errors ClusterNotFoundFault (404, ClusterNotFound), InvalidClusterStateFault (400), UnsupportedOperationFault (400). Recording: 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / ClusterNotFound / "Cluster <identifier> can't be found."
Why: as cause 1.
Fix: the PauseCluster handler's parameter validation, ahead of the lookup.

=== Cause 9 of 10: RebootCluster ===
AWS: Smithy: RebootCluster$ClusterIdentifier required; models ClusterNotFoundFault (404). Recording: 400 / InvalidParameterValue, and the sentence names a DIFFERENT parameter: 'The parameter DBInstanceIdentifer is not a valid identifier because it is longer than 63 characters.' (AWS's own spelling, including the missing 'i' in 'Identifer'). So for this operation the fixed text is that sentence verbatim; the variable part is still only the stated limit/parameter name, and the identifier is not echoed.
Emulator: 404 / ClusterNotFound / 'Cluster not found: <identifier>'
Why: as cause 1; additionally a client matching on the message text sees neither the status nor the parameter name AWS reports.
Fix: the RebootCluster handler's parameter validation, ahead of the lookup, wording the refusal with the parameter name AWS uses for this operation.

=== Cause 10 of 10: ResizeCluster ===
AWS: Smithy: ResizeCluster$ClusterIdentifier required; models ClusterNotFoundFault (404), InvalidClusterStateFault, UnsupportedOperationFault. Recording: 400 / InvalidParameterValue / 'The parameter DBInstanceIdentifier is not a valid identifier because it is longer than 63 characters.' (this operation names 'DBInstanceIdentifier', spelled correctly, unlike RebootCluster).
Emulator: 404 / ClusterNotFound / 'Cluster not found: <identifier>'
Why: as cause 1.
Fix: the ResizeCluster handler's parameter validation, ahead of the lookup, with this operation's parameter name in the sentence.

Traces: cause 1 redshift-cancel-resize-identifier-length-edge#task#2; cause 2 redshift-delete-cluster-identifier-length-edge#task#2; cause 3 redshift-describe-cluster-db-revisions-identifier-and-marker-edges#task#2; cause 4 redshift-failover-primary-compute-identifier-length-edge#task#2; cause 5 redshift-maintenance-cluster-identifier-length-edge#task#2; cause 6 redshift-modify-cluster-db-revision-identifier-length-edge#task#2; cause 7 redshift-modify-cluster-identifier-length-edge#task#2; cause 8 redshift-pause-cluster-identifier-length-edge#task#2; cause 9 redshift-reboot-cluster-identifier-length-edge#task#2; cause 10 redshift-resize-cluster-identifier-length-edge#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 622 steps, 572 passed, 50 mismatched, score 92.0%). Every cause below is a single-step cluster, verdict 'mismatch', expected 400 / actual 404.

Cause 1 CancelResize (redshift-cancel-resize-identifier-length-edge#task#2):
  status: expected 400, got 404
  $.ErrorResponse.Error.Code: expected 'InvalidParameterValue', got 'ClusterNotFound'
  $.ErrorResponse.Error.Message: expected 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.', got 'Cluster sim2real-probe-rs-a4268f5a8cf7d43f60ea2041a542345b7f7a93b1f17c7e not found.'
  (the sim2real-probe-rs-... string is this run's generated over-long identifier, not a requirement; AWS's message does not echo it at all)

Cause 2 DeleteCluster (redshift-delete-cluster-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; Message 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.' -> 'Cluster <id> not found.'

Cause 3 DescribeClusterDbRevisions (redshift-describe-cluster-db-revisions-identifier-and-marker-edges#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; same expected sentence, got 'Cluster <id> not found.'

Cause 4 FailoverPrimaryCompute (redshift-failover-primary-compute-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; got 'Cluster not found: <id>'

Cause 5 ModifyClusterMaintenance (redshift-maintenance-cluster-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; got 'Cluster <id> not found.'

Cause 6 ModifyClusterDbRevision (redshift-modify-cluster-db-revision-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; got 'Cluster <id> not found.'

Cause 7 ModifyCluster (redshift-modify-cluster-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; got 'Cluster not found: <id>'

Cause 8 PauseCluster (redshift-pause-cluster-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; got "Cluster <id> can't be found."

Cause 9 RebootCluster (redshift-reboot-cluster-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; Message expected 'The parameter DBInstanceIdentifer is not a valid identifier because it is longer than 63 characters.', got 'Cluster not found: <id>'

Cause 10 ResizeCluster (redshift-resize-cluster-identifier-length-edge#task#2): status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; Message expected 'The parameter DBInstanceIdentifier is not a valid identifier because it is longer than 63 characters.', got 'Cluster not found: <id>'

Source read: the Redshift crate's state module carries per-operation ClusterNotFoundFault wordings (ClusterNotFoundWording / cluster_not_found_message, which is where every 'got' sentence above comes from) but NO identifier-syntax rule at all — there is no 'not a valid identifier' text anywhere in the crate's state, which is consistent with the lookup being reached on every one of these paths.

## Steps to Reproduce
For each cause, call the named operation with a ClusterIdentifier of 64 or more characters (e.g. a 'sim2real-probe-rs-' prefix padded to 70 hex characters) against a store where no such cluster exists:
1. CancelResize(ClusterIdentifier=<64+ chars>) — expect 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'; observe 404 / ClusterNotFound.
2. Repeat with DeleteCluster, DescribeClusterDbRevisions, FailoverPrimaryCompute, ModifyClusterMaintenance, ModifyClusterDbRevision, ModifyCluster, PauseCluster (same expectation), RebootCluster (expected sentence names 'DBInstanceIdentifer') and ResizeCluster (expected sentence names 'DBInstanceIdentifier').
3. Cross-check that the refusal is pre-lookup: CREATE a cluster, then call the same operation with an over-long identifier — AWS still answers 400/InvalidParameterValue, never a state-dependent fault.
4. Re-replay all ten bindings to confirm: redshift-cancel-resize-identifier-length-edge#task#2, redshift-delete-cluster-identifier-length-edge#task#2, redshift-describe-cluster-db-revisions-identifier-and-marker-edges#task#2, redshift-failover-primary-compute-identifier-length-edge#task#2, redshift-maintenance-cluster-identifier-length-edge#task#2, redshift-modify-cluster-db-revision-identifier-length-edge#task#2, redshift-modify-cluster-identifier-length-edge#task#2, redshift-pause-cluster-identifier-length-edge#task#2, redshift-reboot-cluster-identifier-length-edge#task#2, redshift-resize-cluster-identifier-length-edge#task#2.
