Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.cluster-update-config-lifecycle eks.cluster-update-serialization eks.eks-concurrent-update-cluster-config-admits-exactly-one-update eks.cluster-version-update-in-progress-keeps-old-version-and-refuses-second eks.cancel-update-completed-state-rejected eks.cancel-update-version-rollback-transitions-to-cancelled eks.ekscc-update-cluster-config-while-creating-rejected eks.delete-cluster-blocked-by-nodegroup-dependency eks.concurrent-cluster-delete-conflict
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.cluster-update-config-lifecycle|_wait_for#8|AssertionError|raise AssertionError(f"timed out after {timeout_s}s waiting for {desc}; last={last!r}")
Issue-Key: eks.cluster-update-serialization|_error#9|AssertionError|raise AssertionError("expected the call to be refused, but it succeeded")
Issue-Key: eks.eks-concurrent-update-cluster-config-admits-exactly-one-update|run#12|AssertionError|assert len(accepted) == 1, (
Issue-Key: eks.cluster-version-update-in-progress-keeps-old-version-and-refuses-second|_poll_until#10|AssertionError|raise AssertionError(f"timed out waiting for {desc}; last={last!r}")
Issue-Key: eks|CancelUpdate|InvalidRequestException
Issue-Key: eks.ekscc-update-cluster-config-while-creating-rejected|run#8|AssertionError|assert code == "InvalidRequestException", (
Issue-Key: eks|DescribeCluster|ResourceNotFoundException
Issue-Key: eks.concurrent-cluster-delete-conflict|run#11|AssertionError|assert code == "ResourceInUseException", (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# eks: 7 net-new causes — cluster updates apply synchronously, are not serialised, and refused deletes still delete

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateClusterConfig

## Description
Seven net-new root causes in the EKS cluster update/delete lifecycle. The emulator applies cluster mutations at request time and keeps no open-update state, so the UPDATING window, the one-update-per-cluster rule, CancelUpdate and the dependency gate on DeleteCluster are all unreachable. None of these checks is marked ALREADY FILED or OWNED in the suite report.

Cause 1 of 7: UpdateClusterConfig settles before the caller can observe it.
AWS: Smithy models UpdateClusterConfig POST /clusters/{name}/update-config returning an `update`; the cluster then reads status UPDATING until that update reaches Successful. The check polls DescribeCluster for status UPDATING while the returned update id is open.
Emulator: the change is applied inline; DescribeCluster keeps reporting status 'ACTIVE' for the whole 30s window and the update never shows as open.
Why: every client that waits for the cluster to leave ACTIVE (the eks CLI waiters, CloudFormation handlers, CDK) has no state to wait on and cannot tell an applied update from an unstarted one.
Fix: the UpdateClusterConfig handler's state — record an open update and flip cluster status to UPDATING until it completes.
Traces: eks.cluster-update-config-lifecycle.

Cause 2 of 7: a second UpdateClusterConfig while one is open is admitted.
AWS: Smithy models ResourceInUseException (409) on UpdateClusterConfig; EKS admits exactly one cluster update at a time and refuses the second with ResourceInUseException naming the open update ("Cannot <UpdateType> because cluster <name> currently has update <updateId> in progress").
Emulator: both simultaneous calls return 200 with distinct update ids ("2 of two simultaneous UpdateClusterConfig calls were admitted"), and a second sequential call that must be refused "succeeded".
Why: concurrent control-plane writers (two pipelines, a retry racing itself) both believe they own the cluster, and the configuration that lands is whichever wrote last instead of a 409 the loser can retry.
Fix: the UpdateClusterConfig handler's validation plus the shared per-cluster open-update state.
Traces: eks.cluster-update-serialization, eks.eks-concurrent-update-cluster-config-admits-exactly-one-update.

Cause 3 of 7: UpdateClusterVersion applies the new version immediately.
AWS: Smithy models UpdateClusterVersion POST /clusters/{name}/updates with ResourceInUseException (409) and InvalidStateException; while the version update runs, DescribeCluster reports the OLD version and status UPDATING, and a second UpdateClusterVersion is refused.
Emulator: DescribeCluster already reports the new version ('1.37') with status 'ACTIVE' right after the call; the cluster never leaves ACTIVE.
Why: an upgrade appears complete the instant it is requested, so clients skip the wait and any gate that depends on the in-progress version (nodegroup upgrades, add-on compatibility) is never exercised.
Fix: the UpdateClusterVersion handler's state — hold the old version until the update it returned completes.
Traces: eks.cluster-version-update-in-progress-keeps-old-version-and-refuses-second.

Cause 4 of 7: CancelUpdate can never cancel, because updates are Successful on arrival.
AWS: Smithy models CancelUpdate POST /clusters/{name}/updates/{updateId}/cancel-update with InvalidRequestException/InvalidStateException; an update that is still InProgress is cancellable and transitions to Cancelled.
Emulator: CancelUpdate on an update the caller just started is refused InvalidRequestException "Update <updateId> is in status Successful and is no longer in progress, so it cannot be cancelled." (fixed text "Update " / " is in status " / " and is no longer in progress, so it cannot be cancelled.", with the id from the request and the status from state) — correct wording for a finished update, but no update is ever cancellable.
Why: the cancel path of a version rollback is unusable; a client that starts an upgrade and aborts it gets a 400 instead of a Cancelled update.
Fix: follows from Causes 1/3 — updates must stay InProgress; the CancelUpdate handler then needs the Cancelled transition.
Traces: eks.cancel-update-completed-state-rejected, eks.cancel-update-version-rollback-transitions-to-cancelled.

Cause 5 of 7: UpdateClusterConfig is accepted on a cluster that is still CREATING.
AWS: Smithy models InvalidRequestException (400) on UpdateClusterConfig; a cluster that has not reached ACTIVE cannot be reconfigured and the call is refused with InvalidRequestException.
Emulator: the call succeeds ('<succeeded>').
Why: a client can mutate a half-built cluster and gets no signal that the configuration may be overwritten when creation finishes.
Fix: the UpdateClusterConfig handler's validation — reject unless the cluster is ACTIVE.
Traces: eks.ekscc-update-cluster-config-while-creating-rejected.

Cause 6 of 7: a DeleteCluster refused for a dependent node group still removes the cluster.
AWS: Smithy models DeleteCluster DELETE /clusters/{name} with ResourceInUseException (409). With a node group attached it is refused ResourceInUseException "Cluster has nodegroups attached" (fixed text, no variable parts) and the cluster stays ACTIVE — a refusal leaves no effect.
Emulator: the refusal is answered, but the follow-up DescribeCluster fails ResourceNotFoundException "No cluster found for name: <name>." — the cluster was destroyed by the call that reported it could not be destroyed.
Why: the worst class of divergence: a client told its delete was rejected has in fact lost the cluster and every node group on it.
Fix: the DeleteCluster handler — the dependency check must run before any state mutation, and the refusal path must not mutate.
Traces: eks.delete-cluster-blocked-by-nodegroup-dependency.

Cause 7 of 7: concurrent DeleteCluster loses the ResourceInUseException.
AWS: of two simultaneous DeleteCluster calls one wins and the loser is refused ResourceInUseException (409) because the cluster is already DELETING.
Emulator: the loser gets ResourceNotFoundException — deletion completes inline, so the cluster is gone rather than DELETING.
Why: a racing caller cannot distinguish "someone else is deleting it" (retryable/expected) from "it never existed" (a bug in its own bookkeeping).
Fix: the DeleteCluster handler's state — a DELETING phase the second call can see.
Traces: eks.concurrent-cluster-delete-conflict.

## Evidence
Cause 1 — eks.cluster-update-config-lifecycle: "AssertionError: timed out after 30s waiting for cluster <name> status flips to UPDATING while update <id> is open; last={... 'status': 'ACTIVE' ...}".
Cause 2 — eks.eks-concurrent-update-cluster-config-admits-exactly-one-update: "AssertionError: 2 of two simultaneous UpdateClusterConfig calls were admitted; EKS must serialise them: [('api', <id>, None), ('audit', <id>, None)]"; eks.cluster-update-serialization: "AssertionError: expected the call to be refused, but it succeeded".
Cause 3 — eks.cluster-version-update-in-progress-keeps-old-version-and-refuses-second: "AssertionError: timed out waiting for cluster <name> to leave ACTIVE after UpdateClusterVersion; last={... 'version': '1.37', 'status': 'ACTIVE' ...}".
Cause 4 — eks.cancel-update-completed-state-rejected / eks.cancel-update-version-rollback-transitions-to-cancelled: "botocore.errorfactory.InvalidRequestException: ... when calling the CancelUpdate operation: Update <id> is in status Successful and is no longer in progress, so it cannot be cancelled."
Cause 5 — eks.ekscc-update-cluster-config-while-creating-rejected: "AssertionError: updating a CREATING cluster must be refused with InvalidRequestException; got '<succeeded>'".
Cause 6 — eks.delete-cluster-blocked-by-nodegroup-dependency: "botocore.errorfactory.ResourceNotFoundException: ... when calling the DescribeCluster operation: No cluster found for name: <name>." raised by the DescribeCluster that must show the cluster still ACTIVE after the refused DeleteCluster.
Cause 7 — eks.concurrent-cluster-delete-conflict: "AssertionError: a losing concurrent DeleteCluster must be ResourceInUseException, got ResourceNotFoundException".

## Steps to Reproduce
1. CreateCluster, wait for ACTIVE.
2. UpdateClusterConfig(name, logging=...) and immediately DescribeCluster → status stays ACTIVE, never UPDATING (Cause 1).
3. Issue two UpdateClusterConfig calls at once (e.g. enable 'api' and 'audit' logging) → both return 200 with distinct update ids instead of one 409 ResourceInUseException (Cause 2).
4. UpdateClusterVersion(name, version=<next>) then DescribeCluster → the new version is already reported with status ACTIVE (Cause 3).
5. CancelUpdate(name, updateId=<the id just returned>) → InvalidRequestException "... is in status Successful ..." (Cause 4).
6. CreateCluster and, before it reaches ACTIVE, call UpdateClusterConfig → accepted (Cause 5).
7. CreateNodegroup on an ACTIVE cluster, then DeleteCluster → ResourceInUseException "Cluster has nodegroups attached", then DescribeCluster → ResourceNotFoundException (Cause 6).
8. Fire two DeleteCluster calls concurrently → the loser gets ResourceNotFoundException instead of ResourceInUseException (Cause 7).
