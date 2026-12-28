// SPDX-License-Identifier: CC0-1.0

//! The AutoML job V2 slice of this service's state: what `CreateAutoMLJobV2` persists
//! and `DescribeAutoMLJobV2` replays.
//!
//! A child module of [`crate::state`] rather than another map beside it: the record,
//! the constants that bound and word it and the derived `AutoMLProblemTypeConfigName`
//! live here, while the ONE state struct keeps the single
//! [`auto_ml_jobs_v2`](super::ComAmazonawsSagemakerSagemakerState::auto_ml_jobs_v2) map
//! every AutoML operation reads, and [`crate::state`] re-exports this module's items so
//! a handler names them as `crate::state::…` like the rest of the slice.
//!
//! # The job's status is moved by the CLOCK, never by a read
//!
//! AWS returns an accepted AutoML job in the non-terminal `InProgress` status, so
//! leaving it is owed by the clock: the due instant is stored at create time and
//! [`AutoMLJobV2::settle_status`] only materialises what is already due, so a read never
//! changes what a later caller sees and the transient status is observable because the
//! span is never zero.

use std::time::{Duration, SystemTime};

// The modelled shapes this slice keeps, reached through the parent module's import list
// rather than imported again here: `crate::state`'s `use crate::ops::types::{…}` is the
// list every concurrent change to this service edits, so naming these through `super`
// leaves it exactly as it was.
use super::{
    AutoMLComputeConfig, AutoMLDataSplitConfig, AutoMLJobChannel, AutoMLJobObjective,
    AutoMLOutputDataConfig, AutoMLProblemTypeConfig, AutoMLSecurityConfig, ModelDeployConfig, Tag,
};

/// See [`super::MODEL_QUOTA`]. AutoML jobs are not deleted through the API, so this is
/// what bounds the job store: a caller varying `AutoMLJobName` cannot grow it without
/// end.
pub const AUTO_ML_JOB_QUOTA: usize = 1_000;

/// How long after the stage before it the clock owes an AutoML job its next stage of work.
///
/// AWS documents no duration for an Autopilot job, so the span is this emulator's own,
/// compressed and never zero: a caller that describes the job straight after creating it
/// still observes `InProgress`/`Starting`, and one that keeps polling observes each stage of
/// the work in turn before the terminal status. Nothing sleeps: the due instant is stored and
/// materialised by the next call that reads the record.
///
/// It is a SHARE of the window the stages of the work are laid out over
/// ([`super::stage_span`], [`super::WORK_IS_REVEALED_OVER_AT_LEAST`]) rather than a span sized
/// on its own: such a job is one leg of what a client does with it — a flow that fits
/// candidates, registers the best one and hosts it on an endpoint waits out one clock-owed
/// lifecycle after another inside a single budget of its own — so what the schedule is sized
/// against is the WALK, and the stages of the work divide it. What fixes that window is the
/// interval a client looks again on ([`super::CLIENT_LOOKS_AGAIN_EVERY`]): the only way a
/// client learns how far an Autopilot job has got is by POLLING
/// `AutoMLJobSecondaryStatus`, so a window narrower than one of its looks would leave every
/// stage of the work unobservable — the job read accepted and then already terminal.
pub const AUTO_ML_JOB_PHASE_SPAN: Duration =
    super::stage_span(super::WORK_IS_REVEALED_OVER_AT_LEAST, AUTO_ML_JOB_WORK_STAGES);

/// The stages of the WORK an AutoML job here gets through, which the window that work is
/// revealed over ([`super::WORK_IS_REVEALED_OVER_AT_LEAST`]) is shared out between:
/// `AnalyzingData` through `CandidateDefinitionsGenerated` ([`AutoMLRunOutcome::phases`]).
const AUTO_ML_JOB_WORK_STAGES: u32 = 4;

/// The stages of the LONGEST walk an AutoML job here takes: the stages of the work
/// ([`AUTO_ML_JOB_WORK_STAGES`]) and the `Starting` the job is accepted in.
const AUTO_ML_JOB_WALK_STAGES: u32 = AUTO_ML_JOB_WORK_STAGES + 1;

/// How long after `CreateAutoMLJobV2` the clock owes the job's terminal transition.
///
/// The whole of the work: the `Starting` the job is accepted in, then the stages a run gets
/// through ([`AutoMLRunOutcome::phases`]), each owed [`AUTO_ML_JOB_PHASE_SPAN`] after the one
/// before it. This is the span of a run that reads its data, fits and measures its candidates
/// and writes their artifacts — the longest a job here takes — so a caller that waits this
/// long observes a terminal status and a waiter terminates.
///
/// It is the walk's own stages at the span this crate gives one ([`AUTO_ML_JOB_PHASE_SPAN`]), so
/// a client that chains this lifecycle with the ones it feeds reaches the end of the chain
/// inside one budget of its own, and still compressed by orders of magnitude against the real
/// service's.
pub const AUTO_ML_JOB_TERMINAL_AFTER: Duration =
    AUTO_ML_JOB_PHASE_SPAN.saturating_mul(AUTO_ML_JOB_WALK_STAGES);

/// How long after `StopAutoMLJob` the clock owes the job's `Stopping` -> `Stopped` move.
///
/// AWS documents no duration for the stop either, so the span is this emulator's own, on the
/// same terms as every other stop span in this crate
/// ([`super::NOTEBOOK_INSTANCE_STOPPED_AFTER`], [`super::PROCESSING_JOB_STOPS_AFTER`]): never
/// zero, so a caller that describes the job straight after asking it to stop still observes
/// the transient `Stopping`, and one that waits observes `Stopped`, so a waiter terminates.
/// The due instant is stored, never slept on.
pub const AUTO_ML_JOB_STOPPED_AFTER: Duration = Duration::from_millis(300);

/// `AutoMLJobStatus`'s members an AutoML job V2 created here passes through
/// (`smithy_query` shape=AutoMLJobStatus: Completed | InProgress | Failed | Stopped |
/// Stopping).
pub const AUTO_ML_STATUS_IN_PROGRESS: &str = "InProgress";
/// See [`AUTO_ML_STATUS_IN_PROGRESS`]: the status of a job whose run finished.
pub const AUTO_ML_STATUS_COMPLETED: &str = "Completed";
/// See [`AUTO_ML_STATUS_IN_PROGRESS`].
pub const AUTO_ML_STATUS_FAILED: &str = "Failed";
/// See [`AUTO_ML_STATUS_IN_PROGRESS`]: the transient status `StopAutoMLJob` leaves a running
/// job in while SageMaker is shutting its work down.
pub const AUTO_ML_STATUS_STOPPING: &str = "Stopping";
/// See [`AUTO_ML_STATUS_IN_PROGRESS`]: the terminal status the clock owes a job a caller
/// asked to stop.
pub const AUTO_ML_STATUS_STOPPED: &str = "Stopped";
/// `AutoMLJobSecondaryStatus`'s members an AutoML job V2 created here passes through
/// (`smithy_query` shape=AutoMLJobSecondaryStatus), each named once here so no handler
/// compares a bare string literal: the job has started, the data is being analysed, it is
/// being transformed, the model is being tuned, the candidate definitions have been written,
/// and then the member that goes with the job's terminal status.
pub const AUTO_ML_SECONDARY_STATUS_STARTING: &str = "Starting";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`].
pub const AUTO_ML_SECONDARY_STATUS_ANALYZING_DATA: &str = "AnalyzingData";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`].
pub const AUTO_ML_SECONDARY_STATUS_FEATURE_ENGINEERING: &str = "FeatureEngineering";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`].
pub const AUTO_ML_SECONDARY_STATUS_MODEL_TUNING: &str = "ModelTuning";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`].
pub const AUTO_ML_SECONDARY_STATUS_CANDIDATE_DEFINITIONS_GENERATED: &str =
    "CandidateDefinitionsGenerated";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`]: the member that goes with
/// [`AUTO_ML_STATUS_COMPLETED`].
pub const AUTO_ML_SECONDARY_STATUS_COMPLETED: &str = "Completed";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`]: the member that goes with
/// [`AUTO_ML_STATUS_FAILED`].
pub const AUTO_ML_SECONDARY_STATUS_FAILED: &str = "Failed";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`]: the member that goes with
/// [`AUTO_ML_STATUS_STOPPING`].
pub const AUTO_ML_SECONDARY_STATUS_STOPPING: &str = "Stopping";
/// See [`AUTO_ML_SECONDARY_STATUS_STARTING`]: the member that goes with
/// [`AUTO_ML_STATUS_STOPPED`].
pub const AUTO_ML_SECONDARY_STATUS_STOPPED: &str = "Stopped";

/// How SageMaker states that an AutoML job has no run left to stop: the name AS THE CALLER
/// SENT IT, in the sentence recorded for this resource.
///
/// A job the service is already stopping and a job that has reached a status nothing leaves on
/// its own are the same answer — there is no running job for this call to act on — so the
/// sentence names neither the status the job is in nor which of the two conditions held, the
/// way this service's other stop words that fact ([`super::tuning_job_not_stoppable`]).
/// `StopAutoMLJob` models only `ResourceNotFound` and the job IS found, so the refusal is a
/// 400 `ValidationException` carrying this sentence, whose only variable part is the
/// `AutoMLJobName` the request sent.
#[must_use]
pub fn auto_ml_job_not_stoppable(name: &str) -> String {
    format!(
        "You can't stop the {name} AutoML job because it has already reached a terminal state."
    )
}

/// How an operation that cannot resolve the AutoML job a request names states it: the
/// sentence SageMaker words for this resource, with the `AutoMLJobName` the request carried
/// interpolated and nothing else varying.
///
/// An AutoML job is addressed by NAME and by nothing else, so the sentence names the
/// identifier the REQUEST sent, unquoted — never an ARN this service synthesised from it,
/// which is a value the caller never supplied. Stated once here so every operation of this
/// resource words the same fact the same way.
#[must_use]
pub fn auto_ml_job_not_found(name: &str) -> String {
    format!("Amazon SageMaker can't find an AutoML job called {name}.")
}

/// `FailureReason` of an AutoML job V2 whose run never reported at all — the request that
/// started it did not get to the end of its own handler, so nothing is known about the work.
///
/// The class AWS reports for a failure on its own side rather than in the caller's
/// configuration, so a client classifies it as retryable. A run that DID report says what it
/// found instead (see [`super::auto_ml_run`]).
pub const AUTO_ML_INTERNAL_FAILURE_REASON: &str = super::INTERNAL_FAILURE_REASON;

/// An AutoML job V2 created by `CreateAutoMLJobV2`, as `DescribeAutoMLJobV2` replays it.
///
/// Every request member the job was created with is kept, so the describe replays what
/// was stored rather than a reconstruction, and `terminal_at` is the instant the clock
/// owes the move out of `InProgress` — into the status the job's own RUN reported.
#[derive(Debug, Clone)]
pub struct AutoMLJobV2 {
    /// The name as the caller spelled it. The lookup key is
    /// [`super::entity_key`]'s case-folded form of it.
    pub name: String,
    pub arn: String,
    pub input_data_config: Vec<AutoMLJobChannel>,
    pub output_data_config: AutoMLOutputDataConfig,
    pub problem_type_config: AutoMLProblemTypeConfig,
    pub role_arn: String,
    pub objective: Option<AutoMLJobObjective>,
    pub model_deploy_config: Option<ModelDeployConfig>,
    pub data_split_config: Option<AutoMLDataSplitConfig>,
    pub security_config: Option<AutoMLSecurityConfig>,
    pub compute_config: Option<AutoMLComputeConfig>,
    pub tags: Vec<Tag>,
    /// An `AutoMLJobStatus` value.
    pub status: String,
    /// An `AutoMLJobSecondaryStatus` value.
    pub secondary_status: String,
    pub failure_reason: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub end_time: Option<SystemTime>,
    pub terminal_at: SystemTime,
    /// The instant the clock owes the `Stopping` -> `Stopped` transition a `StopAutoMLJob`
    /// asked for, and `None` while no stop is in flight. Kept beside `terminal_at` rather
    /// than replacing it, so the instant the job's own work was owed is not lost when a
    /// caller stops it.
    pub stopped_at: Option<SystemTime>,
    /// What the job's RUN reported ([`super::run_auto_ml_job_v2`]), recorded by the create
    /// that started it and revealed by the clock ([`Self::settle_status`]). `None` while the
    /// run has not reported.
    pub run: Option<super::AutoMLRunOutcome>,
    /// The objects the job's run built for its output location, waiting for the stage of the
    /// work that writes them ([`Self::claim_due_output`]).
    ///
    /// Empty for a job whose run has not reported, for one whose output has already been
    /// written, and for a job whose run the caller abandoned ([`Self::request_stop`]).
    pub pending_output: Vec<super::PendingArtifact>,
    /// The `AutoMLJobSecondaryStatus` stages this job's work passes through, in order and each
    /// with the instant the job enters it: `Starting` from the create, then the stages the run
    /// reported, laid out over the span the clock gives the work. Stored, never slept on.
    pub phases: Vec<AutoMLPhase>,
    /// How many of [`Self::phases`] the clock has already materialised — at least the
    /// `Starting` the job was accepted in, so a read never reports a stage that is not due yet
    /// and never un-reports one that is.
    pub entered: usize,
}

/// One stage of an AutoML job's work: the `AutoMLJobSecondaryStatus` member the job is in and
/// the instant it enters it.
#[derive(Debug, Clone)]
pub struct AutoMLPhase {
    /// An `AutoMLJobSecondaryStatus` member.
    pub status: String,
    /// When the job enters it — stored, and materialised by [`AutoMLJobV2::settle_status`]
    /// once it comes due.
    pub starts_at: SystemTime,
}

impl AutoMLJobV2 {
    /// Materialise the move out of `InProgress` the clock already owes.
    ///
    /// The one write a reporting operation may make: the transition was due at `terminal_at`
    /// whether or not anybody described the job, so the observer makes no difference to the
    /// result. `LastModifiedTime` and `EndTime` move to the instant the transition was due,
    /// not to "now", so both stay stable across later reads.
    ///
    /// The terminal status is the one the job's own RUN reported ([`Self::run`]) — `Completed`
    /// with the candidates it fitted and the notebooks it wrote, or `Failed` with the
    /// condition that stopped it. A job whose run has NOT reported yet is not settled at all,
    /// whatever the clock says: the terminal status IS the run's, and [`Self::record_run`]
    /// pushes the due instant out to the moment it reports, so no reader can turn a run that
    /// is still going into a failure.
    ///
    /// A job a caller ASKED to stop is on its own schedule: the run's outcome is no longer
    /// what the job settles into, so the only transition owed is `Stopping` -> `Stopped`, at
    /// the instant the stop recorded ([`Self::request_stop`]).
    ///
    /// The stages of the work the clock has already made due are materialised on the same
    /// terms, in the order the run went through them, so a caller polling a running job
    /// observes the analysis, the feature engineering and the tuning before the terminal
    /// status and never a stage out of order.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == AUTO_ML_STATUS_STOPPING {
            let Some(due) = self.stopped_at.filter(|due| now >= *due) else {
                return false;
            };
            self.status = AUTO_ML_STATUS_STOPPED.to_string();
            self.secondary_status = AUTO_ML_SECONDARY_STATUS_STOPPED.to_string();
            self.stopped_at = None;
            self.last_modified_time = due;
            self.end_time = Some(due);
            return true;
        }
        if self.status != AUTO_ML_STATUS_IN_PROGRESS {
            return false;
        }
        let moved = self.enter_phases_due(now.min(self.terminal_at));
        if now < self.terminal_at {
            return moved;
        }
        match self.run.as_ref() {
            Some(super::AutoMLRunOutcome::Completed(_)) => {
                self.status = AUTO_ML_STATUS_COMPLETED.to_string();
                self.secondary_status = AUTO_ML_SECONDARY_STATUS_COMPLETED.to_string();
            }
            Some(super::AutoMLRunOutcome::Failed { reason, .. }) => {
                self.status = AUTO_ML_STATUS_FAILED.to_string();
                self.secondary_status = AUTO_ML_SECONDARY_STATUS_FAILED.to_string();
                self.failure_reason = Some(reason.clone());
            }
            // The run has not reported: nothing is owed until it does.
            None => return moved,
        }
        self.entered = self.phases.len();
        self.last_modified_time = self.terminal_at;
        self.end_time = Some(self.terminal_at);
        true
    }

    /// Materialise every stage of the work the clock has made due by `now`, in order.
    ///
    /// Answers whether any of them moved on this call.
    fn enter_phases_due(&mut self, now: SystemTime) -> bool {
        let mut moved = false;
        while let Some(phase) = self
            .phases
            .get(self.entered)
            .filter(|phase| phase.starts_at <= now)
            .cloned()
        {
            self.secondary_status = phase.status;
            self.last_modified_time = phase.starts_at;
            self.entered += 1;
            moved = true;
        }
        moved
    }

    /// Record what the job's RUN reported, `at` the instant it reported.
    ///
    /// The stages the run went through and the terminal status that follows them are laid out
    /// from the instant the run REPORTED ([`super::stage_due_after`]), each owed
    /// [`AUTO_ML_JOB_PHASE_SPAN`] after the one before it: the run is performed inside the
    /// create that accepted the job, so a schedule measured from the creation instant is
    /// already spent by the time that create answers whenever the work took longer than one
    /// span. Measured from the report, a caller that describes the job as soon as its create
    /// answers observes `InProgress` with no stage begun, and one that keeps polling observes
    /// each stage in the order the run performed them before the terminal status — however
    /// long that work took. The status the clock then materialises is always the one the run
    /// produced.
    pub fn record_run(&mut self, outcome: super::AutoMLRunOutcome, at: SystemTime) {
        let mut outcome = outcome;
        // What the run built for the job's output location never stays on the outcome the job
        // keeps: it is HELD for the stage that writes it while the job is still running, and
        // dropped for a job the caller has already asked to stop, because that stop abandons
        // the run — so nothing no caller can reach is retained.
        let produced = outcome.take_output();
        if self.status == AUTO_ML_STATUS_IN_PROGRESS {
            let reached = outcome.phases().to_vec();
            for (index, status) in reached.iter().enumerate() {
                self.phases.push(AutoMLPhase {
                    status: status.clone(),
                    starts_at: super::stage_due_after(at, AUTO_ML_JOB_PHASE_SPAN, index),
                });
            }
            self.terminal_at = super::stage_due_after(at, AUTO_ML_JOB_PHASE_SPAN, reached.len());
            self.pending_output = produced;
        }
        self.run = Some(outcome);
    }

    /// When the clock owes this job's output its appearance in Amazon S3: the instant the
    /// job's own work ENDS, for a job whose run produced output at all.
    ///
    /// The objects a client learns of are the ones `AutoMLJobArtifacts` and the best
    /// candidate's `ModelDataUrl` name, and this reader reports those only for a job whose work
    /// is over ([`Self::result`]) — so the object and the report that names it appear together,
    /// and a client that polls `AutoMLJobSecondaryStatus` to decide when the job's output
    /// exists never finds it before the job says the stages that produce it are over.
    #[must_use]
    pub fn output_due_at(&self) -> Option<SystemTime> {
        (!self.pending_output.is_empty()).then_some(self.terminal_at)
    }

    /// Take the objects the run built once the stage that publishes them is due, so the caller
    /// can write them ([`super::publish_due_auto_ml_output`]).
    ///
    /// Taking them is what makes the publication happen exactly once, whichever of the armed
    /// instant and a read gets here first. Nothing is taken before the stage is due, and
    /// nothing at all for a job whose run the caller abandoned.
    pub fn claim_due_output(&mut self, now: SystemTime) -> Vec<super::PendingArtifact> {
        if self.output_due_at().is_none_or(|due| now < due) {
            return Vec::new();
        }
        ::std::mem::take(&mut self.pending_output)
    }

    /// Record that the leg of this job's work that writes its output failed, which is the
    /// JOB's own `FailureReason`: the run got as far as the stage that writes the object and
    /// Amazon S3 would not take it, so the job fails there with the stages it did reach.
    ///
    /// Applied only while the job is still running: a job that already reached a terminal
    /// status reached it with what the clock had already materialised, and a job the caller
    /// asked to stop is not failed by work it abandoned.
    pub fn record_output_failure(&mut self, reason: String) {
        if self.status != AUTO_ML_STATUS_IN_PROGRESS {
            return;
        }
        // The stages of the work the run went through, which is every stage the job entered
        // after the `Starting` it was accepted in.
        let reached: Vec<String> = self
            .phases
            .iter()
            .skip(1)
            .map(|phase| phase.status.clone())
            .collect();
        self.pending_output = Vec::new();
        self.run = Some(super::AutoMLRunOutcome::failed_in(reached, reason));
    }

    /// What this job's run FINISHED with, once the clock has materialised its terminal status
    /// — and `None` while the job is still running or its run failed, because a reader reports
    /// a result only once the job holds one.
    #[must_use]
    pub fn result(&self) -> Option<&super::AutoMLRunResult> {
        if self.status != AUTO_ML_STATUS_COMPLETED {
            return None;
        }
        match self.run.as_ref() {
            Some(super::AutoMLRunOutcome::Completed(result)) => Some(result),
            _ => None,
        }
    }

    /// Whether `StopAutoMLJob` has work to shut down, i.e. the job is still running.
    ///
    /// "A method for forcing a running job to shut down" (`StopAutoMLJob`'s own doc): from a
    /// status nothing leaves on its own there is no work left, and a job already `Stopping`
    /// has had its end settled by the stop in flight — the clock owes it `Stopped` and no
    /// further call changes that — so neither is running and neither has anything left to
    /// force down (`smithy_query` shape=AutoMLJobStatus).
    #[must_use]
    pub fn is_stoppable(&self) -> bool {
        self.status == AUTO_ML_STATUS_IN_PROGRESS
    }

    /// Force the job's work to shut down: the status moves to `Stopping` now and the clock
    /// owes `Stopped` [`AUTO_ML_JOB_STOPPED_AFTER`] later, which [`Self::settle_status`]
    /// materialises once it comes due — stored as an instant, never slept on, and never zero,
    /// so a caller that describes the job straight after the stop still observes `Stopping`.
    ///
    /// The walk through the stages of the work ENDS here: a job that was shut down never
    /// reaches the stages it had not entered yet, so none of them is materialised later, and
    /// the status it settles into is the stop's rather than the one its run reported. The
    /// output the run built but the stage that writes it had not published yet is DROPPED
    /// rather than written, because that stage never happens: a job a caller shut down leaves
    /// nothing of its own behind in the output location, so a client that has deleted what it
    /// put there is left with a bucket it can empty.
    pub fn request_stop(&mut self, now: SystemTime) {
        self.pending_output = Vec::new();
        self.status = AUTO_ML_STATUS_STOPPING.to_string();
        self.secondary_status = AUTO_ML_SECONDARY_STATUS_STOPPING.to_string();
        self.entered = self.phases.len();
        self.last_modified_time = now;
        self.stopped_at = Some(now + AUTO_ML_JOB_STOPPED_AFTER);
    }
}

/// The `AutoMLProblemTypeConfig` as the SERVICE resolved it from the one the request carried:
/// the configuration the job actually runs under, which is what `DescribeAutoMLJobV2` reports.
///
/// A configuration member the request left out is not left out of the ANSWER when the service
/// resolved a value for it — the same reading every other create in this crate applies to the
/// members it defaults (a notebook instance's root access, an MLflow app's maintenance window):
/// the resolved value is stored once, at create time, so every later read replays what the job
/// runs under rather than re-deriving it.
///
/// `TabularJobConfig$GenerateCandidateDefinitionsOnly` is the one such member of this union: a
/// boolean switch that "generates possible candidates without training the models", whose OFF
/// position is the only behaviour a job that trained its candidates can have run under, so a
/// request that named no value runs — and reads back — as `false`. Every other member of every
/// member of the union is stored exactly as the request sent it, because the model documents
/// no value the service resolves for it.
#[must_use]
pub fn resolved_problem_type_config(config: AutoMLProblemTypeConfig) -> AutoMLProblemTypeConfig {
    match config {
        AutoMLProblemTypeConfig::TabularJobConfig(mut tabular) => {
            tabular.generate_candidate_definitions_only =
                Some(tabular.generate_candidate_definitions_only.unwrap_or(false));
            AutoMLProblemTypeConfig::TabularJobConfig(tabular)
        }
        other => other,
    }
}

impl super::ComAmazonawsSagemakerSagemakerState {
    /// Whether another AutoML job V2 fits, i.e. the store is below
    /// [`AUTO_ML_JOB_QUOTA`]. Beside the state struct's other `*_below_quota` readers.
    pub fn auto_ml_jobs_v2_below_quota(&self) -> bool {
        self.auto_ml_jobs_v2.len() < AUTO_ML_JOB_QUOTA
    }
}

/// The `AutoMLProblemTypeConfigName` that names which `AutoMLProblemTypeConfig` union
/// member a job was created with (`smithy_query` shape=AutoMLProblemTypeConfigName:
/// ImageClassification | TextClassification | TimeSeriesForecasting | Tabular |
/// TextGeneration). Derived from the stored config, so the two can never disagree.
pub fn auto_ml_problem_type_config_name(config: &AutoMLProblemTypeConfig) -> &'static str {
    match config {
        AutoMLProblemTypeConfig::ImageClassificationJobConfig(_) => "ImageClassification",
        AutoMLProblemTypeConfig::TextClassificationJobConfig(_) => "TextClassification",
        AutoMLProblemTypeConfig::TimeSeriesForecastingJobConfig(_) => "TimeSeriesForecasting",
        AutoMLProblemTypeConfig::TabularJobConfig(_) => "Tabular",
        AutoMLProblemTypeConfig::TextGenerationJobConfig(_) => "TextGeneration",
    }
}
