// SPDX-License-Identifier: CC0-1.0

//! The model-customization JOB slice of this service's state: what `CreateJob` persists,
//! what `StopJob` moves and what `DescribeJob` replays.
//!
//! A child module of [`crate::state`] rather than another map beside it: the record, the
//! constants that bound and word it and the lookup every job operation performs live
//! here, while the ONE state struct keeps the single
//! [`jobs`](super::ComAmazonawsSagemakerSagemakerState::jobs) map, and [`crate::state`]
//! re-exports this module's items so a handler names them as `crate::state::…` like the
//! rest of the slice.
//!
//! # The job is also a resource of another service
//!
//! A job of one of the reinforcement-fine-tuning categories is the control-plane half of
//! a two-service resource: the job runtime data plane serves its rollouts, addressing it
//! by the ARN this slice mints and carrying no job definition of its own. So a create
//! records the job in the SHARED directory
//! ([`::service_common::agentic_rft_jobs::JobDirectory`]) beside this store, which is the
//! only place that data plane can resolve a job ARN against.

use std::time::{Duration, SystemTime};

// The modelled shapes this slice keeps, reached through the parent module's import list
// rather than imported again here.
use super::Tag;

/// See [`super::MODEL_QUOTA`]. A job is released by `DeleteJob` (still a scaffold stub),
/// so until that lands this is what bounds the job store: a caller varying `JobName`
/// cannot grow it without end.
pub const JOB_QUOTA: usize = 1_000;

/// `JobStatus`'s member a job this emulator accepted is reported in
/// (`smithy_query` shape=JobStatus: InProgress | Completed | Failed | Stopping | Stopped |
/// Deleting | DeleteFailed — the delete states belong to `DeleteJob`, still a stub).
///
/// A job AWS has accepted is `InProgress`, and it is what this emulator reports for as
/// long as the job is held and nobody stops it: the job's WORK is the rollouts its own
/// harness drives through the job runtime data plane, so nothing here can decide that the
/// customization finished. Reporting `Completed` or `Failed` would claim an outcome for
/// training nothing ran.
pub const JOB_STATUS_IN_PROGRESS: &str = "InProgress";

/// See [`JOB_STATUS_IN_PROGRESS`]: the TRANSIENT status a job carries from the `StopJob`
/// call until the clock owes it [`JOB_STATUS_STOPPED`] — "When you call StopJob, Amazon
/// SageMaker sets the job status to Stopping" (`StopJob`'s own doc).
pub const JOB_STATUS_STOPPING: &str = "Stopping";

/// See [`JOB_STATUS_STOPPING`]: the terminal status the clock owes a job the caller asked
/// to stop — "After the job stops, the status changes to Stopped" (`StopJob`'s own doc).
pub const JOB_STATUS_STOPPED: &str = "Stopped";

/// `JobSecondaryStatus`'s member a job created here carries
/// (`smithy_query` shape=JobSecondaryStatus). `Starting` is the one secondary status that
/// claims no compute of its own: the job has been accepted and its model session is
/// addressable by the data plane. Every other member of that enum (`Training`,
/// `Evaluating`, `Uploading`, …) would name work this emulator does not run.
pub const JOB_SECONDARY_STATUS_STARTING: &str = "Starting";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the secondary status a job carries while the
/// stop the caller asked for is in flight, the member of that enum named for the status
/// the job itself is in.
pub const JOB_SECONDARY_STATUS_STOPPING: &str = "Stopping";

/// See [`JOB_SECONDARY_STATUS_STARTING`]: the secondary status of a job whose stop the
/// clock has completed.
pub const JOB_SECONDARY_STATUS_STOPPED: &str = "Stopped";

/// How long after `StopJob` the clock owes a job its `Stopping` -> `Stopped` move.
///
/// "When you call StopJob, Amazon SageMaker sets the job status to Stopping. After the job
/// stops, the status changes to Stopped" — so stopping is a state the job PASSES THROUGH.
/// AWS publishes no duration for the passage, so the span is CHOSEN: the same three seconds
/// this service gives the training session's own stop
/// ([`super::TRAINING_SESSION_STOPPED_AFTER`]). It is never zero, so a caller that reads the
/// job straight after stopping it still observes `Stopping`, and one that waits observes
/// `Stopped`, so a waiter terminates. The due instant is derived from the stored request
/// instant and materialised by whichever reporting call first runs at or after it; nothing
/// sleeps.
pub const JOB_STOPS_AFTER: Duration = Duration::from_secs(3);

/// The `<kind>` segment a job's ARN carries, from `JobArn`'s own pattern
/// (`^arn:(aws[a-z\-]*):sagemaker:[a-z0-9\-]+:[0-9]{12}:job/[a-zA-Z0-9]+/…`). The segment
/// after it is the job's `JobCategory`, and the last one its `JobName`.
pub const JOB_ARN_KIND: &str = "job";

/// The kind label [`super::could_not_find`] names a job by.
pub const JOB_KIND_LABEL: &str = "job";

/// How this service states that the account already holds a job under the name a create
/// named: the name AS THE CALLER SENT IT, single-quoted, in the sentence this resource kind
/// answers a collision with.
///
/// Recorded behaviour: a second `CreateJob` under a held name is refused `ResourceInUse`
/// with this sentence rather than with the generic one other resource kinds answer
/// ([`super::RESOURCE_IN_USE_MESSAGE`]), so a client reading it learns WHICH name it has to
/// change. The name is the only variable part.
#[must_use]
pub fn job_already_exists(name: &str) -> String {
    format!("Job '{name}' already exists")
}

/// Why stopping a job whose run is already over is refused, naming the job and the status
/// it had already reached.
///
/// `StopJob` "stops a running job", so a job in a status nothing leaves on its own has no
/// run left to stop. The operation models only `ResourceNotFound` and the job IS found, so
/// the refusal is a 400 `ValidationException` carrying this sentence — the form this
/// service's other job stops answer (see [`super::processing_job_not_running`]), over the
/// name the request presented and the status read from state.
#[must_use]
pub fn job_not_running(name: &str, status: &str) -> String {
    format!("The job \"{name}\" is {status} and is not running, so there is nothing to stop.")
}

/// One stretch of a job's secondary-status history: the status, the instant the job
/// entered it and the instant it left it, which a status the job is still in has none of.
///
/// `JobSecondaryStatusTransition`'s own doc — "Jobs progress through multiple secondary
/// statuses during execution. Each transition records the status, start time, optional end
/// time" — stated here in the record's own terms, so the readers that report that history
/// ([`Job::secondary_status_periods`]) all report the same one and none of them reconstructs
/// it from the current status alone.
#[derive(Debug, Clone)]
pub struct JobSecondaryStatusPeriod {
    /// A `JobSecondaryStatus` value.
    pub status: String,
    pub start_time: SystemTime,
    /// The instant this stretch ENDED, or `None` while the job is still in it.
    pub end_time: Option<SystemTime>,
}

/// A job created by `CreateJob`, as `DescribeJob` replays it.
///
/// Every request member the job was created with is kept, so the describe replays what
/// was stored rather than a reconstruction.
///
/// `stop_requested_at` is the instant a `StopJob` asked this job to stop, and `None` for a
/// job nobody has stopped. The whole of the stop's schedule follows from it — the clock
/// owes `Stopped` at [`JOB_STOPS_AFTER`] past it, and that due instant is the job's
/// `EndTime` ([`Job::end_time`]) — so no two of those instants can disagree, and the
/// transition is stored rather than slept on.
#[derive(Debug, Clone)]
pub struct Job {
    /// The `JobName` the job was created with, which is also its key in the store.
    pub name: String,
    /// The `JobArn` this service minted for it.
    pub arn: String,
    /// A `JobCategory` value: which workload the job runs.
    pub category: String,
    /// The `RoleArn` SageMaker assumes to perform the job.
    pub role_arn: String,
    /// The `JobConfigSchemaVersion` the configuration document was declared against.
    pub config_schema_version: String,
    /// The `JobConfigDocument` the job was created with, kept verbatim.
    pub config_document: String,
    /// The tags the create carried.
    pub tags: Vec<Tag>,
    /// A `JobStatus` value.
    pub status: String,
    /// A `JobSecondaryStatus` value.
    pub secondary_status: String,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// The instant `StopJob` asked this job to stop; see the struct's own docs.
    pub stop_requested_at: Option<SystemTime>,
}

impl Job {
    /// Whether this job's run is still going, i.e. it sits in the one status a stop acts on
    /// ([`JOB_STATUS_IN_PROGRESS`]).
    #[must_use]
    pub fn is_in_progress(&self) -> bool {
        self.status == JOB_STATUS_IN_PROGRESS
    }

    /// Whether a stop the caller already asked for is still in flight, i.e. the job sits in
    /// the transient [`JOB_STATUS_STOPPING`].
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.status == JOB_STATUS_STOPPING
    }

    /// The instant the clock owes this job its `Stopping` -> `Stopped` move, or `None` for
    /// a job nobody has stopped.
    #[must_use]
    pub fn stop_due_at(&self) -> Option<SystemTime> {
        self.stop_requested_at
            .map(|requested| requested + JOB_STOPS_AFTER)
    }

    /// The instant the job ENDED, which only a job that has reached a terminal status has.
    ///
    /// It is the instant the stop was DUE rather than the instant some call observed it, so
    /// it is stable across later reads and never names an instant after the status it
    /// belongs to.
    #[must_use]
    pub fn end_time(&self) -> Option<SystemTime> {
        self.stop_due_at()
            .filter(|_| self.status == JOB_STATUS_STOPPED)
    }

    /// Materialise the move the clock already owes this job: `Stopping` -> `Stopped`, due
    /// at [`Self::stop_due_at`].
    ///
    /// This is the one write a reporting operation may make: the move was due at that
    /// instant whether or not anybody read the job, so the observer makes no difference to
    /// the result. `LastModifiedTime` takes the instant the move was due, not "now", so it
    /// is stable across later reads.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        let Some(due_at) = self.stop_due_at().filter(|_| self.is_stopping()) else {
            return false;
        };
        if now < due_at {
            return false;
        }
        self.status = JOB_STATUS_STOPPED.to_string();
        self.secondary_status = JOB_SECONDARY_STATUS_STOPPED.to_string();
        self.last_modified_time = due_at;
        true
    }

    /// Record that the caller asked this job to stop: it reports [`JOB_STATUS_STOPPING`]
    /// now, and the clock owes it the terminal [`JOB_STATUS_STOPPED`] at
    /// [`JOB_STOPS_AFTER`] ([`Self::settle_status`]). The span is never zero, so the
    /// transient status is observable.
    pub fn request_stop(&mut self, now: SystemTime) {
        self.status = JOB_STATUS_STOPPING.to_string();
        self.secondary_status = JOB_SECONDARY_STATUS_STOPPING.to_string();
        self.last_modified_time = now;
        self.stop_requested_at = Some(now);
    }

    /// The secondary statuses this job HAS BEEN IN, oldest first, each with the instants it
    /// entered and left that status.
    ///
    /// Derived from the job's own stored schedule rather than kept as a second copy of it:
    /// the job was accepted in [`JOB_SECONDARY_STATUS_STARTING`] at its creation, a stop
    /// ends that stretch and opens the `Stopping` one, and the clock-owed move ends that
    /// one and opens `Stopped`. A job nobody stopped has been in exactly one status, which
    /// it is still in and which therefore has no end.
    #[must_use]
    pub fn secondary_status_periods(&self) -> Vec<JobSecondaryStatusPeriod> {
        let mut periods = vec![JobSecondaryStatusPeriod {
            status: JOB_SECONDARY_STATUS_STARTING.to_string(),
            start_time: self.creation_time,
            end_time: self.stop_requested_at,
        }];
        if let Some(requested_at) = self.stop_requested_at {
            periods.push(JobSecondaryStatusPeriod {
                status: JOB_SECONDARY_STATUS_STOPPING.to_string(),
                start_time: requested_at,
                end_time: self.end_time(),
            });
        }
        if let Some(ended_at) = self.end_time() {
            periods.push(JobSecondaryStatusPeriod {
                status: JOB_SECONDARY_STATUS_STOPPED.to_string(),
                start_time: ended_at,
                end_time: None,
            });
        }
        periods
    }
}

impl super::ComAmazonawsSagemakerSagemakerState {
    /// Whether another job fits, i.e. the store is below [`JOB_QUOTA`]. Beside the state
    /// struct's other `*_below_quota` readers.
    pub fn jobs_below_quota(&self) -> bool {
        self.jobs.len() < JOB_QUOTA
    }

    /// The job `name` names when it was created under `category`, or `None` when the
    /// account holds no such job.
    ///
    /// `JobName` is documented unique "within your account and Amazon Web Services
    /// Region", so the NAME is the store's key; every job operation takes the category
    /// beside the name, and a pair naming a job of another category names no job at all.
    pub fn job(&self, category: &str, name: &str) -> Option<&Job> {
        self.jobs
            .get(name)
            .filter(|held| held.category == category)
    }

    /// [`Self::job`] for a caller that has to MOVE the job it names — the stop — resolving
    /// the `(JobCategory, JobName)` pair through the one reading of a job's identity.
    pub fn job_mut(&mut self, category: &str, name: &str) -> Option<&mut Job> {
        self.jobs
            .get_mut(name)
            .filter(|held| held.category == category)
    }

    /// The job `category` / `name` names, with the transition the clock already made due
    /// applied, or `None` when the account holds no such job.
    ///
    /// For a REPORTING operation: a pair no create has written answers `None` rather than
    /// being materialised here. Answers the job beside whether the transition happened on
    /// this call, so the caller can record the state change it materialised.
    pub fn advance_job(
        &mut self,
        category: &str,
        name: &str,
        now: SystemTime,
    ) -> Option<(&Job, bool)> {
        let job = self.job_mut(category, name)?;
        let settled = job.settle_status(now);
        Some((job, settled))
    }

    /// Materialise every job's clock-owed move, answering the ARNs that moved so a listing
    /// can record them.
    ///
    /// A listing reports the status a `DescribeJob` at this same instant reports, which is
    /// what makes its `StatusEquals` filter and its `Status` sort agree with the reader
    /// instead of selecting on a status the job has already left.
    pub fn settle_jobs(&mut self, now: SystemTime) -> Vec<String> {
        self.jobs
            .values_mut()
            .filter_map(|job| job.settle_status(now).then(|| job.arn.clone()))
            .collect()
    }

    /// Every job the account holds under `category`, in the store's one stable order (by
    /// `JobName`), so `ListJobs` has a single result set to filter, sort and paginate over.
    ///
    /// The category is part of a job's identity here for the same reason it is in
    /// [`Self::job`]: `ListJobs` "lists jobs in a specified category", and a job of another
    /// category is not in that listing's result set at all.
    pub fn jobs_in_category<'a>(&'a self, category: &'a str) -> impl Iterator<Item = &'a Job> + 'a {
        self.jobs
            .values()
            .filter(move |held| held.category == category)
    }
}
