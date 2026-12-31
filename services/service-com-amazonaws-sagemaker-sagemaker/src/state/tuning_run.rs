// SPDX-License-Identifier: CC0-1.0

//! The SERVER-SIDE RUN of an accepted hyperparameter tuning job: the training jobs it
//! LAUNCHES, the hyperparameter values each of them is given, the objective metric each one
//! is evaluated by, and which of them is the best.
//!
//! # What a tuning job DOES
//!
//! "Hyperparameter tuning uses the value of this metric to evaluate the training jobs it
//! launches, and returns the training job that results in either the highest or lowest value
//! for this metric" (`HyperParameterTuningJobObjective`), bounded by
//! `ResourceLimits$MaxNumberOfTrainingJobs` — "the maximum number of training jobs that a
//! hyperparameter tuning job can launch". So the job's own work is: launch training jobs over
//! the ranges `ParameterRanges` declares, evaluate each one's objective metric, and report the
//! best of them as `BestTrainingJob`.
//!
//! This module performs that work with the SAME training runs a caller's own
//! `CreateTrainingJob` gets ([`super::run_training_job`]): each child is a real training job
//! in this service's store — `DescribeTrainingJob` answers for it, it carries the
//! `TuningJobArn` of the tuning job that launched it, and its own run reads the definition's
//! channels out of Amazon S3, fits a model on them and writes the model artifact under the
//! definition's `OutputDataConfig`. So `BestTrainingJob` names a training job that exists and
//! an artifact that was written, which is what lets a client deploy it.
//!
//! # Which values each child is given
//!
//! The strategy "specifies how hyperparameter tuning chooses the combinations of
//! hyperparameter values to use for the training job it launches"
//! (`HyperParameterTuningJobConfig$Strategy`); it does not fix which point of a range any one
//! job takes. This module samples each declared range at EVENLY SPACED points across the jobs
//! it launches — a single job takes the middle of each range — so every child is a distinct
//! point of the declared search space and the values are the caller's own bounds rather than
//! anything invented. A categorical range is sampled by walking its own values. The static
//! hyperparameters the definition declares are given to every child, as
//! `StaticHyperParameters` documents ("the values of hyperparameters that do not change for
//! the tuning job").
//!
//! # How a child's objective metric is evaluated
//!
//! The objective names the metric the ALGORITHM emits for the run
//! (`HyperParameterTuningJobObjective$MetricName`), and what a run here emits is the error it
//! MEASURED over each channel it read, named for that channel ([`super::run_training_job`]).
//! So a child's objective value is that measurement, taken over the channel the objective
//! metric names when its name names one (`<channel>:<metric>`, the form SageMaker's built-in
//! algorithms emit) and otherwise over the channel the model was fitted on. A child whose run
//! measured nothing at all evaluated no objective metric, which is the `Failed`
//! `ObjectiveStatus` the model carries for exactly that case, and it is not a candidate for
//! the best job.
//!
//! `HyperParameterTuningJobObjective$Type` is "whether to minimize or maximize the objective
//! metric", so the best child is the one with the smallest value under `Minimize` and the
//! largest under `Maximize`.

use super::*;

use crate::ops::types::{
    AlgorithmSpecification, CreateTrainingJobInput, FinalHyperParameterTuningJobObjectiveMetric,
    HyperParameterTrainingJobDefinition, HyperParameterTrainingJobSummary,
    HyperParameterTuningJobObjective, MetricData, ObjectiveStatusCounters, ParameterRanges,
    TrainingJobStatusCounters,
};

/// The most training jobs ONE create launches, across every training job definition the
/// request carries, whatever `ResourceLimits$MaxNumberOfTrainingJobs` asks for.
///
/// An EMULATOR ceiling, not an AWS limit: each child is a real training run that reads its
/// channels and fits a model, and is a stored record besides, so the TOTAL work one create
/// performs is bounded here rather than left to the two factors a request chooses.
pub const MAX_LAUNCHED_TRAINING_JOBS: usize = 4;

/// `ObjectiveStatus`'s member for a child whose "final objective metric for the training job
/// was evaluated by the hyperparameter tuning job and used in the hyperparameter tuning
/// process".
///
/// Named for the tuning job's own enum: an AutoML candidate's objective status is a different
/// member of a different shape ([`super::auto_ml_run::OBJECTIVE_STATUS_SUCCEEDED`]), so the two
/// are not one constant.
pub const TUNING_OBJECTIVE_STATUS_SUCCEEDED: &str = "Succeeded";

/// `ObjectiveStatus`'s member for a child whose final objective metric was NOT evaluated, and
/// so was not used in the tuning process.
pub const TUNING_OBJECTIVE_STATUS_FAILED: &str = "Failed";

/// `HyperParameterTuningJobObjectiveType`'s member asking for the SMALLEST value of the
/// objective metric.
pub const TUNING_OBJECTIVE_MINIMIZE: &str = "Minimize";

/// `HyperParameterTuningJobObjectiveType`'s member asking for the LARGEST value of the
/// objective metric.
pub const TUNING_OBJECTIVE_MAXIMIZE: &str = "Maximize";

/// What fraction of the incumbent objective value a training job has to beat it by to count
/// as an IMPROVEMENT: "training jobs that have failed to improve model performance by 1% or
/// greater over prior training jobs as evaluated against an objective function"
/// (`BestObjectiveNotImproving$MaxNumberOfTrainingJobsNotImproving`), i.e. the same 1% the
/// completion details count against
/// (`HyperParameterTuningJobCompletionDetails$NumberOfTrainingJobsObjectiveNotImproving`).
pub const OBJECTIVE_IMPROVEMENT_FRACTION: f32 = 0.01;

/// `HyperParameterScalingType`'s member for a range whose create stated no scale: "Auto:
/// SageMaker hyperparameter tuning chooses the best scale for the hyperparameter"
/// (`IntegerParameterRange$ScalingType`), which is therefore the scale the service searches
/// such a range on and reports back.
pub const HYPER_PARAMETER_SCALING_TYPE_AUTO: &str = "Auto";

/// What separates the channel a built-in algorithm's metric was measured over from the metric
/// itself, in the metric names such an algorithm emits (`validation:rmse`).
pub(crate) const METRIC_CHANNEL_SEPARATOR: char = ':';

/// What a tuning job's run produced: one summary per training job it launched, and which of
/// them the objective picked.
#[derive(Debug, Clone)]
pub struct TuningRunResult {
    /// One `HyperParameterTrainingJobSummary` per launched training job, in launch order.
    pub children: Vec<HyperParameterTrainingJobSummary>,
    /// Which of [`Self::children`] is `BestTrainingJob`, and `None` when no child evaluated
    /// the objective metric at all.
    pub best: Option<usize>,
    /// The instant the last child's work is over, which is what the tuning job's own terminal
    /// status cannot fall due before.
    pub children_end: SystemTime,
}

impl TuningRunResult {
    /// How many children reached each `TrainingJobStatusCounters` member.
    #[must_use]
    pub fn completed(&self) -> i32 {
        self.counted(TRAINING_STATUS_COMPLETED)
    }

    /// See [`Self::completed`].
    #[must_use]
    pub fn failed(&self) -> i32 {
        self.counted(TRAINING_STATUS_FAILED)
    }

    /// See [`Self::completed`].
    #[must_use]
    pub fn stopped(&self) -> i32 {
        self.counted(TRAINING_STATUS_STOPPED)
    }

    /// How many children evaluated the objective metric, which is
    /// `ObjectiveStatusCounters$Succeeded`.
    #[must_use]
    pub fn objective_succeeded(&self) -> i32 {
        i32::try_from(
            self.children
                .iter()
                .filter(|child| {
                    child.objective_status.as_deref() == Some(TUNING_OBJECTIVE_STATUS_SUCCEEDED)
                })
                .count(),
        )
        .unwrap_or(i32::MAX)
    }

    /// How many children did not, which is `ObjectiveStatusCounters$Failed`.
    #[must_use]
    pub fn objective_failed(&self) -> i32 {
        i32::try_from(self.children.len())
            .unwrap_or(i32::MAX)
            .saturating_sub(self.objective_succeeded())
    }

    /// `BestTrainingJob`: the child the objective picked, when one did.
    #[must_use]
    pub fn best_training_job(&self) -> Option<HyperParameterTrainingJobSummary> {
        self.children.get(self.best?).cloned()
    }

    /// How many of the training jobs this run launched are "not improving (1% or less) as
    /// measured by model performance evaluated against an objective function"
    /// (`HyperParameterTuningJobCompletionDetails$NumberOfTrainingJobsObjectiveNotImproving`).
    ///
    /// Read off the children in LAUNCH order: a child improves when its own objective value
    /// beats the best value any child launched before it reached by more than
    /// [`OBJECTIVE_IMPROVEMENT_FRACTION`] of that value, in the direction the objective asks
    /// for ("whether to minimize or maximize the objective metric"), and every other child —
    /// including one that evaluated no objective metric at all — is counted here. The first
    /// child has nothing to improve on, so it is never counted.
    #[must_use]
    pub fn objective_not_improving(&self) -> i32 {
        children_not_improving(&self.children)
    }

    /// Why the tuning job failed, when every child it launched failed: the reason the first of
    /// them reported, because the tuning job's work IS those training jobs.
    #[must_use]
    pub fn failure_reason(&self) -> Option<String> {
        if self.completed() != 0 {
            return None;
        }
        self.children
            .iter()
            .find_map(|child| child.failure_reason.clone())
    }

    fn counted(&self, status: &str) -> i32 {
        i32::try_from(
            self.children
                .iter()
                .filter(|child| child.training_job_status == status)
                .count(),
        )
        .unwrap_or(i32::MAX)
    }

    /// The seconds the training jobs this run launched are BILLED for: the sum of the spans
    /// each child's own run covered, each rounded UP to whole seconds the way a training job
    /// reports its own billable time (`DescribeTrainingJob$BillableTimeInSeconds`). A child
    /// whose run reported no span contributes nothing.
    #[must_use]
    pub fn billable_time_in_seconds(&self) -> i32 {
        self.children
            .iter()
            .filter_map(|child| {
                Some(whole_seconds_between(
                    child.training_start_time?,
                    child.training_end_time?,
                ))
            })
            .fold(0_i32, i32::saturating_add)
    }
}

/// The span from `from` to `to` as the whole seconds AWS reports a runtime in: rounded UP,
/// and zero for a pair that covers no span at all.
#[must_use]
pub fn whole_seconds_between(
    from: ::aws_smithy_types::DateTime,
    to: ::aws_smithy_types::DateTime,
) -> i32 {
    let nanos = (i128::from(to.secs()) - i128::from(from.secs())) * 1_000_000_000
        + i128::from(to.subsec_nanos())
        - i128::from(from.subsec_nanos());
    let Ok(nanos) = u128::try_from(nanos) else {
        return 0;
    };
    i32::try_from(nanos.div_ceil(1_000_000_000)).unwrap_or(i32::MAX)
}

/// The hyperparameter SageMaker INJECTS into a tuning job's static hyperparameters, so the
/// training container of every child knows which metric it is being tuned on.
///
/// Recorded behaviour, which is where this hyperparameter is stated at all: the describe
/// reports it among `StaticHyperParameters` for a definition whose create carried no such key,
/// and its value is the objective's own `HyperParameterTuningJobObjective$MetricName` — "the
/// name of the metric to use for the objective metric" — which is the metric the container has
/// to emit.
pub const TUNING_OBJECTIVE_METRIC_HYPER_PARAMETER: &str = "_tuning_objective_metric";

/// Fill in what SageMaker itself resolves on a training-job definition when it ACCEPTS the
/// tuning job, so the stored definition is the one the children run and every reader replays
/// one resolution rather than defaulting again:
///
/// * `HyperParameterAlgorithmSpecification$MetricDefinitions` — "the metrics that the
///   algorithm emits": the definition's own set when it states one, and otherwise the set
///   published by the algorithm the definition's training CONTAINER runs
///   ([`super::container_algorithm_metric_definitions`]) — a tuning job has to read its trials'
///   objective metric out of their logs, so the definition it launches trials from carries that
///   algorithm's metrics whichever of its containers the definition trains with, and each child
///   is launched with the same set ([`child_request`]);
/// * `EnableNetworkIsolation`, `EnableInterContainerTrafficEncryption` and
///   `EnableManagedSpotTraining` — each a Boolean the definition either asks for or does not,
///   which the service states as `false` rather than by leaving the member unsaid;
/// * [`TUNING_OBJECTIVE_METRIC_HYPER_PARAMETER`] — injected from the objective this definition
///   is tuned by, which is its own `TuningObjective` when it carries one and the tuning
///   configuration's otherwise. A definition that already names the key keeps its own value.
pub fn materialise_tuning_job_definition(
    definition: &mut HyperParameterTrainingJobDefinition,
    config: &crate::ops::types::HyperParameterTuningJobConfig,
) {
    if let Some(ranges) = definition.hyper_parameter_ranges.as_mut() {
        materialise_parameter_ranges(ranges);
    }
    let specification = &mut definition.algorithm_specification;
    if specification.metric_definitions.is_none() {
        specification.metric_definitions = specification
            .training_image
            .as_deref()
            .and_then(super::container_algorithm_metric_definitions);
    }
    definition.enable_network_isolation =
        Some(definition.enable_network_isolation.unwrap_or(false));
    definition.enable_inter_container_traffic_encryption =
        Some(definition.enable_inter_container_traffic_encryption.unwrap_or(false));
    definition.enable_managed_spot_training =
        Some(definition.enable_managed_spot_training.unwrap_or(false));
    let objective_metric = definition
        .tuning_objective
        .as_ref()
        .or(config.hyper_parameter_tuning_job_objective.as_ref())
        .map(|objective| objective.metric_name.clone());
    if let Some(metric_name) = objective_metric {
        definition
            .static_hyper_parameters
            .get_or_insert_with(HashMap::new)
            .entry(TUNING_OBJECTIVE_METRIC_HYPER_PARAMETER.to_string())
            .or_insert(metric_name);
    }
}

/// `TrainingJobStatusCounters` for a tuning job whose REPORTED run is `run`
/// ([`super::HyperParameterTuningJob::reported_run`]): one counter per status the training
/// jobs it launched reached.
///
/// Nothing is retried here, so a child that failed is counted as the non-retryable error it
/// is, and no child is still in progress once the tuning job's own work is over. A job whose
/// run has not been revealed yet has launched nothing a reader may count, which is every
/// counter at zero.
///
/// Shared by every reader of a tuning job, so one job's counters do not depend on which call
/// reported them.
#[must_use]
pub fn training_job_status_counters(run: Option<&TuningRunResult>) -> TrainingJobStatusCounters {
    TrainingJobStatusCounters {
        completed: Some(run.map_or(0, TuningRunResult::completed)),
        in_progress: Some(0),
        retryable_error: Some(0),
        non_retryable_error: Some(run.map_or(0, TuningRunResult::failed)),
        stopped: Some(run.map_or(0, TuningRunResult::stopped)),
    }
}

/// `ObjectiveStatusCounters` for a tuning job whose REPORTED run is `run`: how many of the
/// training jobs it launched evaluated the objective metric and how many did not.
///
/// None of them is left pending once the tuning job's own work is over. See
/// [`training_job_status_counters`] for why both counter sets live here.
#[must_use]
pub fn objective_status_counters(run: Option<&TuningRunResult>) -> ObjectiveStatusCounters {
    ObjectiveStatusCounters {
        succeeded: Some(run.map_or(0, TuningRunResult::objective_succeeded)),
        pending: Some(0),
        failed: Some(run.map_or(0, TuningRunResult::objective_failed)),
    }
}

/// The SCALE each numeric range of `ranges` is searched on, as the service resolves it when it
/// accepts the tuning job: the scale the range states, and [`HYPER_PARAMETER_SCALING_TYPE_AUTO`]
/// for one that states none — "SageMaker hyperparameter tuning chooses the best scale for the
/// hyperparameter" (`IntegerParameterRange$ScalingType`), so the effective scale of such a range
/// is `Auto` rather than nothing.
///
/// Applied to the integer and the continuous ranges, which are the two kinds that carry a scale
/// at all; a categorical range has no scale to resolve and an `AutoParameters` entry is a hint
/// Autotune turns into a range rather than a range of its own.
pub fn materialise_parameter_ranges(ranges: &mut ParameterRanges) {
    for range in ranges.integer_parameter_ranges.iter_mut().flatten() {
        range.scaling_type = Some(
            range
                .scaling_type
                .clone()
                .unwrap_or_else(|| HYPER_PARAMETER_SCALING_TYPE_AUTO.to_string()),
        );
    }
    for range in ranges.continuous_parameter_ranges.iter_mut().flatten() {
        range.scaling_type = Some(
            range
                .scaling_type
                .clone()
                .unwrap_or_else(|| HYPER_PARAMETER_SCALING_TYPE_AUTO.to_string()),
        );
    }
}

/// Fill in what SageMaker itself resolves on a tuning job's CONFIGURATION when it accepts the
/// job, so the stored configuration is the one the search runs over and every reader replays
/// one resolution: the scale of every range the configuration searches
/// ([`materialise_parameter_ranges`]).
///
/// The companion of [`materialise_tuning_job_definition`], which resolves the same scales on
/// the ranges a training-job definition carries, so a search space reports its scales wherever
/// the request declared it.
pub fn materialise_tuning_job_config(config: &mut crate::ops::types::HyperParameterTuningJobConfig) {
    if let Some(ranges) = config.parameter_ranges.as_mut() {
        materialise_parameter_ranges(ranges);
    }
}

/// `HyperParameterTuningJobCompletionDetails` for a tuning job whose REPORTED run is `run`:
/// "a structure that contains runtime information about both current and completed
/// hyperparameter tuning jobs", which here is how many of the training jobs the job has
/// launched are not improving model performance
/// ([`TuningRunResult::objective_not_improving`]).
///
/// Reported for a job in any status, because the structure reports on a CURRENT job as well as
/// on a completed one: a job whose run the clock has not revealed yet has launched nothing that
/// could have improved on anything, which is a count of zero.
///
/// `ConvergenceDetectedTime` is absent: it is the instant automatic model tuning "detected
/// model convergence, as defined by a lack of significant improvement over time based on
/// criteria developed over a wide range of diverse benchmarking tests", and nothing here
/// detects convergence, so no such instant exists to report.
#[must_use]
pub fn tuning_job_completion_details(
    run: Option<&TuningRunResult>,
) -> crate::ops::types::HyperParameterTuningJobCompletionDetails {
    crate::ops::types::HyperParameterTuningJobCompletionDetails {
        number_of_training_jobs_objective_not_improving: Some(
            run.map_or(0, TuningRunResult::objective_not_improving),
        ),
        convergence_detected_time: None,
    }
}

/// Why a tuning job the service ran to the end is OVER, as a read reports it beside the
/// completion details.
///
/// A tuning job's own work is the training jobs it launches, bounded by "the maximum number of
/// training jobs that a hyperparameter tuning job can launch"
/// (`ResourceLimits$MaxNumberOfTrainingJobs`), so a job nobody stopped and whose children did
/// not all fail is over exactly because every training job it was allowed to launch has been
/// launched and has reported.
pub const TUNING_COMPLETION_MAX_TRAINING_JOBS_REACHED: &str = "MaxNumberOfTrainingJobsReached";

/// Why the tuning job in `status` completed, when its status is one a completion reason
/// belongs to.
///
/// Only a job that ran to the end has one: a job still in progress is not over, a stopped job
/// is over because the caller asked for it and a failed job reports its `FailureReason`
/// instead, so neither carries a completion reason.
#[must_use]
pub fn tuning_job_completion_reason(status: &str, run: Option<&TuningRunResult>) -> Option<String> {
    (status == STATUS_COMPLETED && run.is_some())
        .then(|| TUNING_COMPLETION_MAX_TRAINING_JOBS_REACHED.to_string())
}

/// How many of `children` did not improve model performance over the ones launched before
/// them, which is what [`TuningRunResult::objective_not_improving`] reports; see that method
/// for the reading. Taken over a SLICE so the count can also be weighed over the children a
/// still-running job has launched so far ([`tuning_completion_criteria_met`]).
#[must_use]
pub fn children_not_improving(children: &[HyperParameterTrainingJobSummary]) -> i32 {
    let mut best: Option<f32> = None;
    let mut not_improving: usize = 0;
    for child in children {
        let evaluated = child
            .final_hyper_parameter_tuning_job_objective_metric
            .as_ref();
        let Some(metric) = evaluated else {
            not_improving += 1;
            continue;
        };
        let minimize = metric.r#type.as_deref() != Some(TUNING_OBJECTIVE_MAXIMIZE);
        let value = metric.value;
        match best {
            None => best = Some(value),
            Some(incumbent) => {
                let margin = incumbent.abs() * OBJECTIVE_IMPROVEMENT_FRACTION;
                let improved = if minimize {
                    value < incumbent - margin
                } else {
                    value > incumbent + margin
                };
                if improved {
                    best = Some(value);
                } else {
                    not_improving += 1;
                    if (minimize && value < incumbent) || (!minimize && value > incumbent) {
                        best = Some(value);
                    }
                }
            }
        }
    }
    i32::try_from(not_improving).unwrap_or(i32::MAX)
}

/// Whether the completion criteria the tuning job's configuration declares are ALREADY
/// satisfied by the training jobs it has launched, in which case it launches no more of them.
///
/// "The job completion criteria" (`TuningJobCompletionCriteria`) are what ends the search
/// before the budget `ResourceLimits$MaxNumberOfTrainingJobs` allows has been spent, so they
/// are weighed over the trials that have been SCORED, in launch order:
///
/// * `TargetObjectiveMetricValue` — "the value of the objective metric" — is met once a trial's
///   own `FinalHyperParameterTuningJobObjectiveMetric` is at least as good as it in the
///   direction `HyperParameterTuningJobObjective$Type` asks for ("whether to minimize or
///   maximize the objective metric"): at most the target under `Minimize`, at least it under
///   `Maximize` ([`target_objective_reached`]);
/// * `BestObjectiveNotImproving$MaxNumberOfTrainingJobsNotImproving` — "the number of training
///   jobs that have failed to improve model performance by 1% or greater over prior training
///   jobs as evaluated against an objective function" — is met once that many of the trials
///   launched so far are counted as not improving ([`children_not_improving`]).
///
/// `ConvergenceDetected` asks for the job to end "once AMT has detected that the job has
/// converged", and nothing here detects convergence ([`tuning_job_completion_details`] says so
/// of the instant it would report), so it ends no job.
#[must_use]
pub fn tuning_completion_criteria_met(
    criteria: Option<&crate::ops::types::TuningJobCompletionCriteria>,
    children: &[HyperParameterTrainingJobSummary],
) -> bool {
    let Some(criteria) = criteria else {
        return false;
    };
    if let Some(target) = criteria.target_objective_metric_value {
        if children
            .iter()
            .any(|child| target_objective_reached(child, target))
        {
            return true;
        }
    }
    let not_improving = criteria
        .best_objective_not_improving
        .as_ref()
        .and_then(|flag| flag.max_number_of_training_jobs_not_improving);
    if let Some(limit) = not_improving {
        if limit > 0 && children_not_improving(children) >= limit {
            return true;
        }
    }
    false
}

/// Whether one trial's objective metric is at least as good as `target` in the direction the
/// objective that trial was evaluated by asks for.
///
/// A trial that evaluated no objective metric reached no target: there is no value to compare,
/// which is also the `Failed` `ObjectiveStatus` such a trial carries.
#[must_use]
pub fn target_objective_reached(child: &HyperParameterTrainingJobSummary, target: f32) -> bool {
    let Some(metric) = child
        .final_hyper_parameter_tuning_job_objective_metric
        .as_ref()
    else {
        return false;
    };
    if metric.r#type.as_deref() == Some(TUNING_OBJECTIVE_MAXIMIZE) {
        metric.value >= target
    } else {
        metric.value <= target
    }
}

/// One training job a tuning job is about to launch: the request it is created with and the
/// hyperparameter values the search picked for it.
#[derive(Debug, Clone)]
pub struct LaunchedTrainingJob {
    /// The `CreateTrainingJobInput` the child is stored and run from.
    pub request: CreateTrainingJobInput,
    /// `HyperParameterTrainingJobSummary$TrainingJobDefinitionName`, when the definition
    /// carried one.
    pub definition_name: Option<String>,
    /// "A list of the hyperparameters for which you specified ranges to search"
    /// (`TunedHyperParameters`): the values the search picked, without the static ones.
    pub tuned: HashMap<String, String>,
    /// The objective this child is evaluated by, which is the definition's own when it carries
    /// one and the tuning configuration's otherwise.
    pub objective: Option<HyperParameterTuningJobObjective>,
}

/// Every training job the tuning job `tuning_name` launches, in launch order.
///
/// The definitions are the request's: `TrainingJobDefinition` when it carries one, and every
/// entry of `TrainingJobDefinitions` otherwise — the two ways one request declares what its
/// children run. How many children each definition asks for is
/// `ResourceLimits$MaxNumberOfTrainingJobs`, and never fewer than one: a tuning job that
/// launched nothing would have nothing to pick a best job from.
///
/// [`MAX_LAUNCHED_TRAINING_JOBS`] bounds the TOTAL this one create performs — across every
/// definition the request carries, not per definition — because each child is a real training
/// run and a stored record: the request chooses neither factor of that product.
#[must_use]
pub fn launched_training_jobs(
    tuning_name: &str,
    config: &crate::ops::types::HyperParameterTuningJobConfig,
    definitions: &[&HyperParameterTrainingJobDefinition],
) -> Vec<LaunchedTrainingJob> {
    let jobs = config
        .resource_limits
        .max_number_of_training_jobs
        .and_then(|asked| usize::try_from(asked).ok())
        .unwrap_or(1)
        .clamp(1, MAX_LAUNCHED_TRAINING_JOBS);
    let mut launched: Vec<LaunchedTrainingJob> = Vec::new();
    for definition in definitions {
        for index in 0..jobs {
            // The total, not the per-definition count: once this create has laid out as many
            // children as it may perform, no definition adds another.
            if launched.len() >= MAX_LAUNCHED_TRAINING_JOBS {
                return launched;
            }
            let name = child_training_job_name(tuning_name, launched.len());
            let ranges = definition
                .hyper_parameter_ranges
                .as_ref()
                .or(config.parameter_ranges.as_ref());
            let tuned = sampled_hyper_parameters(ranges, index, jobs);
            let mut hyper_parameters: HashMap<String, String> =
                definition.static_hyper_parameters.clone().unwrap_or_default();
            hyper_parameters.extend(tuned.iter().map(|(name, value)| (name.clone(), value.clone())));
            launched.push(LaunchedTrainingJob {
                request: child_request(&name, definition, hyper_parameters),
                definition_name: definition.definition_name.clone(),
                tuned,
                objective: definition
                    .tuning_objective
                    .clone()
                    .or_else(|| config.hyper_parameter_tuning_job_objective.clone()),
            });
        }
    }
    launched
}

/// The name one launched training job is created under: the tuning job's own name, the child's
/// position in the launch order and an opaque suffix, which is the form SageMaker names the
/// training jobs a tuning job launches in.
///
/// `HyperParameterTuningJobName` is modelled `len 1..32` and `TrainingJobName` `len 1..63`, so
/// the composed name is inside the name a training job may carry.
#[must_use]
pub fn child_training_job_name(tuning_name: &str, index: usize) -> String {
    let suffix = mint_opaque_resource_id();
    let suffix = suffix.get(..8).unwrap_or(&suffix);
    format!("{tuning_name}-{:03}-{suffix}", index + 1)
}

/// The `CreateTrainingJobInput` one child is created and run from: the definition's own
/// members under the names `CreateTrainingJob` models them with, plus the hyperparameters the
/// search gave this child.
///
/// Every member of a `HyperParameterTrainingJobDefinition` is a `CreateTrainingJob` member of
/// the same name, so the child is the definition rather than a reconstruction of it. The
/// definition's `HyperParameterTuningResourceConfig` — the instance-flexible spelling of the
/// same compute — is read as the `ResourceConfig` the child runs on when the definition
/// declares no `ResourceConfig` of its own.
///
/// What the SERVICE supplies for a member the definition left unsaid is then filled in by the
/// one resolution a caller's own `CreateTrainingJob` goes through
/// ([`super::materialise_training_job`]) — the metric set of the algorithm the child runs, its
/// channels' `CompressionType` and `RecordWrapperType`, its output's `CompressionType` and
/// `KmsKeyId`, and the three `Enable*` switches — because the child IS a training job this
/// service accepted, and `DescribeTrainingJob` reports it exactly like one a caller created.
fn child_request(
    name: &str,
    definition: &HyperParameterTrainingJobDefinition,
    hyper_parameters: HashMap<String, String>,
) -> CreateTrainingJobInput {
    let specification = &definition.algorithm_specification;
    let mut request = CreateTrainingJobInput {
        training_job_name: name.to_string(),
        hyper_parameters: Some(hyper_parameters),
        algorithm_specification: Some(AlgorithmSpecification {
            training_image: specification.training_image.clone(),
            algorithm_name: specification.algorithm_name.clone(),
            training_input_mode: specification.training_input_mode.clone(),
            // The definition's own metric set when it declares one; a definition that declares
            // none is resolved like a caller's own job's specification is, below.
            metric_definitions: specification.metric_definitions.clone(),
            ..AlgorithmSpecification::default()
        }),
        role_arn: definition.role_arn.clone(),
        input_data_config: definition.input_data_config.clone(),
        output_data_config: definition.output_data_config.clone(),
        resource_config: definition
            .resource_config
            .clone()
            .or_else(|| tuning_resource_config(definition)),
        vpc_config: definition.vpc_config.clone(),
        stopping_condition: Some(definition.stopping_condition.clone()),
        enable_network_isolation: definition.enable_network_isolation,
        enable_inter_container_traffic_encryption: definition
            .enable_inter_container_traffic_encryption,
        enable_managed_spot_training: definition.enable_managed_spot_training,
        checkpoint_config: definition.checkpoint_config.clone(),
        environment: definition.environment.clone(),
        retry_strategy: definition.retry_strategy.clone(),
        ..CreateTrainingJobInput::default()
    };
    // A definition naming a REGISTERED algorithm is resolved against that algorithm's own
    // declared set where the store can be read (`crate::ops::create_hyper_parameter_tuning_job`),
    // which is why none is passed here.
    super::materialise_training_job(&mut request, None);
    request
}

/// The compute a definition's `HyperParameterTuningResourceConfig` asks for, as the
/// `ResourceConfig` a training job runs on: "the configuration for the hyperparameter tuning
/// resources, including the compute instances and storage volumes, used for training jobs
/// launched by the tuning job", whose instance type and count are the same members.
fn tuning_resource_config(
    definition: &HyperParameterTrainingJobDefinition,
) -> Option<crate::ops::types::ResourceConfig> {
    let asked = definition.hyper_parameter_tuning_resource_config.as_ref()?;
    Some(crate::ops::types::ResourceConfig {
        instance_type: asked.instance_type.clone(),
        instance_count: asked.instance_count,
        volume_size_in_gb: asked.volume_size_in_gb,
        volume_kms_key_id: asked.volume_kms_key_id.clone(),
        ..crate::ops::types::ResourceConfig::default()
    })
}

/// The hyperparameter values the search gives child `index` of `jobs`: each declared range
/// sampled at its own evenly spaced point, as the module docs state.
///
/// Every value is computed with saturating arithmetic and clamped into the range it came from,
/// and a range whose bounds are not a searchable interval — unparseable, not finite, or a
/// minimum past its maximum — contributes nothing: the bounds are a caller's own text, so no
/// magnitude a request can state reaches an unchecked operation here.
#[must_use]
pub fn sampled_hyper_parameters(
    ranges: Option<&ParameterRanges>,
    index: usize,
    jobs: usize,
) -> HashMap<String, String> {
    let mut sampled: HashMap<String, String> = HashMap::new();
    let Some(ranges) = ranges else {
        return sampled;
    };
    // Where in the range this child sits: evenly spaced across the jobs the tuning job runs,
    // and the middle of the range for a tuning job that runs a single one.
    let fraction = if jobs <= 1 {
        0.5
    } else {
        index as f64 / (jobs - 1) as f64
    };
    for range in ranges.integer_parameter_ranges.iter().flatten() {
        let (Ok(low), Ok(high)) = (
            range.min_value.trim().parse::<i64>(),
            range.max_value.trim().parse::<i64>(),
        ) else {
            continue;
        };
        // A range whose minimum exceeds its maximum searches nothing, so nothing is sampled
        // from it; the arithmetic below is saturating besides, so no bound a caller may write
        // can carry the sampled point outside the range it names.
        if low > high {
            continue;
        }
        let span = high.saturating_sub(low) as f64;
        let offset = (span * fraction).round();
        let value = low
            .saturating_add(if offset.is_finite() { offset as i64 } else { 0 })
            .clamp(low, high);
        sampled.insert(range.name.clone(), value.to_string());
    }
    for range in ranges.continuous_parameter_ranges.iter().flatten() {
        let (Ok(low), Ok(high)) = (
            range.min_value.trim().parse::<f64>(),
            range.max_value.trim().parse::<f64>(),
        ) else {
            continue;
        };
        if !low.is_finite() || !high.is_finite() || low > high {
            continue;
        }
        let value = (low + (high - low) * fraction).clamp(low, high);
        sampled.insert(range.name.clone(), value.to_string());
    }
    for range in ranges.categorical_parameter_ranges.iter().flatten() {
        if range.values.is_empty() {
            continue;
        }
        let value = &range.values[index % range.values.len()];
        sampled.insert(range.name.clone(), value.clone());
    }
    sampled
}

/// The objective metric value a child's run evaluated, and `None` when its run measured
/// nothing the objective could be read from.
///
/// The reading the module docs state: the measurement named exactly as the objective names it
/// when the run emitted one, then the measurement over the CHANNEL the objective's name names,
/// and otherwise the measurement over the channel the model was fitted on — which is the first
/// one the run reports.
#[must_use]
pub fn objective_metric_value(metrics: &[MetricData], metric_name: &str) -> Option<f32> {
    let named = |wanted: &str| {
        metrics
            .iter()
            .find(|metric| metric.metric_name.as_deref() == Some(wanted))
            .and_then(|metric| metric.value)
    };
    if let Some(value) = named(metric_name) {
        return Some(value);
    }
    if let Some((channel, _)) = metric_name.split_once(METRIC_CHANNEL_SEPARATOR) {
        let over_channel = metrics
            .iter()
            .find(|metric| {
                metric.metric_name.as_deref().is_some_and(|name| {
                    name.split_once(METRIC_CHANNEL_SEPARATOR)
                        .is_some_and(|(measured, _)| measured == channel)
                })
            })
            .and_then(|metric| metric.value);
        if let Some(value) = over_channel {
            return Some(value);
        }
    }
    metrics.first().and_then(|metric| metric.value)
}

/// The summary of one launched child, as `BestTrainingJob` and the tuning job's counters read
/// it: what the child's own run produced, which is also what `DescribeTrainingJob` reports for
/// it once the clock has settled that job.
#[must_use]
pub fn child_summary(
    launched: &LaunchedTrainingJob,
    tuning_name: &str,
    arn: &str,
    created: SystemTime,
    ends_at: SystemTime,
    outcome: &TrainingRunOutcome,
) -> HyperParameterTrainingJobSummary {
    let objective = launched.objective.as_ref();
    let (status, failure_reason, measured) = match outcome {
        TrainingRunOutcome::Completed { final_metrics, .. } => (
            TRAINING_STATUS_COMPLETED,
            None,
            objective.and_then(|objective| {
                objective_metric_value(final_metrics, &objective.metric_name)
            }),
        ),
        TrainingRunOutcome::Failed { reason, .. } => {
            (TRAINING_STATUS_FAILED, Some(reason.clone()), None)
        }
    };
    HyperParameterTrainingJobSummary {
        training_job_definition_name: launched.definition_name.clone(),
        training_job_name: launched.request.training_job_name.clone(),
        training_job_arn: arn.to_string(),
        tuning_job_name: Some(tuning_name.to_string()),
        creation_time: timestamp(created),
        training_start_time: Some(timestamp(created)),
        training_end_time: Some(timestamp(ends_at)),
        training_job_status: status.to_string(),
        tuned_hyper_parameters: launched.tuned.clone(),
        failure_reason,
        final_hyper_parameter_tuning_job_objective_metric: measured.and_then(|value| {
            objective.map(|objective| FinalHyperParameterTuningJobObjectiveMetric {
                r#type: Some(objective.r#type.clone()),
                metric_name: objective.metric_name.clone(),
                value,
            })
        }),
        objective_status: Some(if measured.is_some() {
            TUNING_OBJECTIVE_STATUS_SUCCEEDED.to_string()
        } else {
            TUNING_OBJECTIVE_STATUS_FAILED.to_string()
        }),
    }
}

/// Which child the objective picks as `BestTrainingJob`: the smallest objective value under
/// `Minimize` and the largest under `Maximize`, over the children that evaluated one at all.
#[must_use]
pub fn best_child(children: &[HyperParameterTrainingJobSummary]) -> Option<usize> {
    let ranked: Vec<(usize, f32, bool)> = children
        .iter()
        .enumerate()
        .filter_map(|(index, child)| {
            let metric = child
                .final_hyper_parameter_tuning_job_objective_metric
                .as_ref()?;
            let minimize = metric.r#type.as_deref() != Some(TUNING_OBJECTIVE_MAXIMIZE);
            Some((index, metric.value, minimize))
        })
        .collect();
    let best = ranked.iter().copied().reduce(|best, candidate| {
        let better = if candidate.2 {
            candidate.1 < best.1
        } else {
            candidate.1 > best.1
        };
        if better {
            candidate
        } else {
            best
        }
    })?;
    Some(best.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A metric the run measured over `channel`.
    fn measured(channel: &str, value: f32) -> MetricData {
        MetricData {
            metric_name: Some(format!("{channel}:rmse")),
            value: Some(value),
            timestamp: None,
        }
    }

    /// RULE: a child's objective value is the measurement the objective names — by its exact
    /// name, then over the channel its name names, and otherwise the measurement over the
    /// channel the model was fitted on.
    ///
    /// The rows differ along the FORM of the objective metric name against the measurements a
    /// run reported.
    #[test]
    fn the_objective_reads_the_measurement_it_names() {
        let metrics = vec![measured("train", 2.0), measured("validation", 1.0)];
        // (case, objective metric name, expected value)
        let rows: [(&str, &str, Option<f32>); 4] = [
            ("the exact name the run emitted", "validation:rmse", Some(1.0)),
            ("another metric of the same channel", "validation:mse", Some(1.0)),
            ("the fitted channel's own metric", "train:rmse", Some(2.0)),
            ("a name naming no channel at all", "objective_loss", Some(2.0)),
        ];
        for (case, metric_name, expected) in rows {
            let value = objective_metric_value(&metrics, metric_name);
            assert_eq!(
                value, expected,
                "case {case:?}: expected {expected:?}, got {value:?}"
            );
        }
        assert_eq!(
            objective_metric_value(&[], "validation:rmse"),
            None,
            "a run that measured nothing evaluates no objective metric"
        );
    }

    /// RULE: the search samples each declared range at evenly spaced points across the jobs
    /// the tuning job launches, and a single job takes the middle of each range.
    #[test]
    fn the_search_samples_the_declared_ranges() {
        let ranges = ParameterRanges {
            integer_parameter_ranges: Some(vec![crate::ops::types::IntegerParameterRange {
                name: "max_depth".to_string(),
                min_value: "2".to_string(),
                max_value: "10".to_string(),
                scaling_type: None,
            }]),
            continuous_parameter_ranges: Some(vec![crate::ops::types::ContinuousParameterRange {
                name: "eta".to_string(),
                min_value: "0".to_string(),
                max_value: "1".to_string(),
                scaling_type: None,
            }]),
            categorical_parameter_ranges: Some(vec![
                crate::ops::types::CategoricalParameterRange {
                    name: "objective".to_string(),
                    values: vec!["reg:squarederror".to_string(), "reg:logistic".to_string()],
                },
            ]),
            auto_parameters: None,
        };

        // (case, index, jobs, expected integer, expected continuous, expected categorical)
        let rows: [(&str, usize, usize, &str, f64, &str); 4] = [
            ("one job takes the middle", 0, 1, "6", 0.5, "reg:squarederror"),
            ("the first of three", 0, 3, "2", 0.0, "reg:squarederror"),
            ("the middle of three", 1, 3, "6", 0.5, "reg:logistic"),
            ("the last of three", 2, 3, "10", 1.0, "reg:squarederror"),
        ];
        for (case, index, jobs, integer, continuous, categorical) in rows {
            let sampled = sampled_hyper_parameters(Some(&ranges), index, jobs);
            assert_eq!(
                sampled.get("max_depth").map(String::as_str),
                Some(integer),
                "case {case:?}: expected max_depth {integer}, got {sampled:?}"
            );
            let eta: f64 = sampled
                .get("eta")
                .and_then(|value| value.parse().ok())
                .unwrap_or(f64::NAN);
            assert!(
                (eta - continuous).abs() < 1e-9,
                "case {case:?}: expected eta {continuous}, got {sampled:?}"
            );
            assert_eq!(
                sampled.get("objective").map(String::as_str),
                Some(categorical),
                "case {case:?}: expected objective {categorical}, got {sampled:?}"
            );
        }
        assert!(
            sampled_hyper_parameters(None, 0, 1).is_empty(),
            "a job searching no range is given no tuned hyperparameter"
        );
    }

    /// RULE: a range whose bounds are not a searchable interval contributes no value, whatever
    /// magnitudes it states — so no request-stated bound reaches an unchecked operation.
    ///
    /// The rows span the forms a caller may write: the extremes of the integer domain, an
    /// inverted range at those extremes, bounds that are not numbers, and a non-finite
    /// continuous bound.
    #[test]
    fn a_range_that_is_no_interval_is_sampled_at_nothing() {
        // (case, minimum, maximum, whether the range is searched at all)
        let rows: [(&str, &str, &str, bool); 6] = [
            ("the whole integer domain", "-9223372036854775808", "9223372036854775807", true),
            ("inverted at the domain's extremes", "9223372036854775807", "-9223372036854775808", false),
            ("inverted by one", "10", "9", false),
            ("a single point", "7", "7", true),
            ("bounds that are not integers", "low", "high", false),
            ("a bound past the integer domain", "0", "99999999999999999999", false),
        ];
        for (case, min_value, max_value, searched) in rows {
            let ranges = ParameterRanges {
                integer_parameter_ranges: Some(vec![crate::ops::types::IntegerParameterRange {
                    name: "depth".to_string(),
                    min_value: min_value.to_string(),
                    max_value: max_value.to_string(),
                    scaling_type: None,
                }]),
                ..ParameterRanges::default()
            };
            for (index, jobs) in [(0, 1), (0, 3), (2, 3)] {
                let sampled = sampled_hyper_parameters(Some(&ranges), index, jobs);
                let value = sampled.get("depth").cloned();
                assert_eq!(
                    value.is_some(),
                    searched,
                    "case {case:?} (child {index} of {jobs}): expected the range to be \
                     {}, got {sampled:?}",
                    if searched { "searched" } else { "skipped" }
                );
                if let (Some(value), Ok(low), Ok(high)) = (
                    value,
                    min_value.parse::<i64>(),
                    max_value.parse::<i64>(),
                ) {
                    let picked: i64 = value.parse().expect("an integer hyperparameter");
                    assert!(
                        (low..=high).contains(&picked),
                        "case {case:?}: the sampled point stays inside the range, got {picked}"
                    );
                }
            }
        }

        let continuous = ParameterRanges {
            continuous_parameter_ranges: Some(vec![crate::ops::types::ContinuousParameterRange {
                name: "eta".to_string(),
                min_value: "NaN".to_string(),
                max_value: "1".to_string(),
                scaling_type: None,
            }]),
            ..ParameterRanges::default()
        };
        assert!(
            sampled_hyper_parameters(Some(&continuous), 0, 2).is_empty(),
            "a continuous range whose bound is not finite is searched at nothing"
        );
    }

    /// RULE: the best child is the one with the smallest objective value under `Minimize` and
    /// the largest under `Maximize`, and a set of children that evaluated none has no best.
    #[test]
    fn the_objective_direction_picks_the_best_child() {
        let summary = |name: &str, value: Option<f32>, direction: &str| {
            HyperParameterTrainingJobSummary {
                training_job_definition_name: None,
                training_job_name: name.to_string(),
                training_job_arn: format!("arn:aws:sagemaker:us-east-1:000000000000:training-job/{name}"),
                tuning_job_name: Some("tune".to_string()),
                creation_time: timestamp(SystemTime::UNIX_EPOCH),
                training_start_time: None,
                training_end_time: None,
                training_job_status: TRAINING_STATUS_COMPLETED.to_string(),
                tuned_hyper_parameters: HashMap::new(),
                failure_reason: None,
                final_hyper_parameter_tuning_job_objective_metric: value.map(|value| {
                    FinalHyperParameterTuningJobObjectiveMetric {
                        r#type: Some(direction.to_string()),
                        metric_name: "validation:rmse".to_string(),
                        value,
                    }
                }),
                objective_status: None,
            }
        };

        for (case, direction, expected) in [
            ("minimize picks the smallest", TUNING_OBJECTIVE_MINIMIZE, Some(1)),
            ("maximize picks the largest", TUNING_OBJECTIVE_MAXIMIZE, Some(2)),
        ] {
            let children = vec![
                summary("a", Some(2.0), direction),
                summary("b", Some(0.5), direction),
                summary("c", Some(3.0), direction),
            ];
            assert_eq!(
                best_child(&children),
                expected,
                "case {case:?}: got {:?}",
                best_child(&children)
            );
        }
        let none = vec![summary("a", None, TUNING_OBJECTIVE_MINIMIZE)];
        assert_eq!(
            best_child(&none),
            None,
            "children that evaluated no objective metric have no best job"
        );
    }

    /// One summary of a launched child evaluated at `value` in `direction`, for the completion
    /// details below.
    fn evaluated(value: Option<f32>, direction: &str) -> HyperParameterTrainingJobSummary {
        HyperParameterTrainingJobSummary {
            training_job_definition_name: None,
            training_job_name: "child".to_string(),
            training_job_arn: "arn:aws:sagemaker:us-east-1:000000000000:training-job/child"
                .to_string(),
            tuning_job_name: Some("tune".to_string()),
            creation_time: timestamp(SystemTime::UNIX_EPOCH),
            training_start_time: None,
            training_end_time: None,
            training_job_status: TRAINING_STATUS_COMPLETED.to_string(),
            tuned_hyper_parameters: HashMap::new(),
            failure_reason: None,
            final_hyper_parameter_tuning_job_objective_metric: value.map(|value| {
                FinalHyperParameterTuningJobObjectiveMetric {
                    r#type: Some(direction.to_string()),
                    metric_name: "validation:rmse".to_string(),
                    value,
                }
            }),
            objective_status: None,
        }
    }

    /// RULE: the completion details count the launched training jobs that did NOT improve model
    /// performance by more than 1% over the best value reached before them, in the direction the
    /// objective asks for; the first child has nothing to improve on and one that evaluated no
    /// objective metric at all improved nothing.
    ///
    /// The rows differ along the objective's direction, the size of the step between children
    /// (past the 1% margin, exactly at it, and backwards), how many children there are and
    /// whether they evaluated the metric.
    #[test]
    fn the_completion_details_count_the_children_that_did_not_improve() {
        // (case, direction, the children's objective values, the count expected)
        let rows: [(&str, &str, Vec<Option<f32>>, i32); 7] = [
            ("one child has nothing to improve on", TUNING_OBJECTIVE_MINIMIZE, vec![Some(1.0)], 0),
            (
                "each child improves by more than 1%",
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(1.0), Some(0.5), Some(0.1)],
                0,
            ),
            (
                "a step of exactly 1% is not an improvement",
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(1.0), Some(0.99)],
                1,
            ),
            (
                "a worse child does not improve",
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(1.0), Some(2.0), Some(3.0)],
                2,
            ),
            (
                "maximize improves upwards",
                TUNING_OBJECTIVE_MAXIMIZE,
                vec![Some(1.0), Some(2.0), Some(2.0)],
                1,
            ),
            (
                "a child that evaluated nothing improves nothing",
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(1.0), None, Some(0.1)],
                1,
            ),
            (
                "no child evaluated the metric at all",
                TUNING_OBJECTIVE_MINIMIZE,
                vec![None, None],
                2,
            ),
        ];
        for (case, direction, values, expected) in rows {
            let run = TuningRunResult {
                children: values
                    .into_iter()
                    .map(|value| evaluated(value, direction))
                    .collect(),
                best: None,
                children_end: SystemTime::UNIX_EPOCH,
            };
            let counted = run.objective_not_improving();
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} children not improving, got {counted}"
            );
            let details = tuning_job_completion_details(Some(&run));
            assert_eq!(
                details.number_of_training_jobs_objective_not_improving,
                Some(expected),
                "case {case:?}: the details report that count, got {details:?}"
            );
        }
        // A job whose run the clock has not revealed yet has launched nothing that could have
        // improved on anything.
        let fresh = tuning_job_completion_details(None);
        assert_eq!(
            fresh.number_of_training_jobs_objective_not_improving,
            Some(0),
            "a job with no revealed run counts no child, got {fresh:?}"
        );
    }

    /// RULE: a tuning job reports WHY it is over only once it ran to the end: the maximum number
    /// of training jobs it was allowed to launch was reached. A job still running, one the
    /// caller stopped and one that failed report no completion reason.
    #[test]
    fn only_a_job_that_ran_to_the_end_reports_a_completion_reason() {
        let run = TuningRunResult {
            children: vec![evaluated(Some(1.0), TUNING_OBJECTIVE_MINIMIZE)],
            best: Some(0),
            children_end: SystemTime::UNIX_EPOCH,
        };
        // (case, the status the job is in, the run a reader reveals, the reason expected)
        let rows: [(&str, &str, Option<&TuningRunResult>, Option<&str>); 6] = [
            (
                "a completed job names why it is over",
                STATUS_COMPLETED,
                Some(&run),
                Some(TUNING_COMPLETION_MAX_TRAINING_JOBS_REACHED),
            ),
            ("a running job is not over", TUNING_STATUS_IN_PROGRESS, None, None),
            (
                "a running job whose children reported is not over either",
                TUNING_STATUS_IN_PROGRESS,
                Some(&run),
                None,
            ),
            ("a job on its way to stopped", TUNING_STATUS_STOPPING, Some(&run), None),
            ("a stopped job is over because it was asked to be", TUNING_STATUS_STOPPED, Some(&run), None),
            ("a failed job reports its failure instead", TUNING_STATUS_FAILED, Some(&run), None),
        ];
        for (case, status, revealed, expected) in rows {
            let reason = tuning_job_completion_reason(status, revealed);
            assert_eq!(
                reason.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {reason:?}"
            );
        }
    }

    /// RULE: every numeric range of a search space is reported with the scale it is searched
    /// on — the one the request stated, and `Auto` where it stated none; a categorical range
    /// carries no scale to resolve.
    ///
    /// The rows differ along the scale stated (each member of `HyperParameterScalingType` and
    /// the absent one) and the kind of range carrying it.
    #[test]
    fn a_range_that_states_no_scale_is_searched_on_auto() {
        // `HyperParameterScalingType`'s own members
        // (`smithy_query(query="shape",shape="HyperParameterScalingType")`), beside the absent
        // member a request may send instead.
        let stated: [Option<&str>; 5] = [
            None,
            Some("Auto"),
            Some("Linear"),
            Some("Logarithmic"),
            Some("ReverseLogarithmic"),
        ];
        for case in stated {
            let mut ranges = ParameterRanges {
                integer_parameter_ranges: Some(vec![crate::ops::types::IntegerParameterRange {
                    name: "max_depth".to_string(),
                    min_value: "1".to_string(),
                    max_value: "9".to_string(),
                    scaling_type: case.map(str::to_string),
                }]),
                continuous_parameter_ranges: Some(vec![
                    crate::ops::types::ContinuousParameterRange {
                        name: "eta".to_string(),
                        min_value: "0.1".to_string(),
                        max_value: "0.9".to_string(),
                        scaling_type: case.map(str::to_string),
                    },
                ]),
                categorical_parameter_ranges: Some(vec![
                    crate::ops::types::CategoricalParameterRange {
                        name: "booster".to_string(),
                        values: vec!["gbtree".to_string()],
                    },
                ]),
                ..ParameterRanges::default()
            };
            materialise_parameter_ranges(&mut ranges);
            let expected = case.unwrap_or(HYPER_PARAMETER_SCALING_TYPE_AUTO);
            let integer = ranges
                .integer_parameter_ranges
                .as_ref()
                .and_then(|ranges| ranges.first())
                .and_then(|range| range.scaling_type.clone());
            assert_eq!(
                integer.as_deref(),
                Some(expected),
                "case {case:?}: the integer range is searched on {expected}, got {integer:?}"
            );
            let continuous = ranges
                .continuous_parameter_ranges
                .as_ref()
                .and_then(|ranges| ranges.first())
                .and_then(|range| range.scaling_type.clone());
            assert_eq!(
                continuous.as_deref(),
                Some(expected),
                "case {case:?}: the continuous range is searched on {expected}, got \
                 {continuous:?}"
            );
            let categorical = ranges
                .categorical_parameter_ranges
                .as_ref()
                .and_then(|ranges| ranges.first())
                .map(|range| range.values.clone());
            assert_eq!(
                categorical,
                Some(vec!["gbtree".to_string()]),
                "case {case:?}: a categorical range is left exactly as sent, got {categorical:?}"
            );
        }
    }

    /// RULE: the completion criteria a tuning job declares are met by the trials it has already
    /// scored — a target objective value reached in the direction the objective asks for, or as
    /// many trials not improving model performance as the criteria allow — and a job whose
    /// criteria are met launches no further training job.
    ///
    /// The rows differ along which criterion is declared, the objective's direction, where the
    /// trials' values sit against the target (past it, exactly on it, short of it), whether a
    /// trial evaluated an objective metric at all, and how many trials have reported.
    #[test]
    fn the_completion_criteria_are_met_by_the_trials_already_scored() {
        /// The criteria naming only a target objective value.
        fn target(value: f32) -> crate::ops::types::TuningJobCompletionCriteria {
            crate::ops::types::TuningJobCompletionCriteria {
                target_objective_metric_value: Some(value),
                ..crate::ops::types::TuningJobCompletionCriteria::default()
            }
        }
        /// The criteria naming only how many trials may fail to improve.
        fn not_improving(jobs: i32) -> crate::ops::types::TuningJobCompletionCriteria {
            crate::ops::types::TuningJobCompletionCriteria {
                best_objective_not_improving: Some(crate::ops::types::BestObjectiveNotImproving {
                    max_number_of_training_jobs_not_improving: Some(jobs),
                }),
                ..crate::ops::types::TuningJobCompletionCriteria::default()
            }
        }

        // (case, the criteria declared, the objective's direction, the trials' values, met)
        type Row = (
            &'static str,
            Option<crate::ops::types::TuningJobCompletionCriteria>,
            &'static str,
            Vec<Option<f32>>,
            bool,
        );
        let rows: [Row; 11] = [
            (
                "no criteria at all",
                None,
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(0.1)],
                false,
            ),
            (
                "criteria naming none of the three",
                Some(crate::ops::types::TuningJobCompletionCriteria::default()),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(0.1)],
                false,
            ),
            (
                "minimize, the first trial is under the target",
                Some(target(0.5)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(0.1)],
                true,
            ),
            (
                "minimize, exactly on the target",
                Some(target(0.5)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(0.5)],
                true,
            ),
            (
                "minimize, every trial short of the target",
                Some(target(0.5)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(0.9), Some(0.6)],
                false,
            ),
            (
                "minimize, a later trial reaches it",
                Some(target(0.5)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(0.9), Some(0.4)],
                true,
            ),
            (
                "maximize, above the target",
                Some(target(0.8)),
                TUNING_OBJECTIVE_MAXIMIZE,
                vec![Some(0.9)],
                true,
            ),
            (
                "maximize, below the target",
                Some(target(0.8)),
                TUNING_OBJECTIVE_MAXIMIZE,
                vec![Some(0.1)],
                false,
            ),
            (
                "a trial that evaluated no objective metric reaches no target",
                Some(target(0.5)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![None, None],
                false,
            ),
            (
                "as many trials not improving as the criteria allow",
                // The model's own floor for this member is three
                // (`MaxNumberOfTrainingJobsNotImproving`, `range min 3`).
                Some(not_improving(3)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(1.0), Some(2.0), Some(3.0), Some(4.0)],
                true,
            ),
            (
                "fewer trials not improving than the criteria allow",
                Some(not_improving(3)),
                TUNING_OBJECTIVE_MINIMIZE,
                vec![Some(1.0), Some(2.0), Some(0.1)],
                false,
            ),
        ];

        for (case, criteria, direction, values, expected) in rows {
            let children: Vec<HyperParameterTrainingJobSummary> = values
                .into_iter()
                .map(|value| evaluated(value, direction))
                .collect();
            let met = tuning_completion_criteria_met(criteria.as_ref(), &children);
            assert_eq!(
                met, expected,
                "case {case:?}: expected the criteria to be {}, got {met} over {children:?}",
                if expected { "met" } else { "unmet" }
            );
        }
    }
}
