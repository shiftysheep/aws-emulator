// SPDX-License-Identifier: CC0-1.0

//! How a stored IoT job is PROJECTED onto the `Job` shape this model declares: what its
//! targets have made of it, and which members a reader of one always reports.
//!
//! The job itself lives in the shared store ([`super::job_store`]); this module is the
//! only place that turns one into a `Job`, so every reader of a job here (`DescribeJob`,
//! and whatever else projects the same record) reports one value for one record.
//!
//! What its TARGETS are doing about it is counted from the executions the shared store
//! holds, and counted as of the READ: the per-thing fan-out of a job — handing each
//! target its execution, and withdrawing the pending ones when the job is cancelled — is
//! work the service carries out after the call that schedules it returns, so a counter
//! reports a target only once that fan-out has reached it
//! (`service_common::iot_job_executions::JobExecutionRecord::progress_counted_at`).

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
/// execution says cannot disagree — and counted as of the read, so what it reports is how
/// far the job's own fan-out has got ([`JobExecutionTally::count`]).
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
/// status has a count of that many — zero — rather than an unknown, including a job no
/// execution has been queued for at all, and a job whose fan-out has reached none of its
/// targets yet. `processingTargets` is "the target devices to which the job execution is
/// being rolled out. This value will be null after the job execution has finished rolling
/// out to all the target devices" — a list of devices rather than a count, which this
/// emulator reports for no job: how far a rollout has got is what the counters beside it
/// say.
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
    ///
    /// Each per-status counter is "the number of things" in one `JobExecutionStatus`, so
    /// every execution whose status the job's rollout has REACHED by `now` is counted into
    /// the bucket of the status it holds AT THE READ: the aggregate a reader of the job gets
    /// and what a reader of one device's execution gets are the same records, counted rather
    /// than estimated. An execution a device was handed again as a further attempt is a
    /// record of its own (`JobExecutionRecord::next_attempt`) and is counted as one, beside
    /// the attempt it retries.
    ///
    /// A status the service's own fan-out has not carried to the target yet counts towards
    /// NO bucket (`JobExecutionRecord::counts_towards_job_progress`): the counters are a
    /// projection of a rollout that proceeds after the call that scheduled it returned, so
    /// what they report is how far that rollout has got rather than what the scheduling call
    /// wrote. The job's OWN status is not that projection — it is decided from the
    /// executions the service holds, whether or not each has been carried to its device — so
    /// such an execution still counts towards the work the job has outstanding
    /// ([`job_progress_from_tally`]), and a job is never reported as finished while one of
    /// its targets has work it has not done.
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
        if !record.counts_towards_job_progress(now) {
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
/// executions the job's rollout has REACHED by `now`, in the status each one holds
/// ([`JobExecutionTally::count`]).
pub fn job_progress(job: &RegisteredJob, executions: &JobExecutionStore, now: i64) -> JobProgress {
    let mut tally = JobExecutionTally::default();
    for record in executions.executions_of_job(&job.job_id) {
        tally.count(record, now);
    }
    job_progress_from_tally(job, &tally, now)
}

/// When the rollout of a job that has NO executions at all is finished with: one rollout
/// span after the job was created.
///
/// A job's fan-out is work the service carries out after the call that schedules it returns
/// (`service_common::iot_job_executions::JobExecutionRecord::progress_counted_at` defers an
/// execution's own count by the same span), so the rollout of a job whose targets name no
/// device is finished a span after the create rather than at the instant of it: a caller
/// reading straight after `CreateJob` still sees the job in the status its creator recorded,
/// and is handed the finished one from that instant on, whether or not anybody asked in
/// between.
fn rolled_out_at(job: &RegisteredJob) -> i64 {
    job.created_at
        .saturating_add(::service_common::iot_job_executions::ROLLOUT_SPAN_SECONDS)
}

/// [`job_progress`] for a job whose executions are ALREADY counted
/// ([`tally_job_executions`]) — the one place the rules above are applied, so a reader of
/// one job and a reader of every job report one status for one record.
pub fn job_progress_from_tally(
    job: &RegisteredJob,
    tally: &JobExecutionTally,
    now: i64,
) -> JobProgress {
    // A SNAPSHOT job is finished once NONE of its executions is still pending — including a
    // job that has no execution at all, which is a job whose targets named no device: "will
    // be complete after all those things specified as targets have completed the job"
    // (`Job$targetSelection`) is satisfied by every one of no things, so there is nothing
    // left for the job to wait on and it completes on its own. The one difference is WHEN:
    // a job with executions is finished when its last execution finished, and a job with
    // none when its own rollout was ([`rolled_out_at`]).
    let rolled_out = tally.total > 0 || now >= rolled_out_at(job);
    // A job whose window has not opened has not rolled out AT ALL: it is `SCHEDULED` until
    // its `startTime` ([`super::job_scheduling`]), so the executions it has none of say
    // nothing about whether its targets are done with it.
    let scheduled = job.status == super::job_scheduling::SCHEDULED_JOB_STATUS;
    let completed =
        !job.is_terminal() && !scheduled && job.is_snapshot() && tally.pending == 0 && rolled_out;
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
        // The job was completed when its last execution finished, and a job no execution
        // was ever created for when its own rollout was ([`rolled_out_at`]).
        completed_at: completed.then(|| tally.finished_at.unwrap_or_else(|| rolled_out_at(job))),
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
/// REACHED from the executions the store holds for it ([`job_progress`]).
///
/// The CONFIGURATION STRUCTURES a job is deployed under — `presignedUrlConfig`,
/// `jobExecutionsRolloutConfig`, `schedulingConfig` and `timeoutConfig` — are every one
/// of them reported, carrying the values the record holds
/// ([`super::job_rollout_configuration`]) and NO member where it holds none
/// ([`reported_configuration`]). `abortConfig` and `jobExecutionsRetryConfig` are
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
pub fn to_job(
    job: &RegisteredJob,
    executions: &JobExecutionStore,
    scheduled: Option<&super::job_scheduling::ScheduledJobRollout>,
    now: i64,
) -> Job {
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
        // The configuration structures, reported for every job: the rollout rate and the
        // pre-signed URL settings carry what the create or update that stated them stored
        // (`super::job_rollout_configuration`), and a job whose creator stated neither
        // reports the empty structure. The SCHEDULING configuration carries what the create
        // that scheduled the job's rollout stated, for as long as that rollout is still
        // owed (`super::job_scheduling`).
        presigned_url_config: reported_configuration(super::reported_presigned_url_config(
            job.presigned_url.as_ref(),
        )),
        job_executions_rollout_config: reported_configuration(super::reported_rollout_config(
            job.rollout_rate.as_ref(),
        )),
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
        // The SCHEDULING configuration is reported from the rollout the create parked
        // ([`super::job_scheduling`]), so a job created with a `startTime` reports the
        // schedule it was created with for as long as that rollout is still owed; a job
        // with no schedule reports the empty structure, as every other configuration
        // structure does.
        scheduling_config: reported_configuration(
            scheduled.map(|rollout| rollout.scheduling_config.clone()),
        ),
        scheduled_job_rollouts: None,
        destination_package_versions: (!job.destination_package_versions.is_empty())
            .then(|| job.destination_package_versions.clone()),
    }
}
