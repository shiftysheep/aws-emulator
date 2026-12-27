Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 970936186917e9b8172a67ed4625bbb34687d6df

# The handler header declares "A REPORT, not a write … writes nothing" while the body writes export objects, takes them off the job and can mark it Failed

_Filed: 2026-12-27T01:22:18Z_
_Operation: DescribeRecommendationExportJobs | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `970936186917e9b8172a67ed4625bbb34687d6df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`describe_recommendation_export_jobs.rs` states, as its module header and therefore as the rule for the handler under it, that the operation writes nothing at all. The body contradicts that in two ways:

1. Before it even locks this service's store, it calls `crate::state::export::write_due_exports(&*self.engine, now)`. That function takes the pending export objects OUT of this service's own store (`state.lock().export_jobs.take_due_exports(now)`), writes two objects into the S3 store, and — when the destination refuses them — writes a failure back into this service's store (`guard.export_jobs.fail(&job_id, reason)`), which turns the job's reported status into `Failed` and gives it a `failureReason`. Every one of those is state a later caller observes (an S3 `GetObject` of the export file, and this very operation's own `jobStatus`/`failureReason` for the job).
2. The write happens BEFORE the enrollment gate at line 281, so even a request this operation refuses with `OptInRequiredException` has already written the objects and, on a removed bucket, already failed the job — while the crate's sibling preference handlers state the opposite rule for themselves ("Every refusal is decided BEFORE the store is touched, so a refused request never half-deletes").

The handler's own inline comment concedes the write ("has its export objects written now"), so the file states both that it writes and that it writes nothing. Nine of this crate's other reader handlers make the same "writes nothing" claim and none of them writes, so this header is the one that is false; a reader of this file cannot tell which of its two statements is the rule.

## Evidence

The claim — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/describe_recommendation_export_jobs.rs:6-9:
```
//! A REPORT, not a write: the jobs an `Export*Recommendations` call created are read out
//! of [`crate::state`], and a job's `JobStatus` is DERIVED from the instant it was created
//! rather than stored, so reporting the status the clock has made due writes nothing
//! ([`crate::state::ExportJob::status_at`]).
```

The body under it — same file, :274-278:
```
        // A job the clock has made `Complete` since the last call has its export objects
        // written now: the write is a change the clock had already made due at `now`, owed
        // whether or not anybody read the job, so performing it here reports the job and its
        // destination in the one state. Nothing else about a job is written by this read.
        crate::state::export::write_due_exports(&*self.engine, now);
```

What that call writes — src/state/export.rs:3349-3379:
```
pub fn write_due_exports<Eng: Send + Sync + 'static>(engine: &Eng, now: f64) {
...
    let due: Vec<DueExport> = state.lock().export_jobs.take_due_exports(now);
...
        let mut store = objects.lock();
        for export in due {
            if let Some(reason) = write_export_objects(&mut store, &export) {
                failures.push((export.job_id, reason));
            }
        }
...
        let mut guard = state.lock();
        for (job_id, reason) in failures {
            guard.export_jobs.fail(&job_id, reason);
        }
```
and its own doc, src/state/export.rs:3345-3347: "A destination that will not take an object (the bucket has been removed since the export was created, say) FAILS the job: \"The reason for an export job failure\" is what `failureReason` reports, and the job's status is then `Failed` rather than `Complete`."

The write precedes the gate that refuses the request — src/ops/describe_recommendation_export_jobs.rs:280-292:
```
        let guard = state.lock();
        if !guard.enrollment.is_opted_in() {
            return Err(
                DescribeRecommendationExportJobsErrorModeled::OptInRequiredException(
```
against the rule a sibling handler states for a refusal — src/ops/delete_recommendation_preferences.rs:178-180: "Every refusal is decided BEFORE the store is touched, so a refused request never half-deletes: a bad scope or an unrecognised preference name leaves the record exactly as it was."

The nine sibling reader headers that make the same claim and keep it (grep `writes nothing` under src/ops): get_ebs_volume_recommendations.rs:11, get_lambda_function_recommendations.rs:11, get_auto_scaling_group_recommendations.rs:25, get_idle_recommendations.rs:11, get_enrollment_status.rs:5, get_ecs_service_recommendation_projected_metrics.rs:9, get_ec2_recommendation_projected_metrics.rs:8, get_ec2_instance_recommendations.rs:12, get_license_recommendations.rs:15, get_rds_database_recommendation_projected_metrics.rs:8 — none of these calls `write_due_exports` or any other writer.

Test coverage: tests/all/recommendation_export_objects.rs and tests/all/recommendation_export_jobs.rs exercise the export-object delivery through this reader; nothing in them asserts that the reader writes nothing, so correcting the header leaves every test unchanged.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/describe_recommendation_export_jobs.rs:6-9 — the handler declares "A REPORT, not a write … writes nothing".
2. Read :278 in the same file — the handler calls `crate::state::export::write_due_exports(&*self.engine, now)`.
3. Follow that to src/state/export.rs:3360 (`state.lock().export_jobs.take_due_exports(now)`), :3367-3372 (objects written into the S3 store) and :3375-3378 (`guard.export_jobs.fail(&job_id, reason)`).
4. Boot the emulator, opt the account in, create a bucket, call ExportEC2InstanceRecommendations, then delete the bucket, then call DescribeRecommendationExportJobs: the job comes back `Failed` with a `failureReason` this read wrote.
5. Note that :278 runs before the `is_opted_in()` gate at :281, so the same write happens on a request this operation answers 403 OptInRequiredException.
