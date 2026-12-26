// SPDX-License-Identifier: CC0-1.0

//! The DURABLE EXECUTION JOB: the bulk stop of a durable function's executions a caller
//! starts, what it stops, and the statuses the clock moves it between.
//!
//! # The rule this module implements
//!
//! `StopDurableExecutionsByFunction` "starts a durable execution job that stops the durable
//! executions of a Lambda durable function that match the filters. Stopped executions change
//! to STOPPED and can't be resumed. You get a job ID back right away", and the job is then a
//! RESOURCE of the function: `GetDurableExecutionJob` reports its progress,
//! `ListDurableExecutionJobs` lists the jobs of the function and `CancelDurableExecutionJob`
//! stops it. So the call RECORDS a job and the work it describes is owed by the CLOCK — "a job
//! that you just started might not appear right away" — exactly as the pause, the resume and
//! the deletion of ONE execution are ([`super::durable_pause`], whose span this shares).
//!
//! What the job does when its work falls due is the stop of every execution of the function
//! that satisfies every filter the call named: the statuses it selects ("specify RUNNING,
//! PAUSED, or both […] the job doesn't stop executions in other statuses, including PAUSING"),
//! the version it covers ("if you don't specify a version, the job stops the executions of all
//! versions") and the instant it stops before ("stop only executions that started before this
//! time. The default is the time when Lambda receives the request"). Each is stopped the way
//! `StopDurableExecution` stops one, "because the job stops each execution by calling
//! StopDurableExecution as you" ([`DurableExecutionRecord::stop`]), and the `StopReason` the
//! call gave is reported by the job rather than written onto them: "Lambda doesn't add it to
//! the stopped executions."
//!
//! A DRY RUN "counts the executions that match the filters without stopping them", so such a
//! job moves nothing and reports the count it took.
//!
//! # Which jobs may run at once
//!
//! "A function version can have one active job (status IN_PROGRESS or CANCELLING), and a job
//! that covers all versions blocks every other job for the function. A conflicting request
//! returns a ResourceConflictException" ([`active_job_conflict_message`]), and "an account can
//! have up to 5 active jobs in each Amazon Web Services Region. Beyond that, this operation
//! returns a TooManyRequestsException with the reason ConcurrentJobLimitExceeded"
//! ([`MAX_ACTIVE_DURABLE_EXECUTION_JOBS`]).
//!
//! Nothing here sleeps: every move has ONE due instant, recorded by the call that started it
//! and applied by [`FunctionRecord::materialize_durable_execution_jobs`], so the job would have
//! finished at the same instant even if nobody had called again.

use crate::ops::types::{DurableExecutionJob, StopDurableExecutionsByFunctionDetails};

use super::*;

/// The `DurableExecutionJobStatus` a job carries while it is running: "IN_PROGRESS – The job is
/// running. A job is active while its status is IN_PROGRESS or CANCELLING."
pub const JOB_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// The status of a job a cancellation has been accepted for: "CANCELLING – A
/// CancelDurableExecutionJob request is cancelling the job."
pub const JOB_STATUS_CANCELLING: &str = "CANCELLING";

/// The status of a job a cancellation finished: "CANCELLED – A CancelDurableExecutionJob
/// request cancelled the job."
pub const JOB_STATUS_CANCELLED: &str = "CANCELLED";

/// The status of a job that did all its work: "COMPLETED – The job processed every matching
/// execution that it found."
pub const JOB_STATUS_COMPLETED: &str = "COMPLETED";

/// The one `DurableExecutionJobType` the model declares
/// (`smithy_query(query="shape", shape="DurableExecutionJobType")`), which is the type of every
/// job this service starts.
pub const DURABLE_EXECUTION_JOB_TYPE_STOP_BY_FUNCTION: &str = "StopDurableExecutionsByFunction";

/// How many ACTIVE jobs one account holds in one Region: "an account can have up to 5 active
/// jobs in each Amazon Web Services Region. Beyond that, this operation returns a
/// TooManyRequestsException with the reason ConcurrentJobLimitExceeded."
pub const MAX_ACTIVE_DURABLE_EXECUTION_JOBS: usize = 5;

/// How many jobs one function keeps at all.
///
/// "Lambda keeps a job for at least 90 days after it finishes", so a finished job stays
/// readable rather than being dropped when it ends; this is the EMULATOR-CHOSEN ceiling on how
/// many of them one function holds in memory, like the one on the executions themselves
/// ([`MAX_DURABLE_EXECUTIONS`]). Past it the OLDEST finished job makes room for a new one, and
/// an active job is never dropped.
pub const MAX_DURABLE_EXECUTION_JOBS: usize = 256;

/// The `Reason` the modelled throttle names when the account's active jobs are the capacity
/// that was full, one of the model's `ThrottleReason` values
/// (`smithy_query(query="shape", shape="ThrottleReason")`).
pub const CONCURRENT_JOB_LIMIT_REASON: &str = "ConcurrentJobLimitExceeded";

/// One durable execution job of a function: the filters the call that started it named, the
/// status it is in, and what it has counted and stopped.
///
/// Held per function on [`FunctionRecord::durable_execution_jobs`] and keyed by the id this
/// emulator minted for it, which is the id every operation on a job addresses it by
/// (`GetDurableExecutionJob$JobId`, "StopDurableExecutionsByFunction returns this ID when it
/// starts the job").
#[derive(Debug, Clone)]
pub struct DurableExecutionJobRecord {
    /// The job's id, as [`mint_durable_execution_job_id`] minted it.
    pub job_id: String,
    /// The model's `DurableExecutionJobType` of this job; every job this service starts is
    /// [`DURABLE_EXECUTION_JOB_TYPE_STOP_BY_FUNCTION`].
    pub job_type: String,
    /// The model's `DurableExecutionJobStatus` the job currently carries.
    pub status: String,
    /// When the job started, which `StartTimestamp` reports.
    pub started: SystemTime,
    /// When the job finished, which `EndTimestamp` reports: "this field isn't present until the
    /// job reaches a final status."
    pub ended: Option<SystemTime>,
    /// The version label the job covers, and `None` for a job that covers every version:
    /// "the function version whose executions the job stops. This field isn't present for a job
    /// that covers all versions."
    pub version: Option<String>,
    /// The `ExecutionStatus` values the job selects on: "the statuses of the executions that
    /// the job stops."
    pub execution_statuses: Vec<String>,
    /// The instant the job stops executions started before: "the job stops only executions that
    /// started before this time. If you didn't specify StartedBefore in the request, this is the
    /// time when Lambda received the request."
    pub started_before: SystemTime,
    /// Whether the job only counts: "specifies whether the job is a dry run, which counts the
    /// matching executions without stopping them."
    pub dry_run: bool,
    /// The reason the call gave, which the job REPORTS and does not write onto the executions
    /// it stops: "the reason that you specified when you started the job."
    pub stop_reason: Option<String>,
    /// "The approximate number of executions that matched the filters when the job counted
    /// them, before it started stopping executions": counted by the call that started the job,
    /// over the executions the function held at that instant.
    pub approximate_executions_to_stop_count: i64,
    /// "The number of executions that the job has stopped […] For a dry run, this value is 0."
    pub stopped_execution_count: i64,
    /// "The reason that the job failed or timed out. This field is only present when the job
    /// status is FAILED or TIMED_OUT": no job of this emulator ends in either, so it is only
    /// ever absent.
    pub failure_reason: Option<String>,
    /// When the job's own work falls due, while it is still to be done; `None` once the job has
    /// reached a final status or a cancellation took its work away.
    pub work_due: Option<SystemTime>,
    /// When an accepted cancellation falls due, while the job is [`JOB_STATUS_CANCELLING`].
    pub cancelled_due: Option<SystemTime>,
}

impl DurableExecutionJobRecord {
    /// Whether this job is ACTIVE, which is the state the one-job-per-version rule counts:
    /// "a job is active while its status is IN_PROGRESS or CANCELLING."
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == JOB_STATUS_IN_PROGRESS || self.status == JOB_STATUS_CANCELLING
    }

    /// Whether this job is active AS OF `now`: active, and with nothing the clock has already
    /// made due still to be applied to it.
    ///
    /// A job's work and its cancellation each fall due at an instant recorded when they were
    /// accepted, and a record is brought up to them by
    /// [`FunctionRecord::materialize_durable_execution_jobs`] — which runs over the function a
    /// request resolved and not over every function of the account. So a count of what is
    /// active ACROSS functions asks this instead: a job whose finish fell due is finished,
    /// whether or not anything has read that function since.
    #[must_use]
    pub fn is_active_at(&self, now: SystemTime) -> bool {
        self.is_active()
            && !self.work_due.is_some_and(|due| now >= due)
            && !self.cancelled_due.is_some_and(|due| now >= due)
    }

    /// Whether this job covers the version `version` names — the version a request NAMED, which
    /// is `None` for a request that named none.
    ///
    /// A job started for one version covers that version alone, and one started for no version
    /// "covers all versions": so a request naming a version reaches the jobs of that version,
    /// and a request naming none reaches every job of the function
    /// (`GetDurableExecutionJob$FunctionName`: "if the job wasn't started for that version or
    /// covers all versions, this operation returns a ResourceNotFoundException").
    #[must_use]
    pub fn covers_named_version(&self, version: Option<&str>) -> bool {
        match version {
            Some(named) => self.version.as_deref() == Some(named),
            None => true,
        }
    }

    /// Whether `execution` is one this job stops: its status is one of the statuses the job
    /// selects, it runs under the version the job covers, and it started before the instant the
    /// job stops before.
    #[must_use]
    pub fn selects(&self, execution: &DurableExecutionRecord) -> bool {
        self.execution_statuses.contains(&execution.status)
            && self
                .version
                .as_deref()
                .is_none_or(|version| execution.version == version)
            && execution.started < self.started_before
    }

    /// The `DurableExecutionJob` summary a listing reports for this job, built entirely out of
    /// what is stored.
    #[must_use]
    pub fn listed(&self) -> DurableExecutionJob {
        DurableExecutionJob {
            job_id: self.job_id.clone(),
            job_status: self.status.clone(),
            job_type: self.job_type.clone(),
            start_timestamp: ::aws_smithy_types::DateTime::from(self.started),
            end_timestamp: self.ended.map(::aws_smithy_types::DateTime::from),
            qualifier: self.version.clone(),
            dry_run: self.dry_run,
        }
    }

    /// The `StopDurableExecutionsByFunctionDetails` a read of this job reports: "the filters and
    /// progress of a StopDurableExecutionsByFunction job", every member of it stored.
    #[must_use]
    pub fn details(&self) -> StopDurableExecutionsByFunctionDetails {
        StopDurableExecutionsByFunctionDetails {
            qualifier: self.version.clone(),
            execution_statuses: Some(self.execution_statuses.clone()),
            started_before: Some(::aws_smithy_types::DateTime::from(self.started_before)),
            dry_run: self.dry_run,
            approximate_executions_to_stop_count: self.approximate_executions_to_stop_count,
            stopped_execution_count: self.stopped_execution_count,
            stop_reason: self.stop_reason.clone(),
        }
    }

    /// Accept a cancellation of this job at `now`, and report what that came to.
    ///
    /// "Cancels a job. The job status changes to CANCELLING, and then to CANCELLED […] If the
    /// job status is already CANCELLING or CANCELLED, this operation returns a successful
    /// response with the current status. If the job already finished with the status COMPLETED,
    /// FAILED, or TIMED_OUT, this operation returns a ResourceConflictException." So a running
    /// job moves into [`JOB_STATUS_CANCELLING`] — which is what the call answers — its own work
    /// is no longer owed, and the move to [`JOB_STATUS_CANCELLED`] is owed by the clock one
    /// [`super::durable_pause::DURABLE_LIFECYCLE_SPAN`] later. "Executions that the job already
    /// stopped stay stopped": nothing a job did is undone here.
    pub fn cancel(&mut self, now: SystemTime) -> JobCancellation {
        if self.status == JOB_STATUS_CANCELLING || self.status == JOB_STATUS_CANCELLED {
            return JobCancellation::Accepted;
        }
        if self.status != JOB_STATUS_IN_PROGRESS {
            return JobCancellation::Conflict;
        }
        let requested = execution_instant(now);
        self.status = JOB_STATUS_CANCELLING.to_string();
        // The job stops doing its own work: what it had already stopped stays stopped, and the
        // executions it had not reached are not stopped at all.
        self.work_due = None;
        self.cancelled_due = requested.checked_add(super::durable_pause::DURABLE_LIFECYCLE_SPAN);
        JobCancellation::Accepted
    }
}

/// What a [`DurableExecutionJobRecord::cancel`] call came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobCancellation {
    /// The cancellation was accepted — or the job was already being cancelled, which "returns a
    /// successful response with the current status".
    Accepted,
    /// The job "already finished with the status COMPLETED, FAILED, or TIMED_OUT", so "this
    /// operation returns a ResourceConflictException".
    Conflict,
}

/// What a caller asked a new job to stop: the filters of one accepted
/// `StopDurableExecutionsByFunction`, already read as the request they came from.
#[derive(Debug, Clone)]
pub struct StopExecutionsFilters {
    /// The version label the job covers, and `None` for a request that named no qualifier at
    /// all — the job that "stops the executions of all versions".
    pub version: Option<String>,
    /// The `ExecutionStatus` values the job selects on, as the request listed them.
    pub execution_statuses: Vec<String>,
    /// The instant the job stops executions started before: the `StartedBefore` the request
    /// named, else the instant Lambda received it.
    pub started_before: SystemTime,
    /// The `StopReason` the request gave, when it gave one.
    pub stop_reason: Option<String>,
    /// The `DryRun` the request carried.
    pub dry_run: bool,
}

/// A fresh durable execution job id.
///
/// `DurableExecutionJobId` is `@length(1, 64)` over `^[a-zA-Z0-9-_]+$`, so the id is a fresh
/// UUID's lower-case hexadecimal — unique per job and inside that pattern. A durable
/// execution's own id is no fresh value at all: it is derived from the handle it ends
/// ([`durable_execution_id`]), because a client addresses an execution by name while a job is
/// addressed only by the id its start answered.
#[must_use]
pub fn mint_durable_execution_job_id() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

/// How a job a conflicting one blocks is refused.
///
/// The modelled `ResourceConflictException` is "the resource already exists, or another
/// operation is in progress", which states nothing about WHICH job blocked this one, so the
/// sentence names the job that is active, the status it is in and the rule the operation's own
/// documentation states: "a function version can have one active job (status IN_PROGRESS or
/// CANCELLING), and a job that covers all versions blocks every other job for the function. A
/// conflicting request returns a ResourceConflictException."
#[must_use]
pub fn active_job_conflict_message(job_id: &str, status: &str) -> String {
    format!(
        "The durable execution job {job_id} is {status}: a function version can have one active \
         job, and a job that covers all versions blocks every other job for the function"
    )
}

/// How a cancellation of a job that has already finished is refused: the same modelled
/// conflict, naming the job, the status it finished in and the statuses the cancellation is
/// admitted from — "if the job already finished with the status COMPLETED, FAILED, or
/// TIMED_OUT, this operation returns a ResourceConflictException".
#[must_use]
pub fn finished_job_conflict_message(job_id: &str, status: &str) -> String {
    format!(
        "The durable execution job {job_id} is {status}: this operation is only valid for a \
         durable execution job that is IN_PROGRESS, CANCELLING or CANCELLED"
    )
}

/// The job that BLOCKED a new one: which job it is and the status that makes it active, which
/// is everything [`active_job_conflict_message`] states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockingJob {
    /// The blocking job's own id.
    pub job_id: String,
    /// The `DurableExecutionJobStatus` it is in, which is one of the two active ones.
    pub status: String,
}

impl FunctionRecord {
    /// Start a job over this function's executions at `now`, and report the job it recorded.
    ///
    /// The job is recorded [`JOB_STATUS_IN_PROGRESS`] with its work owed by the clock, and the
    /// executions matching `filters` are COUNTED here: "the approximate number of executions
    /// that matched the filters when the job counted them, before it started stopping
    /// executions". Nothing is stopped by this call — "you get a job ID back right away" — so a
    /// caller reading the function straight afterwards sees the executions the job is still to
    /// reach.
    ///
    /// A job this function's active jobs block is NOT recorded: the conflicting one is reported
    /// instead, so the caller is refused rather than given a job that never runs.
    pub fn start_durable_execution_stop_job(
        &mut self,
        filters: &StopExecutionsFilters,
        now: SystemTime,
    ) -> Result<DurableExecutionJobRecord, BlockingJob> {
        if let Some(blocking) =
            self.blocking_durable_execution_job(filters.version.as_deref(), now)
        {
            return Err(BlockingJob {
                job_id: blocking.job_id.clone(),
                status: blocking.status.clone(),
            });
        }
        let started = execution_instant(now);
        let job = DurableExecutionJobRecord {
            job_id: mint_durable_execution_job_id(),
            job_type: DURABLE_EXECUTION_JOB_TYPE_STOP_BY_FUNCTION.to_string(),
            status: JOB_STATUS_IN_PROGRESS.to_string(),
            started,
            ended: None,
            version: filters.version.clone(),
            execution_statuses: filters.execution_statuses.clone(),
            started_before: execution_instant(filters.started_before),
            dry_run: filters.dry_run,
            stop_reason: filters.stop_reason.clone(),
            approximate_executions_to_stop_count: 0,
            stopped_execution_count: 0,
            failure_reason: None,
            // "The status changes when Lambda processes the request": the work is owed at an
            // instant AFTER this call rather than at it, over the span every durable-execution
            // move the clock owes takes.
            work_due: started.checked_add(super::durable_pause::DURABLE_LIFECYCLE_SPAN),
            cancelled_due: None,
        };
        let counted = self
            .durable_executions
            .values()
            .filter(|execution| job.selects(execution))
            .count();
        let mut job = job;
        job.approximate_executions_to_stop_count = i64::try_from(counted).unwrap_or(i64::MAX);
        self.make_room_for_a_durable_execution_job();
        self.durable_execution_jobs
            .insert(job.job_id.clone(), job.clone());
        Ok(job)
    }

    /// The ACTIVE job of this function that blocks a new job over `version`, when one does.
    ///
    /// "A function version can have one active job […] and a job that covers all versions blocks
    /// every other job for the function": so an active job blocks a new one when the two cover
    /// the same version, when the active one covers every version, or when the new one would.
    #[must_use]
    pub fn blocking_durable_execution_job(
        &self,
        version: Option<&str>,
        now: SystemTime,
    ) -> Option<&DurableExecutionJobRecord> {
        self.durable_execution_jobs.values().find(|job| {
            job.is_active_at(now)
                && match (job.version.as_deref(), version) {
                    (Some(held), Some(wanted)) => held == wanted,
                    _ => true,
                }
        })
    }

    /// Make room for one more job, by dropping the OLDEST FINISHED job once this function holds
    /// [`MAX_DURABLE_EXECUTION_JOBS`] of them.
    ///
    /// A job that is still active is never dropped: the bound is on what a function KEEPS of
    /// jobs that have finished ("Lambda keeps a job for at least 90 days after it finishes"),
    /// and dropping an active one would leave work nothing would ever do.
    fn make_room_for_a_durable_execution_job(&mut self) {
        while self.durable_execution_jobs.len() >= MAX_DURABLE_EXECUTION_JOBS {
            let oldest = self
                .durable_execution_jobs
                .values()
                .filter(|job| !job.is_active())
                .min_by_key(|job| (job.started, job.job_id.clone()))
                .map(|job| job.job_id.clone());
            match oldest {
                Some(job_id) => {
                    self.durable_execution_jobs.remove(&job_id);
                }
                None => return,
            }
        }
    }

    /// Bring every job of this function up to whatever the clock has already made due: the work
    /// an [`JOB_STATUS_IN_PROGRESS`] job owes, and the cancellation an
    /// [`JOB_STATUS_CANCELLING`] one does.
    ///
    /// Each move would have been owed at the same instant even if nobody had called, and each is
    /// dated at the instant it fell due rather than at the call that noticed it. The work is the
    /// stop of every execution the job selects, which is why this runs beside the executions'
    /// own materialisation ([`FunctionRecord::materialize_durable_executions`], which calls it).
    pub fn materialize_durable_execution_jobs(&mut self, now: SystemTime) {
        let due: Vec<String> = self
            .durable_execution_jobs
            .values()
            .filter(|job| {
                job.work_due.is_some_and(|due| now >= due)
                    || job.cancelled_due.is_some_and(|due| now >= due)
            })
            .map(|job| job.job_id.clone())
            .collect();
        for job_id in due {
            let Some(job) = self.durable_execution_jobs.get(&job_id).cloned() else {
                continue;
            };
            if let Some(at) = job.cancelled_due.filter(|due| now >= *due) {
                if let Some(held) = self.durable_execution_jobs.get_mut(&job_id) {
                    held.status = JOB_STATUS_CANCELLED.to_string();
                    held.ended = Some(at);
                    held.cancelled_due = None;
                }
                continue;
            }
            let Some(at) = job.work_due.filter(|due| now >= *due) else {
                continue;
            };
            // A DRY RUN "counts the matching executions without stopping them", so it moves
            // nothing at all and the count it reports stays 0.
            let mut stopped: i64 = 0;
            if !job.dry_run {
                for execution in self.durable_executions.values_mut() {
                    if !job.selects(execution) {
                        continue;
                    }
                    // Stopped exactly the way `StopDurableExecution` stops one, "because the
                    // job stops each execution by calling StopDurableExecution as you", and
                    // carrying no error: the `StopReason` is the JOB's — "Lambda doesn't add it
                    // to the stopped executions".
                    execution.stop(None, at);
                    stopped = stopped.saturating_add(1);
                }
            }
            if let Some(held) = self.durable_execution_jobs.get_mut(&job_id) {
                held.stopped_execution_count = stopped;
                held.status = JOB_STATUS_COMPLETED.to_string();
                held.ended = Some(at);
                held.work_due = None;
            }
        }
    }
}

impl ComAmazonawsLambdaAwsgirapiserviceState {
    /// How many ACTIVE durable execution jobs this account holds in `region`, which is what
    /// [`MAX_ACTIVE_DURABLE_EXECUTION_JOBS`] bounds.
    ///
    /// A job belongs to a function and a function belongs to one Region
    /// ([`super::function_store`]), so the account's active jobs in a Region are the active jobs
    /// of that Region's functions.
    #[must_use]
    pub fn active_durable_execution_jobs(&self, region: &str, now: SystemTime) -> usize {
        self.functions_in(region)
            .flat_map(|function| function.durable_execution_jobs.values())
            .filter(|job| job.is_active_at(now))
            .count()
    }
}
