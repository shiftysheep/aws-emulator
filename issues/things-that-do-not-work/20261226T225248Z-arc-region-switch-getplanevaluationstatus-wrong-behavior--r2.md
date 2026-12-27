Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 7a3b4a38b8ac91b45dfc5202fd052f3ae2308c58

# lastEvaluationTime reports when the plan was last written, not when Region switch ran the evaluation

_Filed: 2026-12-26T22:52:48Z_
_Operation: GetPlanEvaluationStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7a3b4a38b8ac91b45dfc5202fd052f3ae2308c58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetPlanEvaluationStatus` runs a fresh evaluation on every call: the handler resolves the plan's `executionRole` against the LIVE IAM store, derives the whole warning set from the stored record, and computes `evaluationState` from it — all at request time. It then reports `lastEvaluationTime` as the plan record's `updatedAt`, i.e. the instant the plan configuration was last written, never the instant the evaluation it just ran was performed.

The model states that member's behaviour directly: it is "The time of the last time that Region switch ran an evaluation of the plan." Because the evaluation is re-run per call and its inputs include state OUTSIDE the plan record (the IAM role), the response can contradict itself: delete the plan's execution role and the very next `GetPlanEvaluationStatus` flips `evaluationState` from `passed` to `actionRequired` and returns a new `executionRole` warning, yet `lastEvaluationTime` still names an instant that predates the role deletion — so the response claims the last evaluation ran before the fact it is reporting became true. A plan that is never written again never moves `lastEvaluationTime` at all, however many evaluations are run against it.

The crate's own sibling reporting call takes the opposite (and correct) reading of the same kind of member: `ListServiceQuotaWarnings` stamps every warning's `lastCheckedAt` with `reported_instant(now)` because "The checks are what this read performs".

## Evidence

Smithy, quoted from the handler's own modeled-contract block — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/get_plan_evaluation_status.rs:84-85:
```
//! * `lastEvaluationTime` (Timestamp) — The time of the last time that Region switch ran an
//!   evaluation of the plan.
```
(same sentence from `smithy_query(query="doc", shape="GetPlanEvaluationStatusResponse", member="lastEvaluationTime")`: "The time of the last time that Region switch ran an evaluation of the plan.")

The evaluation is run on THIS call — get_plan_evaluation_status.rs:237-246:
```
        let execution_role_refusal = crate::state::execution_role::execution_role_refusal(
            &*self.engine,
            &record.plan.execution_role,
        );
...
        let warnings = record.evaluation_warnings(execution_role_refusal);
        let evaluation_state = crate::state::evaluation_state(&warnings);
```
and state.rs:950-953 confirms it is recomputed every time: "The warnings are derived from the stored plan on every read, so they are a function of the record".

What is reported instead — get_plan_evaluation_status.rs:261-265:
```
            // The evaluation is of the configuration as stored, so the version evaluated
            // is the plan's current version, and the instant that version was written is
            // when the configuration this evaluation reports on last changed.
            last_evaluated_version: Some(record.version()),
            last_evaluation_time: record.plan.updated_at,
```

The sibling read that does stamp the instant the check ran — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/list_service_quota_warnings.rs:216-218:
```
        // The checks are what this read performs, so the instant they ran is what every
        // warning reports as the time the quota was last checked.
        let checked_at = crate::state::reported_instant(now);
```

Test coverage: the current behaviour is pinned by services/service-com-amazonaws-arcregionswitch-arcregionswitch/tests/all/plan_evaluation_status.rs:564-569, whose stated reason is "expected the instant the evaluated version was written {updated_at}" — the reason the Smithy sentence above contradicts. services/service-com-amazonaws-arcregionswitch-arcregionswitch/tests/all/reported_timestamp_resolution.rs:48 only pins the member's resolution, not its source.

## Steps to Reproduce

1. CreatePlan with an `executionRole` ARN of this account for which the IAM store holds a role, and `serviceQuotaChecksEnabled` left off — note the returned `plan.updatedAt`.
2. Call GetPlanEvaluationStatus for the plan: `evaluationState` is `passed` and `lastEvaluationTime` equals `plan.updatedAt`.
3. Through IAM, delete the role the plan's `executionRole` names. Do not touch the plan.
4. Call GetPlanEvaluationStatus again: `evaluationState` is now `actionRequired` and `warnings` carries the execution-role warning — proof that an evaluation ran at this instant.
5. Observe `lastEvaluationTime`: still the original `plan.updatedAt`, an instant before the role was deleted, although the model says it is "the time of the last time that Region switch ran an evaluation of the plan".
