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
Issue-Commit: 253f623370fa81cf665e710e3013cea267303606

# EMR CancelSteps reports SUBMITTED for steps in a terminal state instead of FAILED with a reason

> _Note: this issue was identified against the code base at commit `253f623370fa81cf665e710e3013cea267303606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSteps

## Description
Cause 1 of 1: CancelSteps accepts a cancellation request for a step that is no longer cancellable and reports it as accepted.

AWS: CancelSteps returns 200 with a CancelStepsInfoList entry per requested StepId. Smithy (service-com-amazonaws-emr-elasticmapreduce): CancelStepsInfo has members StepId, Status (enum CancelStepsRequestStatus, values SUBMITTED | FAILED — "The status of a CancelSteps Request. The value may be SUBMITTED or FAILED") and Reason ("The reason for the failure if the CancelSteps request fails"). AWS only submits a cancellation for a step that is still PENDING or RUNNING; for a step that has already reached a terminal state it returns a per-step FAILED entry carrying a Reason rather than rejecting the whole call. The recorded response shows that per-step refusal: Status 'FAILED' and Reason 'Cannot cancel the step. It is already COMPLETED.' The fixed text of that message is "Cannot cancel the step. It is already " + <state> + "."; the only variable part is <state>, the step's current StepState as held in the emulator's own cluster/step state (COMPLETED in this recording, but equally FAILED/CANCELLED/INTERRUPTED for a step in any other terminal state) — that value is not part of the requirement, the template is.

Emulator: for the same request the emulator returns 200 with CancelStepsInfoList[0].Status = 'SUBMITTED' and no Reason member at all ($.CancelStepsInfoList[0].Reason missing, expected 'Cannot cancel the step. It is already COMPLETED.'). It therefore never consults the step's current state before answering, and reports every requested StepId as successfully submitted for cancellation.

Why: a client that issues CancelSteps and inspects the returned per-step Status to decide whether the cancellation took effect is told the cancellation was submitted for a step that has already finished. It will wait for a CANCELLED/CANCEL_PENDING transition that never arrives, or report the step as cancelled to its user when the step in fact ran to completion. The Reason member, which is the only channel AWS provides for explaining a per-step refusal, is never populated, so the client cannot distinguish "not cancellable" from "cancellation in flight".

Fix: the CancelSteps handler (and the step-state lookup it should perform) in the EMR service crate — before emitting a CancelStepsInfo entry it must read the step's current StepState from cluster state and, when that state is terminal, emit Status=FAILED with the Reason sentence above instead of the unconditional SUBMITTED entry it emits today.

Note: no open EMR issue covers this operation. The nearest open issues are 20261209T115042Z-elasticmapreduce-emr-describecluster-omits-statechangereason-and-misreports-applications-visibility.md (DescribeCluster response fields) and 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md (400 refusal wording); neither touches CancelSteps or per-step cancellation status.

Traces: cancel-pending-step-behind-running-step#task#23.

## Evidence
Fixture cancel-pending-step-behind-running-step, step task#23, operation CancelSteps, verdict mismatch, expected status 200 / actual status 200.

Expected (recorded AWS response):
  $.CancelStepsInfoList[0].Status = "FAILED"
  $.CancelStepsInfoList[0].Reason = "Cannot cancel the step. It is already COMPLETED."

Actual (emulator):
  $.CancelStepsInfoList[0].Status = "SUBMITTED"
  $.CancelStepsInfoList[0].Reason = <member absent>

Replay detail verbatim: "$.CancelStepsInfoList[0].Reason: missing (expected 'Cannot cancel the step. It is already COMPLETED.', got None)\n$.CancelStepsInfoList[0].Status: value_mismatch (expected 'FAILED', got 'SUBMITTED')". Divergence key: service=elasticmapreduce|CancelSteps|status=200->200|keys=$.CancelStepsInfoList[0].Reason,$.CancelStepsInfoList[0].Status.

Model support: CancelStepsInfo.Status targets enum CancelStepsRequestStatus with values SUBMITTED, FAILED; CancelStepsInfo.Reason is documented as "The reason for the failure if the CancelSteps request fails" — so the FAILED+Reason pairing is the modelled per-step refusal path the emulator never takes.

## Steps to Reproduce
1. Replay fixture cancel-pending-step-behind-running-step against the emulator (the fixture runs a cluster, submits steps and lets one reach a terminal state).
2. At step task#23 the fixture calls CancelSteps with the ClusterId and the StepId of a step that has already reached a terminal state (COMPLETED in the recording).
3. Inspect the 200 response body: the emulator answers CancelStepsInfoList[0].Status = "SUBMITTED" with no Reason, where AWS answers Status = "FAILED" and Reason = "Cannot cancel the step. It is already COMPLETED."
