// SPDX-License-Identifier: CC0-1.0

//! How a stored IoT job is PROJECTED onto the `Job` shape this model declares: what its
//! targets have made of it, and which members a reader of one always reports.
//!
//! The job itself lives in the shared store ([`super::job_store`]); this module is the
//! only place that turns one into a `Job`, so every reader of a job here (`DescribeJob`,
//! and whatever else projects the same record) reports one value for one record.

use super::*;

/// A configuration structure as every reader of this service's JOBS and JOB TEMPLATES
/// reports one: the configuration the record holds, or the EMPTY structure for a record
/// that holds none.
///
/// AWS IoT materialises the configuration of every job and job template it keeps, so a
/// reader reports the structure whether or not anything configured it and a structure
/// with no members in it is how "nothing is configured" is reported. This is the one
/// implementation of that rule, so a reader of a job and a reader of a job template
/// cannot differ about it.
///
/// It applies to a structure every one of whose members is optional. One the model gives
/// a `@required` member (`AbortConfig$criteriaList`,
/// `JobExecutionsRetryConfig$criteriaList`, both `length 1..`) has no empty form at all,
/// so it is reported only from a record that holds one and does NOT come through here.
pub fn reported_configuration<Configuration: Default>(
    stored: Option<Configuration>,
) -> Option<Configuration> {
    Some(stored.unwrap_or_default())
}

/// What a job's TARGETS have made of it: the `JobStatus` it reports, when it was
/// completed, and the per-status counts `jobProcessDetails` carries.
///
/// It is COUNTED from the executions in the shared store rather than stored a second
/// time on the job, so what a reader of the job says and what a reader of one device's
/// execution says cannot disagree.
#[derive(Debug, Clone)]
pub struct JobProgress {
    /// The `JobStatus` to report.
    pub status: String,
    /// When the job was completed, in epoch seconds — only for a job that IS
    /// completed, since `Job$completedAt` is "the time … when the job was completed".
    pub completed_at: Option<i64>,
    /// `Job$jobProcessDetails`.
    pub details: JobProcessDetails,
    /// `Job$isConcurrent` — "Indicates whether a job is concurrent. Will be true when a
    /// job is rolling out new job executions or canceling previously created executions,
    /// otherwise false": the job whose rollout is not finished with, which is every job
    /// that has not COMPLETED.
    pub is_concurrent: bool,
}

/// `jobProcessDetails` before a single execution has been counted into it: every
/// per-status counter at ZERO.
///
/// Each member of `JobProcessDetails` other than `processingTargets` is "the number of
/// things" in one `JobExecutionStatus`, so a job whose executions include none in that
/// status has a count of that many — zero — rather than an unknown, including the status of a
/// job whose rollout has handed out no execution yet
/// ([`ROLLOUT_ACCOUNTING_SPAN_SECONDS`]). `processingTargets` is
/// "the target devices to which the job execution is being rolled out. This value will be
/// null after the job execution has finished rolling out to all the target devices", and the
/// real service reports a job whose rollout it has not accounted for with zero counters and no
/// processing target at all, so the member is reported for no job here either.
fn counted_from_no_executions() -> JobProcessDetails {
    JobProcessDetails {
        processing_targets: None,
        number_of_canceled_things: Some(0),
        number_of_succeeded_things: Some(0),
        number_of_failed_things: Some(0),
        number_of_rejected_things: Some(0),
        number_of_queued_things: Some(0),
        number_of_in_progress_things: Some(0),
        number_of_removed_things: Some(0),
        number_of_timed_out_things: Some(0),
    }
}

/// How long after the call that queued an execution of a job the ROLLOUT that hands it to
/// its device is accounted for in the job's process details.
///
/// `JobProcessDetails$processingTargets` is "the target devices to which the job execution is
/// being rolled out", so a job's rollout is a process with a duration rather than something a
/// create finishes: the counters report the executions the rollout has ACCOUNTED FOR, and a
/// job read before its targets' rollout is accounted reports zero in every one of them. The
/// span is the one this emulator gives any transition the clock owes; it is never zero, so a
/// caller reading a job straight after creating it sees the rollout still unaccounted, exactly
/// as a reader of the real service does.
pub const ROLLOUT_ACCOUNTING_SPAN_SECONDS: i64 = 3;

/// What ONE job's executions amount to, counted record by record.
///
/// It is the counting half of [`job_progress`], kept apart from the job's own record so
/// that the executions of EVERY job can be counted in ONE pass over the store
/// ([`tally_job_executions`]) instead of walking the whole store once per job: a reader of
/// one job and a reader of every job count the same way, and neither costs more than one
/// pass.
#[derive(Debug, Clone)]
pub struct JobExecutionTally {
    /// `Job$jobProcessDetails`: one counter per `JobExecutionStatus`.
    details: JobProcessDetails,
    /// How many executions were counted at all.
    total: usize,
    /// How many of them are still pending.
    pending: usize,
    /// When the last execution that is NOT pending was last written.
    finished_at: Option<i64>,
}

impl Default for JobExecutionTally {
    /// A tally before a single execution has been counted into it: every per-status
    /// counter at ZERO ([`counted_from_no_executions`]), which is what a job whose
    /// executions include none in a status reports for it.
    fn default() -> Self {
        Self {
            details: counted_from_no_executions(),
            total: 0,
            pending: 0,
            finished_at: None,
        }
    }
}

impl JobExecutionTally {
    /// Count one execution of the job into the tally, as of `now`.
    pub fn count(&mut self, record: &JobExecutionRecord, now: i64) {
        self.total += 1;
        if record.is_pending() {
            self.pending += 1;
        } else {
            self.finished_at = Some(
                self.finished_at
                    .unwrap_or(record.last_updated_at)
                    .max(record.last_updated_at),
            );
        }
        // The per-status counters are the ROLLOUT's accounting of the things the job has
        // been handed to ([`ROLLOUT_ACCOUNTING_SPAN_SECONDS`]), so an execution whose
        // rollout is not accounted yet counts towards none of them — while the totals above,
        // which decide whether any target still has work of this job to do, are the
        // executions that EXIST.
        if record.queued_at.saturating_add(ROLLOUT_ACCOUNTING_SPAN_SECONDS) > now {
            return;
        }
        // The modelled `JobExecutionStatus` values
        // (`super::types::JOB_EXECUTION_STATUS_VALUES`), each counted into the member
        // `JobProcessDetails` declares for it.
        let bucket = match record.status.as_str() {
            "QUEUED" => &mut self.details.number_of_queued_things,
            "IN_PROGRESS" => &mut self.details.number_of_in_progress_things,
            "SUCCEEDED" => &mut self.details.number_of_succeeded_things,
            "FAILED" => &mut self.details.number_of_failed_things,
            "REJECTED" => &mut self.details.number_of_rejected_things,
            "TIMED_OUT" => &mut self.details.number_of_timed_out_things,
            "CANCELED" => &mut self.details.number_of_canceled_things,
            "REMOVED" => &mut self.details.number_of_removed_things,
            // A status outside the enum counts towards no bucket rather than towards
            // the wrong one.
            _ => return,
        };
        *bucket = Some(bucket.unwrap_or(0).saturating_add(1));
    }
}

/// Every job's tally, counted in ONE pass over the shared execution store, keyed by the
/// `jobId` each execution was queued under.
///
/// What a reader of MANY jobs counts with: asking [`job_progress`] per job would walk the
/// whole store once per job, so the cost of such a listing would be the product of the two
/// stores rather than their sum.
pub fn tally_job_executions(
    executions: &JobExecutionStore,
    now: i64,
) -> BTreeMap<String, JobExecutionTally> {
    let mut tallies: BTreeMap<String, JobExecutionTally> = BTreeMap::new();
    for record in executions.executions() {
        tallies
            .entry(record.job_id.clone())
            .or_default()
            .count(record, now);
    }
    tallies
}

/// How far a job's targets have got with it, from the executions the shared store
/// holds.
///
/// The job's own `status` decides while it is TERMINAL — a cancelled job rolls out to
/// nothing further, whatever its executions say. Otherwise a SNAPSHOT job that has
/// executions and no PENDING one is `COMPLETED`: `Job$targetSelection` documents such a
/// job as one that "will be complete after all those things specified as targets have
/// completed the job". A `CONTINUOUS` job "will continue to run", and a job whose
/// creator named no selection documents neither, so both keep the status their creator
/// recorded.
///
/// `processingTargets` is "the target devices to which the job execution is being
/// rolled out. This value will be null after the job execution has finished rolling out
/// to all the target devices" — reported for no job here, as
/// [`counted_from_no_executions`] states, while the per-status counters report the
/// rollout the executions' own accounting span has made due
/// ([`ROLLOUT_ACCOUNTING_SPAN_SECONDS`]).
pub fn job_progress(job: &RegisteredJob, executions: &JobExecutionStore, now: i64) -> JobProgress {
    let mut tally = JobExecutionTally::default();
    for record in executions.executions_of_job(&job.job_id) {
        tally.count(record, now);
    }
    job_progress_from_tally(job, &tally)
}

/// [`job_progress`] for a job whose executions are ALREADY counted
/// ([`tally_job_executions`]) — the one place the rules above are applied, so a reader of
/// one job and a reader of every job report one status for one record.
pub fn job_progress_from_tally(job: &RegisteredJob, tally: &JobExecutionTally) -> JobProgress {
    let completed =
        !job.is_terminal() && job.is_snapshot() && tally.total > 0 && tally.pending == 0;
    let status = if completed {
        iot_jobs::JOB_STATUS_COMPLETED.to_string()
    } else {
        job.status.clone()
    };
    // `Job$isConcurrent`: "Indicates whether a job is concurrent. Will be true when a job
    // is rolling out new job executions or canceling previously created executions,
    // otherwise false." A job is in that set until it is finished with: it is reported
    // `COMPLETED` only once "all those things specified as targets have completed the job"
    // (`Job$targetSelection`), and until then it still has executions to roll out or to
    // cancel. A `CONTINUOUS` job never reaches that point — it "will continue to run" and
    // "may also be run on a thing when a change is detected in a target" — so new
    // executions are always still to come, whatever its own status says.
    let is_concurrent = status != iot_jobs::JOB_STATUS_COMPLETED;
    JobProgress {
        status,
        // The job was completed when its last execution finished.
        completed_at: completed.then_some(tally.finished_at).flatten(),
        details: tally.details.clone(),
        is_concurrent,
    }
}

/// A stored job as the modeled `Job` this plane reports.
///
/// The shared store holds the job; this is the only place that projects it onto the
/// shapes THIS model declares, so every reader of a job here reports one value for one
/// record — whichever service minted it.
///
/// The members a job CARRIES come from the record, and the members its rollout has
/// REACHED from the executions ([`job_progress`], counted as of `now`).
///
/// The CONFIGURATION STRUCTURES a job is deployed under — `presignedUrlConfig`,
/// `jobExecutionsRolloutConfig`, `schedulingConfig` and `timeoutConfig` — are every one
/// of them reported, carrying the values the record holds and NO member where it holds
/// none ([`reported_configuration`]). `abortConfig` and `jobExecutionsRetryConfig` are
/// the two whose own `criteriaList` the model makes `@required`, so there is no empty
/// form of either and each is reported only from a record that holds criteria — which is
/// a job whose create or update named them ([`super::job_failure_criteria`]).
/// `jobTemplateArn` and `namespaceId` are
/// single values no creator persists, and `scheduledJobRollouts` is "the next seven
/// maintenance window occurrences" of a schedule no record carries, so those are left
/// out rather than reported empty. `destinationPackageVersions` IS persisted by the
/// create that named it, so it is reported from the record — and only from a record that
/// holds one: a job that names no package version reports no list rather than an empty
/// one.
///
/// `forceCanceled` is "true if the job was canceled with the optional force parameter
/// set to true", and `reasonCode` / `comment` are what the call that moved the job's own
/// lifecycle stated about it, so all three come from the stored record and are reported
/// only once something cancelled the job — a job nobody cancelled carries none of them.
pub fn to_job(job: &RegisteredJob, executions: &JobExecutionStore, now: i64) -> Job {
    let progress = job_progress(job, executions, now);
    Job {
        job_arn: Some(job.job_arn.clone()),
        job_id: Some(job.job_id.clone()),
        target_selection: job.target_selection.clone(),
        status: Some(progress.status),
        force_canceled: job.force_canceled,
        reason_code: job.reason_code.clone(),
        comment: job.comment.clone(),
        // `JobTargets` is modelled `len 1..`, so a job with no stored target reports
        // no list rather than an empty one.
        targets: (!job.targets.is_empty()).then(|| job.targets.clone()),
        description: job.description.clone(),
        // The configuration structures, reported for every job: nothing persists a job's
        // pre-signed URL, rollout or scheduling configuration here (`CreateJob` documents
        // why), so those three carry no member at all.
        presigned_url_config: reported_configuration(None),
        job_executions_rollout_config: reported_configuration(None),
        abort_config: super::reported_abort_config(&job.abort_criteria),
        created_at: Some(::aws_smithy_types::DateTime::from_secs(job.created_at)),
        last_updated_at: Some(::aws_smithy_types::DateTime::from_secs(job.last_updated_at)),
        completed_at: progress
            .completed_at
            .map(::aws_smithy_types::DateTime::from_secs),
        job_process_details: Some(progress.details),
        timeout_config: reported_configuration(Some(TimeoutConfig {
            in_progress_timeout_in_minutes: job.in_progress_timeout_minutes,
        })),
        namespace_id: None,
        job_template_arn: None,
        job_executions_retry_config: super::reported_retry_config(&job.retry_criteria),
        document_parameters: (!job.document_parameters.is_empty()).then(|| {
            job.document_parameters
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        }),
        is_concurrent: Some(progress.is_concurrent),
        scheduling_config: reported_configuration(None),
        scheduled_job_rollouts: None,
        destination_package_versions: (!job.destination_package_versions.is_empty())
            .then(|| job.destination_package_versions.clone()),
    }
}
