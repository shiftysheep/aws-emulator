Issue-Source: trace-sweep-divergence
Issue-Trace: cancel-pending-step-behind-running-step
Issue-Step: task#23
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cancel-pending-step-behind-running-step
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|CancelSteps|2xx->2xx|$.CancelStepsInfoList[*].Reason
Issue-Key: elasticmapreduce|CancelSteps|2xx->2xx|$.CancelStepsInfoList[*].Status
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: ca7f5f42b9e687e13df716f4c9a17f2324d6d341

# EMR CancelSteps reports SUBMITTED for a step that can no longer be cancelled

> _Note: this issue was identified against the code base at commit `ca7f5f42b9e687e13df716f4c9a17f2324d6d341`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSteps

## Description
Cause 1 of 1: CancelSteps accepts a cancellation request unconditionally instead of refusing it per-step when the step has already reached a terminal state.

AWS: CancelSteps is a per-step, partial-success operation. It returns HTTP 200 with a CancelStepsInfoList entry per requested StepId, and each entry carries its own verdict rather than a request-wide one. Smithy (com-amazonaws-emr-elasticmapreduce): CancelStepsInfo has members StepId, Status (target CancelStepsRequestStatus, enum values [SUBMITTED, FAILED], documented "The status of a CancelSteps Request. The value may be SUBMITTED or FAILED.") and Reason (documented "The reason for the failure if the CancelSteps request fails."). So when the named step is in a state from which a cancellation cannot be honoured — it has already finished — AWS sets that entry's Status to FAILED and populates Reason explaining why; Status is SUBMITTED only when the cancellation was actually queued. The exact wording of the refusal is recorded behavior only: the recording shows Reason = "Cannot cancel the step. It is already COMPLETED." Of that message, "Cannot cancel the step. It is already " and the terminating "." are fixed text, and the single variable part is the step's current state as held in the emulator's own state (here COMPLETED); the StepId in the same entry is likewise echoed from the request, not a literal. The HTTP status for this case is 200 — the refusal is carried in the body, not in an error.

Emulator: for the same request against a step the emulator itself already holds in a finished state, it answers HTTP 200 (status matches) but fills the entry as Status = "SUBMITTED" and omits Reason entirely (null). Replay reports, for CancelSteps at cancel-pending-step-behind-running-step#task#23: "$.CancelStepsInfoList[0].Reason: missing (expected 'Cannot cancel the step. It is already COMPLETED.', got None)" and "$.CancelStepsInfoList[0].Status: value_mismatch (expected 'FAILED', got 'SUBMITTED')". The emulator is therefore not consulting the step's state at all before answering: it reports every requested StepId as successfully submitted for cancellation, which is the same answer it would give for a genuinely pending or running step.

Why: a client cannot distinguish a cancellation that was accepted from one that was rejected, which is the entire purpose of the per-step status. Tooling that submits a cancel and then branches on Status — waiting for the step to move to CANCELLED, retrying, or surfacing the Reason to an operator — takes the success branch and then waits forever on a step that was never going to transition, or silently reports a completed step as cancelled. Because Reason is absent rather than merely differently worded, a client that logs or displays the failure reason has nothing to show, and reconciliation logic that treats a FAILED+Reason pair as "already terminal, nothing to do" never fires.

Fix: belongs in the CancelSteps handler in the EMR service, specifically the per-step branch that builds each CancelStepsInfo entry. It must read the requested step's current state out of the emulator's EMR step state and, for any step already in a terminal state, emit Status = FAILED with Reason set from the fixed template above interpolating that step's actual state, reserving Status = SUBMITTED for steps still in a cancellable (pending/running) state; the list must stay one entry per requested StepId and the response must stay HTTP 200.

No open issue covers this: the EMR issues currently open concern refusal message wording and exception types for malformed identifiers (20261217T001156Z-elasticmapreduce-emr-cluster-id-refusals-reword-aws-s-message.md, 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md, 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md), DescribeCluster field fidelity (20261209T115042Z-...), session ServerUrl (20261214T224659Z-...), and the release/security-configuration catalogs (20261217T001156Z-... , 20261218T135838Z-...). None of them touches CancelSteps or step-state-dependent cancellation outcomes.

## Evidence
Fixture cancel-pending-step-behind-running-step, step task#23, operation CancelSteps, service elasticmapreduce. Verdict: mismatch. Expected status 200, actual status 200 (status itself agrees).

Diverging body members, verbatim from replay:
  $.CancelStepsInfoList[0].Reason: missing (expected 'Cannot cancel the step. It is already COMPLETED.', got None)
  $.CancelStepsInfoList[0].Status: value_mismatch (expected 'FAILED', got 'SUBMITTED')

Expected (AWS): CancelStepsInfoList[0].Status = FAILED, CancelStepsInfoList[0].Reason = "Cannot cancel the step. It is already <STATE>." where the fixed text is "Cannot cancel the step. It is already " + "." and <STATE> is the step's current state from the emulator's state (COMPLETED in this recording).
Actual (emulator): CancelStepsInfoList[0].Status = SUBMITTED, Reason absent (null).

Model grounding (smithy_query, services/service-com-amazonaws-emr-elasticmapreduce/smithy-model/com-amazonaws-emr-elasticmapreduce.json):
  CancelSteps output -> CancelStepsInfoList; errors InternalServerError (500), InvalidRequestException (400).
  CancelStepsInfo members: StepId, Status -> CancelStepsRequestStatus, Reason -> String ("The reason for the failure if the CancelSteps request fails.").
  CancelStepsRequestStatus enum values: ["SUBMITTED", "FAILED"].
The FAILED value is modelled and reachable only through this state check, so an emulator that never emits it never exercises half the enum.

Affected steps in this cluster (affected_count 1): cancel-pending-step-behind-running-step#task#23.
Divergence key: service=elasticmapreduce|CancelSteps|status=200->200|keys=$.CancelStepsInfoList[0].Reason,$.CancelStepsInfoList[0].Status

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 wire corpus against the emulator built from this checkout.
2. Drive fixture cancel-pending-step-behind-running-step to step task#23. The fixture first creates a cluster and submits steps, lets a step reach a terminal (completed) state, and then calls CancelSteps naming that already-finished step's StepId together with the cluster's ClusterId.
3. Observe the CancelSteps response: HTTP 200 with CancelStepsInfoList[0] = {StepId: <the requested step>, Status: "SUBMITTED"} and no Reason member.
4. AWS answers HTTP 200 with CancelStepsInfoList[0].Status = "FAILED" and CancelStepsInfoList[0].Reason = "Cannot cancel the step. It is already COMPLETED." (fixed text with the step's current state interpolated).
5. Equivalently, call CancelSteps on any step the emulator already holds in a terminal state and note that the entry's Status is SUBMITTED and Reason is absent regardless of the step's state, i.e. the same answer a genuinely pending step would get.
