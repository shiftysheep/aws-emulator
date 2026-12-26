Issue-Source: trace-sweep-divergence
Issue-Trace: compute-optimizer-enrollment-status-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: compute-optimizer-enrollment-status-lifecycle
Issue-Shape-Id: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Key: compute-optimizer|GetEnrollmentStatus|2xx->2xx|$.lastUpdatedTimestamp
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Trace-Services: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 4d9f5264bcb5ff5fd5bec430905f0462421a645b

# GetEnrollmentStatus omits lastUpdatedTimestamp after an enrollment write that re-states the status already held

> _Note: this issue was identified against the code base at commit `4d9f5264bcb5ff5fd5bec430905f0462421a645b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnrollmentStatus

## Description
Cause 1 of 1: GetEnrollmentStatus returns a 200 body with no `lastUpdatedTimestamp` member at the point in the enrollment lifecycle where the recording has one.

AWS: `GetEnrollmentStatusResponse$lastUpdatedTimestamp` is documented as "The Unix epoch timestamp, in seconds, of when the account enrollment status was last updated" (Smithy: GetEnrollmentStatus -> GetEnrollmentStatusResponse.lastUpdatedTimestamp, target LastUpdatedTimestamp, type timestamp; no constraint or condition is attached to it, and the doc does not qualify it by the status VALUE having changed). `UpdateEnrollmentStatus` is the only write to the record (Smithy: UpdateEnrollmentStatusRequest.status required, one of Active | Inactive for a client; "The Pending and Failed options cannot be used to update the enrollment status of an account"). Recorded behavior: in this lifecycle fixture the read that follows the account's enrollment writes returns HTTP 200 WITH `lastUpdatedTimestamp` populated; a timestamp value itself is per-run and is not asserted (the recording marks it `<shaped-not-asserted>`), so the requirement is the member's PRESENCE and its type, not any particular instant. Hypothesis: AWS treats every accepted UpdateEnrollmentStatus call as an update of the enrollment record — including the idempotent call that re-states the status the record already holds — so the member is populated from the write, not from a value comparison.

Emulator: the read answers HTTP 200 but the member is absent (replay detail: `$.lastUpdatedTimestamp: missing (expected '<shaped-not-asserted>', got None)`; expected_status 200, actual_status 200). The crate stores `Enrollment.last_updated_timestamp: Option<DateTime>` initialised to `None` and stamps it ONLY when the written status differs from the one held: the shared write rule computes `let changed = held.as_str() != status;` and then `if changed { *last_updated = Some(...) }`, so an enrollment write that re-states the held status (and the default `Inactive` record that was never changed) leaves it `None`, and the handler serialises that `None` as an absent member. Every other GetEnrollmentStatus step in the corpus passes, so the omission is confined to this no-status-change path rather than to the member in general.

Why: a client that reads `lastUpdatedTimestamp` to learn when its enrollment was last written — for example to decide whether Compute Optimizer's analysis window has elapsed, or to show "enrolled since" — sees the member simply missing and cannot distinguish "never enrolled" from "enrolled, then re-confirmed". Worse, the same stored field feeds the crate's derived analysis clock (analysis_due / last_analysis_refresh / analysis_visible), so an account whose enrollment write did not change the status value is also reported as having no analysis and no `lastRefreshTimestamp` anywhere in the service, where AWS would report both.

Fix: the enrollment state's shared status-recording rule (the `changed`-gated stamp of `last_updated_timestamp`) and, with it, the UpdateEnrollmentStatus write path that calls it — the timestamp must be recorded for every accepted enrollment write, not only for one that changes the status value; GetEnrollmentStatus's own handler then needs no change, since it reports whatever the record holds.

Traces: compute-optimizer-enrollment-status-lifecycle#task#3 (GetEnrollmentStatus, verdict mismatch, divergence_key `service=compute-optimizer|GetEnrollmentStatus|status=200->200|keys=$.lastUpdatedTimestamp`). Code: services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:459-473 (`record_status_into`, the `if changed` gate) and :343 (`last_updated_timestamp`); services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_enrollment_status.rs:187 and :216; services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/update_enrollment_status.rs:239-251. No open issue covers this: the existing compute-optimizer issues concern enrollment-config opt-in timing in the automation service, automation-rule revisions, pagination tokens, preference validation, lock discipline and projected metrics — none of them names GetEnrollmentStatus's lastUpdatedTimestamp or carries this fixture's replay key.

## Evidence
Replay cluster (verdict: mismatch), fixture `compute-optimizer-enrollment-status-lifecycle`, step `task#3`, operation GetEnrollmentStatus, service compute-optimizer.

Expected (recorded AWS): HTTP 200 with `lastUpdatedTimestamp` present (timestamp; exact instant per-run, recorded as `<shaped-not-asserted>`).
Actual (emulator): HTTP 200, `lastUpdatedTimestamp` absent — detail: `$.lastUpdatedTimestamp: missing (expected '<shaped-not-asserted>', got None)`.
No error code or error message is involved: both sides answer 200, the divergence is the absent output member.
affected_count 1; affected: compute-optimizer-enrollment-status-lifecycle#task#3.
Source in the emulator: `record_status_into` stamps `last_updated` only `if changed` (held status != written status), so an enrollment write that re-states the held status leaves the stored timestamp `None` and the serializer drops the member.

## Steps to Reproduce
1. Replay the wire fixture `compute-optimizer-enrollment-status-lifecycle` against the emulator and stop at step `task#3`.
2. Equivalently, by hand against the emulator's compute-optimizer endpoint: call UpdateEnrollmentStatus so the account's enrollment record is written, then call UpdateEnrollmentStatus again with the SAME status value (the idempotent re-statement the model admits), then call GetEnrollmentStatus.
3. Observe the 200 response body: `status`, `statusReason`, `memberAccountsEnrolled` and `numberOfMemberAccountsOptedIn` are present, but `lastUpdatedTimestamp` is absent. AWS's recording for the same step carries a `lastUpdatedTimestamp` timestamp.
4. Re-replay fixture `compute-optimizer-enrollment-status-lifecycle` step `task#3` to confirm the fix.
