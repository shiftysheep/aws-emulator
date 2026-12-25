Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: cb8b595b03f95d7fec3c2e826e353a61494866d7

# A repeat UpdateEnrollmentStatus that re-states the status already held rewinds the analysis clock and hides every already-visible recommendation

_Filed: 2026-12-20T07:08:23Z_
_Operation: UpdateEnrollmentStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cb8b595b03f95d7fec3c2e826e353a61494866d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateEnrollmentStatus` writes `last_updated_timestamp = now` unconditionally, with no comparison against the status the record already holds. That one field is the ONLY input to the crate's derived analysis clock: `Enrollment::analysis_due()` and `Enrollment::last_analysis_refresh()` are both computed from it. So an idempotent re-opt-in — `UpdateEnrollmentStatus{status: "Active"}` sent to an account that is already `Active`, which the model permits and which clients send routinely to make opt-in idempotent — silently destroys observable state:

* `analysis_visible()` flips back to false for a whole `ANALYSIS_DELAY`, so EVERY recommendation reader of this service (`GetEC2InstanceRecommendations`, `GetEBSVolumeRecommendations`, `GetAutoScalingGroupRecommendations`, `GetRDSDatabaseRecommendations`, `GetLambdaFunctionRecommendations`, `GetLicenseRecommendations`, `GetIdleRecommendations`, `GetECSServiceRecommendations`, `GetRecommendationSummaries`) goes from reporting the account's analysis to reporting the empty list, and an export created in that window writes a file holding the header row alone.
* `lastRefreshTimestamp` on every recommendation, and the `LastRefreshTimestamp` column of every export file, jumps forward by the elapsed time even though nothing was re-analysed.

No refusal, no change of status, and no re-analysis took place: the call changed nothing a client asked to change, yet the analysis the account could read a moment earlier is gone. The status itself is also unchanged, so this is pure loss of already-observable state on input the model allows.

## Evidence

The unconditional write, `src/ops/update_enrollment_status.rs:238-243`:
```
        let now = crate::state::now_secs();
        let enrollment = &mut guard.enrollment;
        enrollment.status = input.status.clone();
        enrollment.status_reason = Some(crate::state::enrollment_status_reason(&input.status));
        enrollment.last_updated_timestamp = Some(::aws_smithy_types::DateTime::from_secs_f64(now));
```
Nothing above it compares `input.status` with `enrollment.status`; the only guards are the Pending/Failed refusal (lines 198-211) and the `includeMemberAccounts` role refusal (lines 225-236).

That field is the whole analysis clock, `src/state.rs:376-381`:
```
    pub fn analysis_due(&self) -> bool {
        let now = now_secs();
        self.last_updated_timestamp
            .as_ref()
            .is_some_and(|written| now - written.as_secs_f64() >= ANALYSIS_DELAY.as_secs_f64())
    }
```
and `src/state.rs:405-410`:
```
    pub fn last_analysis_refresh(&self) -> Option<DateTime> {
        let written = self.last_updated_timestamp.as_ref()?.as_secs_f64();
        Some(DateTime::from_secs_f64(
            written + ANALYSIS_DELAY.as_secs_f64(),
        ))
    }
```

The crate states the invariant this breaks itself, `src/state.rs:392-394` and `:400-404`:
```
    pub fn analysis_visible(&self) -> bool {
        self.is_opted_in() && self.analysis_due()
    }
```
```
    /// This is the instant every recommendation reader of this service reports as its
    /// `lastRefreshTimestamp` and every export file states in its `LastRefreshTimestamp`
    /// column. Derived from the store rather than read off the clock, so every read of one
    /// analysis reports the same instant
```
Two reads separated only by a no-op `UpdateEnrollmentStatus(Active)` report different instants for an analysis that was never regenerated.

The Smithy member the rewritten field is reported through says it records a status CHANGE — `GetEnrollmentStatusResponse$lastUpdatedTimestamp`: "The Unix epoch timestamp, in seconds, of when the account enrollment status was last updated." A call that stores the status the record already holds has not updated the status.

Test coverage: no test in `tests/all/` calls `UpdateEnrollmentStatus` twice with the same status — the suite instead backdates the field to sidestep the delay (`tests/all/harness.rs:1427-1438`, `make_analysis_due`), so the repeat-call path is unpinned.

## Steps to Reproduce

1. Call UpdateEnrollmentStatus with status=Active, includeMemberAccounts=false.
2. Wait past ANALYSIS_DELAY (src/state.rs:1612) and call GetEC2InstanceRecommendations (or GetRecommendationSummaries): the account's analysis is reported, with a lastRefreshTimestamp of T0+ANALYSIS_DELAY.
3. Call UpdateEnrollmentStatus again with the SAME status=Active. It answers 200 and the stored status is unchanged.
4. Immediately call GetEC2InstanceRecommendations again: instanceRecommendations is now the EMPTY list, because src/ops/update_enrollment_status.rs:242 reset last_updated_timestamp and src/state.rs:376-381 now reports analysis_due() == false.
5. Wait past ANALYSIS_DELAY again and re-read: the same recommendations reappear, but every lastRefreshTimestamp has moved forward although no analysis was regenerated.
