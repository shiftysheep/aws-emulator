// SPDX-License-Identifier: CC0-1.0

//! The AI recommendation job slice: what `CreateAIRecommendationJob` writes,
//! `DescribeAIRecommendationJob` replays and `DeleteAIRecommendationJob` releases, beside
//! the AI workload configurations the jobs reference (kept in [`super`], with the rest of
//! the AI-benchmarking control plane).
//!
//! It lives in its own file rather than at the end of [`super`] so this one resource kind
//! reads as one unit: the record, the ARN kind and quota that identify and bound it, the
//! statuses it moves through, the span the clock owes that move at, and the reason a run
//! nothing performed ends with.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    AIRecommendation, AIRecommendationComputeSpec, AIRecommendationPerformanceTarget, Tag,
};

use super::ComAmazonawsSagemakerSagemakerState;

/// The ARN resource kind an AI recommendation job carries, i.e. the `<kind>` in
/// [`super::resource_arn`]. Fixed by `AIRecommendationJobArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:ai-recommendation-job/...`), and
/// named once here so the create, the read and the delete mint and match the same ARN.
pub const AI_RECOMMENDATION_JOB_KIND: &str = "ai-recommendation-job";

/// See [`super::MODEL_QUOTA`]. Bounds the AI recommendation job store the same way, and is
/// what `CreateAIRecommendationJob` answers `ResourceLimitExceeded` past.
pub const AI_RECOMMENDATION_JOB_QUOTA: usize = 1_000;

/// `AIRecommendationJobStatus`'s members this emulator moves a recommendation job
/// through (`smithy_query(query="shape",shape="AIRecommendationJobStatus")` answers
/// `InProgress`, `Completed`, `Failed`, `Stopping` and `Stopped`; `Completed` is not
/// reached, because nothing here analyses a model). A separate set from
/// [`super::AI_BENCHMARK_STATUS_IN_PROGRESS`], which names `AIBenchmarkJobStatus`'s
/// members, so neither enum's members are compared against the other's.
pub const AI_RECOMMENDATION_STATUS_IN_PROGRESS: &str = "InProgress";
/// See [`AI_RECOMMENDATION_STATUS_IN_PROGRESS`].
pub const AI_RECOMMENDATION_STATUS_FAILED: &str = "Failed";
/// See [`AI_RECOMMENDATION_STATUS_IN_PROGRESS`]: the transient status
/// `StopAIRecommendationJob` moves a running job into.
pub const AI_RECOMMENDATION_STATUS_STOPPING: &str = "Stopping";
/// See [`AI_RECOMMENDATION_STATUS_IN_PROGRESS`]: the terminal status the clock owes a
/// job the caller asked to stop.
pub const AI_RECOMMENDATION_STATUS_STOPPED: &str = "Stopped";

/// The lifecycle state a job that has been accepted but whose run has not STARTED is in,
/// as the service that holds the job names it in [`ai_recommendation_job_not_deletable`].
///
/// It is not a member of `AIRecommendationJobStatus`
/// (`smithy_query(query="shape",shape="AIRecommendationJobStatus")` answers `InProgress`,
/// `Completed`, `Failed`, `Stopping` and `Stopped`), whose `InProgress` covers a job that
/// is queued as well as one that is running: the two vocabularies are distinct, so a
/// reported `AIRecommendationJobStatus` is never compared against this value and this
/// value is never reported as one.
pub const AI_RECOMMENDATION_STATE_PENDING: &str = "Pending";

/// How long after `CreateAIRecommendationJob` the clock owes the job's move out of
/// `InProgress` into its terminal status.
///
/// A span chosen by this emulator (AWS documents no duration for a recommendation run),
/// inside the 250–750 ms band the project fixes for a transition the clock owes. It is
/// never zero, so a caller that describes the job straight after creating it still
/// observes `InProgress`, and one that waits observes the terminal status, so a waiter
/// terminates.
pub const AI_RECOMMENDATION_JOB_ENDS_AFTER: Duration = Duration::from_millis(400);

/// How long after `StopAIRecommendationJob` the clock owes the job's `Stopping` ->
/// `Stopped` move.
///
/// Chosen on the same terms as [`AI_RECOMMENDATION_JOB_ENDS_AFTER`] (AWS documents no
/// duration for the stop either) and inside the same band: never zero, so a caller that
/// describes the job straight after asking it to stop still observes the transient
/// `Stopping`, and one that waits observes `Stopped`, so a waiter terminates.
pub const AI_RECOMMENDATION_JOB_STOPS_AFTER: Duration = Duration::from_millis(300);

/// What `OptimizeModel` means when a `CreateAIRecommendationJob` request omits it:
/// "Whether to allow model optimization techniques such as quantization, speculative
/// decoding, and kernel tuning. The default is true."
/// (`smithy_query(query="doc",shape="CreateAIRecommendationJobRequest",member="OptimizeModel")`).
/// The create stores the EFFECTIVE value, so `DescribeAIRecommendationJob`'s
/// "whether model optimization techniques were allowed" reports what the job actually
/// ran under rather than leaving the member absent.
pub const AI_RECOMMENDATION_OPTIMIZE_MODEL_DEFAULT: bool = true;

/// `FailureReason` of a recommendation job whose run nothing could perform here.
///
/// A recommendation job loads the model artifacts, runs the inference framework on each
/// candidate instance type and measures latency, throughput and cost before it can
/// recommend anything. This emulator serves no inference data plane and runs no
/// optimization or benchmarking tool, and the engine contract
/// (`vendor/engine/src/lib.rs`) forbids reporting a status, duration or measurement for
/// work nothing ran — so the run the caller asked for ends in the modelled `Failed`
/// state with this reason, and no `StartTime`, `Completed` status or `Recommendations`
/// list is invented. Everything around the run — accepting the job, resolving its
/// workload configuration, minting its ARN, replaying it, reporting its terminal status,
/// releasing it — is real.
pub const NO_RECOMMENDATION_RUNTIME_REASON: &str =
    "This emulator serves no inference data plane and runs no model optimization or \
     benchmarking tool, so the recommendation job's run was never started";

/// `FailureReason` of a recommendation job the caller asked to stop.
///
/// The stop is not a fault of the job, but the service still records WHY the run ended
/// without a result, and it is the same sentence for every job a caller stops, so it is
/// fixed text with nothing of the request in it. Written where the stop is recorded
/// ([`AIRecommendationJob::request_stop`]), so the reason is reported while the job is
/// stopping and after it has stopped.
pub const AI_RECOMMENDATION_STOPPED_BY_USER_REASON: &str = "Job stopped by user request";

/// Why a reader or the stop could not resolve an AI recommendation job, named
/// once here so `DescribeAIRecommendationJob` and `StopAIRecommendationJob` refuse an
/// unknown name with the same sentence: the AI family's [`super::ai_entity_not_found`],
/// quoting the name the request presented. `DeleteAIRecommendationJob` relays the inner
/// service's rendering of it instead ([`super::ai_entity_not_found_relayed`]).
pub fn ai_recommendation_job_not_found(name: &str) -> String {
    super::ai_entity_not_found(AI_RECOMMENDATION_JOB_ENTITY, name)
}

/// The entity label the AI family's not-found sentence names a recommendation job by — the
/// bare kind, as the service words this one, where its sibling resources are named by their
/// API spelling.
pub const AI_RECOMMENDATION_JOB_ENTITY: &str = "Job";

/// Why a stop of a job that is no longer running is refused, naming the job and the
/// status it had already reached.
///
/// `StopAIRecommendationJob` stops "a running AI recommendation job"
/// (`smithy_query(query="doc",shape="StopAIRecommendationJob")`), so a job that has
/// already reached a status nothing leaves on its own has no run to stop. The operation
/// models only `ResourceNotFound`, and the job IS found, so the refusal is a 400
/// `ValidationException` carrying this sentence.
pub fn ai_recommendation_job_not_running(name: &str, status: &str) -> String {
    format!(
        "The AI recommendation job \"{name}\" is {status} and is not running, so there is \
         nothing to stop."
    )
}

/// Why a delete of a job that is still running is refused, naming the state that stands
/// in the way.
///
/// `DeleteAIRecommendationJob` releases a job, and a job whose run has not finished is
/// still holding the work the caller asked for: SageMaker refuses the delete, names the
/// state the job is in and points at the stop that ends it, rather than destroying a
/// running job. The state is the one the service that holds the job names — see
/// [`AIRecommendationJob::deletion_state`] — not a member of the reported
/// `AIRecommendationJobStatus`. The operation models only `ResourceNotFound`, and the job
/// IS found, so
/// the refusal is a 400 `ValidationException` carrying this sentence.
pub fn ai_recommendation_job_not_deletable(status: &str) -> String {
    format!("Cannot delete job in '{status}' state. Stop the job first.")
}

/// The `AIRecommendationMetric` members recommendations can only be RANKED by, i.e. the
/// ones a `Target` is refused on: "A `Target` on `throughput` or `cost` is rejected there;
/// use `requests-per-second` or `cost-per-million-tokens`"
/// (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Target")`).
pub const AI_RECOMMENDATION_RANKING_ONLY_METRICS: &[&str] = &["cost", "throughput"];

/// The `AIRecommendationMetric` members that exist only as a numeric performance target,
/// so a constraint naming one MUST carry a `Target`: "You can use the last three
/// [`request-latency-ms`, `requests-per-second`, `cost-per-million-tokens`] where numeric
/// performance targets are enabled, and you must set a `Target` on them"
/// (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Metric")`). They
/// are also the metrics a job with no numeric performance target of its own
/// ([`NumericTargetsUnavailable`]) cannot be constrained on at all: "Numeric targets can't
/// be combined with `AdapterSource` (LoRA adapters) yet: such a request with a constraint
/// on another metric is rejected", and on a job benchmarked on a HyperPod cluster "any
/// other numeric performance target is rejected"
/// (`…,member="Target"`). `ttft-ms` is in neither list: it ranks with or without a
/// `Target`.
pub const AI_RECOMMENDATION_TARGET_ONLY_METRICS: &[&str] = &[
    "cost-per-million-tokens",
    "request-latency-ms",
    "requests-per-second",
];

/// The `AIRecommendationMetric` member recommendations are ranked by with or without a
/// `Target`: "`ttft-ms` is in neither list" of the two above
/// ([`AI_RECOMMENDATION_RANKING_ONLY_METRICS`],
/// [`AI_RECOMMENDATION_TARGET_ONLY_METRICS`]), so it is admissible in every context.
const AI_RECOMMENDATION_ALWAYS_METRIC: &str = "ttft-ms";

/// What a `CreateAIRecommendationJob` request names that leaves its constraints NO numeric
/// performance target, i.e. the facts the gating of
/// [`ai_recommendation_admissible_metrics`] reads out of the job.
///
/// A numeric performance target is available only "where numeric performance targets are
/// enabled" (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Metric")`),
/// and the model documents the two job-level facts that disable them, each naming the member
/// it is read from: "Numeric targets can't be combined with `AdapterSource` (LoRA adapters)
/// yet" and "A job with `ComputeSpec.ClusterConfig` (a HyperPod cluster) doesn't support
/// numeric performance targets yet: there a single constraint on `ttft-ms`, `throughput`, or
/// `cost` keeps its `Target` unapplied, as before, and any other numeric performance target is
/// rejected" (`…,member="Target"`). Both leave a constraint the same admissible metrics and
/// the same `Stat` requirement — "on a job with `ComputeSpec.ClusterConfig` (a HyperPod
/// cluster) and on a job with `AdapterSource`, it is required whenever `Target` is set"
/// (`…,member="Stat"`) — so they are ONE fact about the job with two sources, and a refusal
/// names the source it was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericTargetsUnavailable {
    /// The job carries `AdapterSource`, i.e. LoRA adapters.
    AdapterSource,
    /// The job is benchmarked on a HyperPod cluster (`ComputeSpec.ClusterConfig`).
    ClusterConfig,
}

impl NumericTargetsUnavailable {
    /// Which fact of `CreateAIRecommendationJob`'s input leaves its constraints no numeric
    /// performance target, or `None` when they have one.
    ///
    /// Read from the job and never from one constraint: both members are the JOB's, so every
    /// constraint of one request is gated alike.
    pub fn of(has_adapter_source: bool, has_cluster_config: bool) -> Option<Self> {
        if has_adapter_source {
            Some(Self::AdapterSource)
        } else if has_cluster_config {
            Some(Self::ClusterConfig)
        } else {
            None
        }
    }

    /// The member a refusal names this fact by, as the request spells it.
    fn member(self) -> &'static str {
        match self {
            Self::AdapterSource => "AdapterSource",
            Self::ClusterConfig => "ComputeSpec.ClusterConfig",
        }
    }

    /// Why that member leaves no numeric performance target, as a refusal states it.
    fn because(self) -> &'static str {
        match self {
            Self::AdapterSource => "a numeric performance target is not supported with LoRA adapters",
            Self::ClusterConfig => {
                "a job benchmarked on a HyperPod cluster does not support numeric performance \
                 targets"
            }
        }
    }
}

/// The `AIRecommendationMetric` members ONE constraint of a `PerformanceTarget` may name,
/// in the context the request puts that constraint in.
///
/// The member's own doc states the gating: "You can use the last three [`request-latency-ms`,
/// `requests-per-second`, `cost-per-million-tokens`] where numeric performance targets are
/// enabled, and you must set a `Target` on them"
/// (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Metric")`), with
/// "A `Target` on `throughput` or `cost` is rejected there" and "Numeric targets can't be
/// combined with `AdapterSource` (LoRA adapters) yet" (`…,member="Target"`). So WHICH metrics
/// one constraint may name follows from what that constraint IS:
///
/// * a constraint carrying NO `Target` ranks the recommendations by its metric, and a metric
///   a `Target` is required on cannot be named without one: it admits `ttft-ms` and the
///   ranking metrics;
/// * a constraint carrying a `Target`, on a job numeric performance targets are available to,
///   is a numeric performance target, which `throughput` and `cost` are rejected on: it admits
///   `ttft-ms` and the target-only metrics;
/// * on a job that has none ([`NumericTargetsUnavailable`] — one carrying `AdapterSource`, one
///   benchmarked on a HyperPod cluster) no numeric performance target is supported at all, so
///   a constraint there admits the ranking metrics whichever way it is written — a `Target`
///   on one of them is simply not applied.
///
/// This is the set the create ENFORCES
/// ([`ai_recommendation_performance_target_refusal`], which words each of those refusals for
/// a metric the model declares) and the set a refusal of a value OUTSIDE the enum lists, so a
/// client reading the admissible values out of that refusal is told the metrics this request
/// could have named.
pub fn ai_recommendation_admissible_metrics(
    carries_target: bool,
    unavailable: Option<NumericTargetsUnavailable>,
) -> Vec<&'static str> {
    let mut admissible = vec![AI_RECOMMENDATION_ALWAYS_METRIC];
    if carries_target && unavailable.is_none() {
        admissible.extend_from_slice(AI_RECOMMENDATION_TARGET_ONLY_METRICS);
    } else {
        admissible.extend_from_slice(AI_RECOMMENDATION_RANKING_ONLY_METRICS);
    }
    admissible
}

/// Why `CreateAIRecommendationJob` cannot accept this `PerformanceTarget`, or `None` when
/// the service can apply every constraint in it.
///
/// A constraint the service documents as rejected is refused AT CREATE ("A rejection is a
/// 400 at create",
/// `smithy_query(query="doc",shape="AIRecommendationConstraint",member="Target")`) rather
/// than stored and replayed as a target nothing could ever be judged against. The
/// operation models no bad-request error of its own, so the caller sees the 400
/// `ValidationException` this sentence is carried in.
///
/// `unavailable` is what the request names that leaves its constraints no numeric
/// performance target ([`NumericTargetsUnavailable::of`]), which decides which refusals
/// apply: where there is none — a job carrying `AdapterSource`, or one benchmarked on a
/// HyperPod cluster — a constraint on a target-only metric is rejected outright and a
/// `Target` on one of the remaining metrics is kept unapplied, and `Stat` "is required
/// whenever `Target` is set" there
/// (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Stat")`).
pub fn ai_recommendation_performance_target_refusal(
    performance_target: &AIRecommendationPerformanceTarget,
    unavailable: Option<NumericTargetsUnavailable>,
) -> Option<String> {
    let mut numeric_targets = 0usize;
    for (index, constraint) in performance_target.constraints.iter().enumerate() {
        let metric = constraint.metric.as_str();
        let target_only = AI_RECOMMENDATION_TARGET_ONLY_METRICS.contains(&metric);
        let member = format!("PerformanceTarget.Constraints[{index}]");
        if let Some(unavailable) = unavailable {
            if target_only {
                return Some(format!(
                    "{member}.Metric {metric:?} cannot be combined with {}: {}.",
                    unavailable.member(),
                    unavailable.because()
                ));
            }
            if constraint.target.is_some() && constraint.stat.is_none() {
                return Some(format!(
                    "{member}.Stat is required whenever Target is set on a job with {}.",
                    unavailable.member()
                ));
            }
            continue;
        }
        match constraint.target {
            Some(target) => {
                if AI_RECOMMENDATION_RANKING_ONLY_METRICS.contains(&metric) {
                    return Some(format!(
                        "{member}.Target cannot be set on the metric {metric:?}: use \
                         requests-per-second or cost-per-million-tokens instead."
                    ));
                }
                if target <= 0.0 || target.is_nan() {
                    return Some(format!(
                        "{member}.Target must be positive, but it is {target}."
                    ));
                }
                numeric_targets += 1;
            }
            None if target_only => {
                return Some(format!(
                    "{member}.Target must be set on the metric {metric:?}."
                ));
            }
            None => {}
        }
    }
    // "One numeric target is supported for now" — a second one has nothing to rank the
    // recommendations that meet it by, so the request is refused rather than half applied.
    (numeric_targets > 1).then(|| {
        format!(
            "PerformanceTarget.Constraints carries {numeric_targets} constraints with a \
             Target, but one numeric performance target is supported."
        )
    })
}

/// Why `CreateAIRecommendationJob` cannot accept this `ComputeSpec`, or `None` when every
/// instance type it names can be considered.
///
/// `InstanceTypes` admits "up to 3 instance types, each at most once"
/// (`smithy_query(query="doc",shape="AIRecommendationComputeSpec",member="InstanceTypes")`;
/// the count is the modelled `len 0..3`, the uniqueness is not expressible in the model),
/// and an accelerator cap selects the instances it applies to: "Each instance type may
/// appear at most once and, when `InstanceTypes` is set, must be one of them"
/// (`…,shape="AIRecommendationResourceLimits",member="AcceleratorLimits"`). A duplicate or
/// an unselectable cap is refused at create rather than stored as a limit that silently
/// applies to nothing.
pub fn ai_recommendation_compute_spec_refusal(
    compute_spec: &AIRecommendationComputeSpec,
) -> Option<String> {
    let instance_types = compute_spec.instance_types.as_deref().unwrap_or_default();
    let mut considered = BTreeSet::new();
    for instance_type in instance_types {
        if !considered.insert(instance_type.as_str()) {
            return Some(format!(
                "ComputeSpec.InstanceTypes names the instance type {instance_type:?} more \
                 than once: each instance type may appear at most once."
            ));
        }
    }

    let capped = compute_spec
        .resource_limits
        .as_ref()
        .and_then(|limits| limits.accelerator_limits.as_deref())
        .unwrap_or_default();
    let mut selected = BTreeSet::new();
    for limit in capped {
        let instance_type = limit.selector.instance_type.as_str();
        if !selected.insert(instance_type) {
            return Some(format!(
                "ComputeSpec.ResourceLimits.AcceleratorLimits selects the instance type \
                 {instance_type:?} more than once: each instance type may appear at most \
                 once."
            ));
        }
        if !considered.is_empty() && !considered.contains(instance_type) {
            return Some(format!(
                "ComputeSpec.ResourceLimits.AcceleratorLimits selects the instance type \
                 {instance_type:?}, which ComputeSpec.InstanceTypes does not name."
            ));
        }
    }
    None
}

/// An AI recommendation job created by `CreateAIRecommendationJob`, as
/// `DescribeAIRecommendationJob` replays it.
///
/// `ends_at` is the instant the clock owes the move out of `InProgress`; it is stored,
/// never slept on, and materialised by whichever reporting call first runs at or after
/// it (see [`AIRecommendationJob::settle_status`]).
#[derive(Debug, Clone)]
pub struct AIRecommendationJob {
    pub name: String,
    pub arn: String,
    /// The `AIWorkloadConfigIdentifier` the request presented, kept VERBATIM (a bare
    /// name or the configuration's ARN) so the read replays what the caller sent rather
    /// than a form it did not use.
    pub workload_config_identifier: String,
    pub model_source: crate::ops::types::AIModelSource,
    /// What the request's `OutputConfig` carried. `DescribeAIRecommendationJob` reports
    /// it as an `AIRecommendationOutputResult`, whose `S3OutputLocation` is required
    /// while the create's is optional — and `S3Uri`'s modelled pattern admits no empty
    /// value, so `CreateAIRecommendationJob` REFUSES a request that names no output
    /// location (a 400 `ValidationException`) rather than storing a job it could only
    /// report with a value the model forbids. Every stored job therefore carries one.
    pub output_config: crate::ops::types::AIRecommendationOutputConfig,
    pub performance_target: crate::ops::types::AIRecommendationPerformanceTarget,
    pub inference_specification: Option<crate::ops::types::AIRecommendationInferenceSpecification>,
    pub compute_spec: Option<crate::ops::types::AIRecommendationComputeSpec>,
    pub adapter_source: Option<crate::ops::types::AIAdapterSource>,
    /// The EFFECTIVE `OptimizeModel`, i.e. the request's value or
    /// [`AI_RECOMMENDATION_OPTIMIZE_MODEL_DEFAULT`] when it named none.
    pub optimize_model: bool,
    pub role_arn: String,
    pub tags: Vec<Tag>,
    /// The recommendations the job HOLDS, which is what
    /// `DescribeAIRecommendationJob` reports — the empty list while nothing has analysed
    /// the model (see [`NO_RECOMMENDATION_RUNTIME_REASON`]), held directly rather than as
    /// an `Option` so the read reports the collection instead of deciding again whether to
    /// mention it (see the note on an entity's own collections in [`super`]).
    pub recommendations: Vec<AIRecommendation>,
    pub status: String,
    pub failure_reason: Option<String>,
    pub creation_time: SystemTime,
    pub end_time: Option<SystemTime>,
    pub ends_at: SystemTime,
}

impl AIRecommendationJob {
    /// Materialise the move out of a non-terminal status the clock already owes.
    ///
    /// The one write a reporting operation may make, exactly as
    /// [`super::AIBenchmarkJob::settle_status`] does it: the move was due at `ends_at`
    /// whether or not anybody described the job, so the observer makes no difference to
    /// the result, and `EndTime` takes the instant the move was due rather than "now", so
    /// it is stable across later reads.
    ///
    /// A job left to run ends in [`AI_RECOMMENDATION_STATUS_FAILED`] with
    /// [`NO_RECOMMENDATION_RUNTIME_REASON`]: nothing analysed the model, so no
    /// `Completed` status, no `StartTime` and no recommendation is invented for it. A job
    /// the caller asked to stop ends in [`AI_RECOMMENDATION_STATUS_STOPPED`], keeping the
    /// reason the stop recorded ([`AI_RECOMMENDATION_STOPPED_BY_USER_REASON`]).
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if now < self.ends_at {
            return false;
        }
        match self.status.as_str() {
            AI_RECOMMENDATION_STATUS_IN_PROGRESS => {
                self.status = AI_RECOMMENDATION_STATUS_FAILED.to_string();
                self.failure_reason = Some(NO_RECOMMENDATION_RUNTIME_REASON.to_string());
            }
            AI_RECOMMENDATION_STATUS_STOPPING => {
                self.status = AI_RECOMMENDATION_STATUS_STOPPED.to_string();
            }
            // Already terminal: nothing is owed and nothing moves.
            _ => return false,
        }
        // The instant the run ended, which is when the move was due rather than "now", so
        // it is stable across later reads. No start time is recorded beside it: the run
        // never started.
        self.end_time = Some(self.ends_at);
        true
    }

    /// Whether the job has reached a status nothing leaves on its own, i.e. one of
    /// `AIRecommendationJobStatus`'s terminal members.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            AI_RECOMMENDATION_STATUS_FAILED
                | AI_RECOMMENDATION_STATUS_STOPPED
                | super::STATUS_COMPLETED
        )
    }

    /// Whether a stop the caller already asked for is still in flight, i.e. the job sits
    /// in the transient `Stopping` status.
    pub fn is_stopping(&self) -> bool {
        self.status == AI_RECOMMENDATION_STATUS_STOPPING
    }

    /// The lifecycle state [`ai_recommendation_job_not_deletable`] names this job by.
    ///
    /// A stop in flight is the state it names ([`AI_RECOMMENDATION_STATUS_STOPPING`]);
    /// otherwise the job is QUEUED — nothing here analyses a model, so no run of a job in
    /// this store is ever started (which is why it reports no `StartTime` and ends with
    /// [`NO_RECOMMENDATION_RUNTIME_REASON`]), and the state of a job whose run has not
    /// started is [`AI_RECOMMENDATION_STATE_PENDING`].
    pub fn deletion_state(&self) -> &'static str {
        if self.is_stopping() {
            AI_RECOMMENDATION_STATUS_STOPPING
        } else {
            AI_RECOMMENDATION_STATE_PENDING
        }
    }

    /// Record that the caller asked this job to stop: it moves to the transient
    /// `Stopping` now, and the clock owes it `Stopped` at
    /// [`AI_RECOMMENDATION_JOB_STOPS_AFTER`]. The span is never zero, so the transient
    /// status is observable.
    pub fn request_stop(&mut self, now: SystemTime) {
        self.status = AI_RECOMMENDATION_STATUS_STOPPING.to_string();
        // The run is being abandoned on request, so the reason it ended without a result
        // is the stop the caller asked for — replacing whatever reason a previous status
        // carried.
        self.failure_reason = Some(AI_RECOMMENDATION_STOPPED_BY_USER_REASON.to_string());
        self.end_time = None;
        self.ends_at = now + AI_RECOMMENDATION_JOB_STOPS_AFTER;
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another AI recommendation job fits, i.e. the store is below
    /// [`AI_RECOMMENDATION_JOB_QUOTA`].
    pub fn ai_recommendation_jobs_below_quota(&self) -> bool {
        self.ai_recommendation_jobs.len() < AI_RECOMMENDATION_JOB_QUOTA
    }
}
