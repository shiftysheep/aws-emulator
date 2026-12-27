// SPDX-License-Identifier: CC0-1.0

//! The model-COMPILATION slice: the record `CreateCompilationJob` writes,
//! `DescribeCompilationJob` replays and `StopCompilationJob` moves, with the clock spans,
//! statuses and sentences that belong to it.
//!
//! A compilation job "starts a model compilation job" and "saves the resulting model artifacts
//! to an Amazon Simple Storage Service (Amazon S3) bucket that you specify"
//! (`CreateCompilationJob`), so what the record holds is the request it was accepted from, the
//! status the clock moves it through and what its own run produced
//! ([`crate::state::run_compilation_job`]).
//!
//! # The status is moved by the CLOCK, never by a read
//!
//! An accepted job is reported in the first non-terminal member of `CompilationJobStatus`, and
//! every move out of it is owed by the clock: the instants are stored by the create and
//! materialised by whichever reporting call first runs at or after them
//! ([`CompilationJob::settle_status`]), so a read never changes what a later caller sees and
//! each transient status is observable because no span is zero.
//!
//! # The compiled artifact appears with the status that reports it
//!
//! The run is performed inside the create that accepted the job, which is earlier than the
//! instant the job is owed its terminal status. So the archive the run built is HELD on the
//! record ([`CompilationJob::pending_artifact`]) and written when the stage that publishes it
//! falls due ([`crate::state::publish_due_compiled_model`]) — exactly as a training job's
//! artifact is — and a job the caller asked to stop publishes nothing at all, because the stop
//! abandons the run.

use super::*;

use crate::ops::types::{
    DerivedInformation, InputConfig, ModelArtifacts, ModelDigests, NeoVpcConfig, OutputConfig,
    StoppingCondition,
};

/// The ARN resource kind a compilation job carries, i.e. the `<kind>` in
/// [`resource_arn`]: `CompilationJobArn`'s own pattern ends in
/// `:compilation-job/`.
pub const COMPILATION_JOB_ARN_KIND: &str = "compilation-job";

/// See [`MODEL_QUOTA`]: the bound on the compilation-job store, which is what keeps it finite
/// while `DeleteCompilationJob` — the release path AWS documents — is still a scaffold stub.
pub const COMPILATION_JOB_QUOTA: usize = MODEL_QUOTA;

/// `CompilationJobStatus`'s members (`smithy_query(query="shape",shape="CompilationJobStatus")`
/// answers exactly `INPROGRESS`, `COMPLETED`, `FAILED`, `STARTING`, `STOPPING` and `STOPPED`).
/// Named once here so no handler compares a bare string literal.
///
/// `STARTING` is what an accepted job is reported in: the job has been accepted and its
/// compilation has not begun.
pub const COMPILATION_STATUS_STARTING: &str = "STARTING";
/// See [`COMPILATION_STATUS_STARTING`]: the status of a job whose compilation is under way.
pub const COMPILATION_STATUS_IN_PROGRESS: &str = "INPROGRESS";
/// See [`COMPILATION_STATUS_STARTING`]: the status of a job whose compilation finished.
pub const COMPILATION_STATUS_COMPLETED: &str = "COMPLETED";
/// See [`COMPILATION_STATUS_STARTING`]: the status of a job a leg of whose work failed, which
/// reports why in `FailureReason`.
pub const COMPILATION_STATUS_FAILED: &str = "FAILED";
/// See [`COMPILATION_STATUS_STARTING`]: the transient status a job carries from the
/// `StopCompilationJob` call until the clock owes it [`COMPILATION_STATUS_STOPPED`].
pub const COMPILATION_STATUS_STOPPING: &str = "STOPPING";
/// See [`COMPILATION_STATUS_STOPPING`]: the terminal status of a job the caller stopped.
pub const COMPILATION_STATUS_STOPPED: &str = "STOPPED";

/// The stages of the walk a compilation job takes, which
/// [`LIFECYCLE_WALK_SETTLES_AFTER`] is shared out between: the `STARTING` it is accepted in,
/// then the `INPROGRESS` its compilation runs under, and the terminal status that follows them.
const COMPILATION_JOB_WALK_STAGES: u32 = 2;

/// How long after the stage before it the clock owes a compilation job its next status.
///
/// AWS documents no duration for a compilation (there it takes minutes), so the span is this
/// emulator's own: a SHARE of the span this crate gives any clock-owed walk
/// ([`stage_span`], [`LIFECYCLE_WALK_SETTLES_AFTER`]), so a client that chains this
/// lifecycle with the ones it feeds reaches the end of the chain inside one budget of its own.
/// It is never zero, so a caller that describes the job straight after creating it still
/// observes [`COMPILATION_STATUS_STARTING`], and one that keeps reading observes the
/// compilation under way before the terminal status. Nothing sleeps for it: the due instants
/// are stored and materialised by the next call that reads the job.
pub const COMPILATION_JOB_PHASE_SPAN: Duration =
    stage_span(LIFECYCLE_WALK_SETTLES_AFTER, COMPILATION_JOB_WALK_STAGES);

/// How long after `StopCompilationJob` the clock owes the job's `STOPPING` -> `STOPPED` move.
///
/// Chosen on the same terms as [`COMPILATION_JOB_PHASE_SPAN`] and never zero, so a caller that
/// describes the job straight after asking it to stop still observes the transient
/// `STOPPING`, and one that waits observes `STOPPED`, so a waiter terminates.
pub const COMPILATION_JOB_STOPS_AFTER: Duration = COMPILATION_JOB_PHASE_SPAN;

/// The longest the clock-owed schedule of a compilation job's work runs to, from the instant
/// its run reported: what anything waiting for that schedule bounds its wait by, so a clock
/// jump cannot leave it sleeping (see [`publish_compiled_model_when_due`]).
pub const LONGEST_COMPILATION_JOB_SCHEDULE: Duration = LIFECYCLE_WALK_SETTLES_AFTER;

/// The data input configuration a compilation job reports when its request stated none: the
/// empty JSON dictionary, i.e. the "JSON dictionary form" `InputConfig$DataInputConfig`
/// documents, stating no data inputs at all
/// (`smithy_query(query="doc",shape="InputConfig",member="DataInputConfig")`).
pub const EMPTY_DATA_INPUT_CONFIG: &str = "{}";

/// The AWS Lambda target, the one member of `TargetDevice` naming something AWS hosts the
/// compiled model on that the SageMaker AI instance families' prefix does not cover
/// (`smithy_query(query="shape",shape="TargetDevice")` lists it beside them).
const LAMBDA_TARGET_DEVICE: &str = "lambda";

/// What every `TargetDevice` naming a SageMaker AI instance family starts with (`ml_c5`,
/// `ml_inf2`, `ml_trn1` and the rest), as against the edge devices the same enum carries
/// (`jetson_tx2`, `rasp4b`, `coreml` …), which name hardware the compiled model is deployed TO
/// rather than an instance AWS hosts it on.
const CLOUD_INSTANCE_DEVICE_PREFIX: &str = "ml_";

/// How the Amazon ECR repository of a framework's INFERENCE container is spelled, as the
/// registry-path tables of the Deep Learning Containers spell them (`tensorflow-inference`,
/// `pytorch-inference`, `mxnet-inference`), beside the training containers of the same
/// frameworks.
const INFERENCE_CONTAINER_SUFFIX: &str = "-inference";

/// Whether the target a job was compiled FOR is a cloud instance, which is the one case an
/// inference image is reported for ([`CompilationJob::inference_image`]).
///
/// A request names either a target device or a target platform and never both
/// ([`COMPILATION_TARGET_IS_AMBIGUOUS`]), and a target PLATFORM names an operating system and
/// architecture of its own rather than an instance AWS hosts the model on, so only a device of
/// the cloud families answers this.
#[must_use]
fn compiles_for_a_cloud_instance(output: &OutputConfig) -> bool {
    output.target_device.as_deref().is_some_and(|device| {
        device == LAMBDA_TARGET_DEVICE || device.starts_with(CLOUD_INSTANCE_DEVICE_PREFIX)
    })
}

/// The registry path of the container a model trained in `framework` is SERVED by, for a job
/// compiled for a cloud instance, and `None` for a target no such container serves
/// ([`compiles_for_a_cloud_instance`]).
///
/// The repository is the framework's own inference container, as the registry-path tables spell
/// those repositories ([`INFERENCE_CONTAINER_SUFFIX`]); the registry it is reported in is the one
/// whose address this emulator can hand a client — its own ([`super::served_repository_path`]) —
/// because the value is an ADDRESS a client dials for the image rather than a label, and no host
/// of AWS's own registries resolves to anything this process answers. No TAG is named: nothing is
/// pulled for a compiled model, so no version of an image is claimed; what serves the compiled
/// model is the artifact the job's own run wrote.
///
/// Composed on the create's own path and RECORDED on the job ([`CompilationJob::inference_image`]),
/// so every read of the job replays one composition.
pub async fn framework_inference_image<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    framework: &str,
    output: &OutputConfig,
) -> Option<String> {
    if !compiles_for_a_cloud_instance(output) {
        return None;
    }
    let repository = format!("{}{INFERENCE_CONTAINER_SUFFIX}", framework.to_lowercase());
    Some(super::served_repository_path(engine, ctx, region, &repository).await)
}

/// What a compilation job's own RUN produced, recorded by the create that performed it and
/// revealed by the clock ([`CompilationJob::settle_status`]).
#[derive(Debug, Clone)]
pub enum CompilationOutcome {
    /// The compilation produced the artifact at `artifact`, whose stored bytes digest to
    /// `digest` and whose data input configuration the run DERIVED from the model where the
    /// request named none.
    Compiled {
        artifact: String,
        digest: String,
        derived_data_input_config: Option<String>,
    },
    /// A leg of the job's work failed — the model could not be read, it is not an archive, or
    /// the compiled model could not be written — and this is the job's own `FailureReason`.
    Failed { reason: String },
}

impl CompilationOutcome {
    /// Why the job FAILED, and `None` for a run that produced its artifact.
    #[must_use]
    pub fn failure_reason(&self) -> Option<String> {
        match self {
            Self::Compiled { .. } => None,
            Self::Failed { reason } => Some(reason.clone()),
        }
    }
}

/// A compilation job created by `CreateCompilationJob`, as `DescribeCompilationJob` replays
/// it.
///
/// `in_progress_at` and `ends_at` are the instants the clock owes this job its next status;
/// they are stored, never slept on, and materialised by whichever reporting call first runs at
/// or after them ([`CompilationJob::settle_status`]).
#[derive(Debug, Clone)]
pub struct CompilationJob {
    pub name: String,
    pub arn: String,
    pub role_arn: String,
    /// The input configuration the job compiles from: the request's own, or the one the
    /// service DERIVED from the model package a request named instead
    /// ([`compilation_input_from_model_package`]) — which is why
    /// `DescribeCompilationJob$InputConfig` reports one either way.
    pub input_config: InputConfig,
    pub model_package_version_arn: Option<String>,
    pub output_config: OutputConfig,
    pub vpc_config: Option<NeoVpcConfig>,
    pub stopping_condition: StoppingCondition,
    pub tags: Vec<Tag>,
    pub status: String,
    pub failure_reason: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// "The time when the model compilation job started the `COMPILATION` phase"
    /// (`DescribeCompilationJob$CompilationStartTime`): set when the clock moves the job into
    /// [`COMPILATION_STATUS_IN_PROGRESS`], and absent before it.
    pub compilation_start_time: Option<SystemTime>,
    /// "The time when the model compilation job on a compilation job instance ended"
    /// (`DescribeCompilationJob$CompilationEndTime`): the instant the move to a terminal
    /// status was DUE, so it is stable across later reads.
    pub compilation_end_time: Option<SystemTime>,
    /// When the clock owes the `STARTING` -> `INPROGRESS` move.
    pub in_progress_at: SystemTime,
    /// When the clock owes the move out of the job's current non-terminal status into a
    /// terminal one: the compilation's own end, or the `STOPPED` a stop asked for.
    pub ends_at: SystemTime,
    /// What the job's RUN produced ([`CompilationOutcome`]), recorded by the create that
    /// performed it. `None` while that create has not reported at all.
    pub run: Option<CompilationOutcome>,
    /// The compiled model the run built, waiting for the stage that publishes it: claimed and
    /// written exactly once ([`Self::claim_due_artifact`]).
    pub pending_artifact: Option<PendingArtifact>,
    /// "The inference image to use when compiling a model. Specify an image only if the target
    /// device is a cloud instance" (`DescribeCompilationJob$InferenceImage`): the registry path of
    /// the container that SERVES the model this job compiles, composed by the create that
    /// accepted the job ([`framework_inference_image`]) and replayed by every read of it.
    ///
    /// `None` for a job whose target no such container serves — a model compiled for an edge
    /// device or for a target platform runs on that device — and the member is reported either
    /// way, as the artifact and the digest beside it are ([`Self::model_artifacts`]), so a reader
    /// always finds it and the empty value is the service saying there is no image.
    pub inference_image: Option<String>,
}

impl CompilationJob {
    /// Materialise every move out of a non-terminal status the clock already owes.
    ///
    /// This is the one write a reporting operation may make: each move was due at a stored
    /// instant whether or not anybody described the job, so the observer makes no difference
    /// to the result. `LastModifiedTime`, `CompilationStartTime` and `CompilationEndTime` take
    /// the instant the move was due rather than "now", so all three are stable across later
    /// reads.
    ///
    /// A job left to run ends in the status its own run produced ([`Self::run`]):
    /// [`COMPILATION_STATUS_COMPLETED`] for a run that compiled the model, and
    /// [`COMPILATION_STATUS_FAILED`] with that run's reason for one a leg of whose work
    /// failed. A job whose run never reported at all is the server's own failure
    /// ([`INTERNAL_FAILURE_REASON`]). A job the caller asked to stop ends in
    /// [`COMPILATION_STATUS_STOPPED`] with no failure reason: stopping is what the caller
    /// asked for, not a failure.
    ///
    /// Answers whether anything moved on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        let mut moved = false;
        if self.status == COMPILATION_STATUS_STARTING && now >= self.in_progress_at {
            self.status = COMPILATION_STATUS_IN_PROGRESS.to_string();
            self.compilation_start_time = Some(self.in_progress_at);
            self.last_modified_time = self.in_progress_at;
            moved = true;
        }
        if self.status == COMPILATION_STATUS_IN_PROGRESS && now >= self.ends_at {
            // A job whose create never reported an outcome at all is the server's own
            // failure, not a status the compilation produced.
            let failure = match self.run.as_ref() {
                Some(outcome) => outcome.failure_reason(),
                None => Some(INTERNAL_FAILURE_REASON.to_string()),
            };
            match failure {
                Some(reason) => {
                    self.status = COMPILATION_STATUS_FAILED.to_string();
                    self.failure_reason = Some(reason);
                }
                None => self.status = COMPILATION_STATUS_COMPLETED.to_string(),
            }
            self.compilation_end_time = Some(self.ends_at);
            self.last_modified_time = self.ends_at;
            moved = true;
        } else if self.status == COMPILATION_STATUS_STOPPING && now >= self.ends_at {
            self.status = COMPILATION_STATUS_STOPPED.to_string();
            self.compilation_end_time = Some(self.ends_at);
            self.last_modified_time = self.ends_at;
            moved = true;
        }
        moved
    }

    /// Whether the job has reached a status nothing leaves on its own, i.e. one of
    /// `CompilationJobStatus`'s terminal members.
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            COMPILATION_STATUS_COMPLETED | COMPILATION_STATUS_FAILED | COMPILATION_STATUS_STOPPED
        )
    }

    /// Whether a stop the caller already asked for is still in flight, i.e. the job sits in
    /// the transient [`COMPILATION_STATUS_STOPPING`].
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.status == COMPILATION_STATUS_STOPPING
    }

    /// Record what the job's RUN produced, `at` the instant it reported, and hold the archive
    /// it built for the stage that publishes it.
    ///
    /// Every span the clock owes this job is measured from the instant its work REPORTED
    /// ([`stage_due_after`]), so a caller that describes the job as soon as its create answers
    /// observes [`COMPILATION_STATUS_STARTING`] however long that work took. A job the caller
    /// already asked to stop keeps the schedule the stop gave it: the run it abandoned
    /// publishes nothing.
    pub fn record_run(&mut self, outcome: CompilationOutcome, at: SystemTime) {
        if self.status != COMPILATION_STATUS_STARTING {
            return;
        }
        self.in_progress_at = stage_due_after(at, COMPILATION_JOB_PHASE_SPAN, 0);
        self.ends_at = stage_due_after(at, COMPILATION_JOB_PHASE_SPAN, 1);
        self.run = Some(outcome);
    }

    /// Hold the compiled model the run built until the stage that publishes it falls due.
    pub fn hold_artifact(&mut self, artifact: PendingArtifact) {
        if !self.is_running() {
            return;
        }
        self.pending_artifact = Some(artifact);
    }

    /// Whether the job's compilation is still under way, i.e. it carries one of the two
    /// statuses the clock moves a job through before anything terminal.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(
            self.status.as_str(),
            COMPILATION_STATUS_STARTING | COMPILATION_STATUS_IN_PROGRESS
        )
    }

    /// When the compiled model appears under the job's output location: the instant the job is
    /// owed its terminal status, because the artifact is what a `COMPLETED` job reports.
    #[must_use]
    pub fn artifact_due_at(&self) -> Option<SystemTime> {
        self.pending_artifact.is_some().then_some(self.ends_at)
    }

    /// Take the held compiled model once the stage that publishes it is due, so the caller can
    /// write it ([`publish_due_compiled_model`]).
    ///
    /// Taking it is what makes the publication happen exactly once, whichever of the armed
    /// instant and a read gets here first. Nothing is taken before the stage is due, and
    /// nothing at all for a job whose run the caller abandoned.
    pub fn claim_due_artifact(&mut self, now: SystemTime) -> Option<PendingArtifact> {
        if self.is_stopping() || self.status == COMPILATION_STATUS_STOPPED {
            self.pending_artifact = None;
            return None;
        }
        if now < self.ends_at {
            return None;
        }
        self.pending_artifact.take()
    }

    /// Record that the write of the compiled model failed, which is the JOB's own
    /// `FailureReason`: the run got as far as the stage that publishes the artifact and the
    /// object could not be written.
    ///
    /// Applied only while the job is still running: a job that already reached a terminal
    /// status reached it with what the clock had materialised, and a job the caller asked to
    /// stop is not failed by work it abandoned.
    pub fn record_artifact_failure(&mut self, reason: String) {
        if !self.is_running() {
            return;
        }
        self.run = Some(CompilationOutcome::Failed { reason });
        self.pending_artifact = None;
    }

    /// Record that the caller asked this job to stop: it moves to the transient
    /// [`COMPILATION_STATUS_STOPPING`] now, and the clock owes it
    /// [`COMPILATION_STATUS_STOPPED`] at [`COMPILATION_JOB_STOPS_AFTER`]. The span is never
    /// zero, so the transient status is observable.
    ///
    /// The run is abandoned rather than failed, so nothing is reported beside the stop and the
    /// artifact it was about to publish is dropped.
    pub fn request_stop(&mut self, now: SystemTime) {
        self.status = COMPILATION_STATUS_STOPPING.to_string();
        self.failure_reason = None;
        self.pending_artifact = None;
        self.compilation_end_time = None;
        self.last_modified_time = now;
        self.ends_at = now + COMPILATION_JOB_STOPS_AFTER;
    }

    /// "Information about the location in Amazon S3 that has been configured for storing the
    /// model artifacts" (`DescribeCompilationJob$ModelArtifacts`): the object the compilation
    /// WROTE, for a job that completed, and the empty location for one that has not produced
    /// an artifact.
    #[must_use]
    pub fn model_artifacts(&self) -> ModelArtifacts {
        ModelArtifacts {
            s3_model_artifacts: self.compiled_artifact().unwrap_or_default(),
        }
    }

    /// "Information about the location in Amazon S3 of the input model artifacts, the name and
    /// shape of the expected data inputs, and the framework in which the model was trained"
    /// (`DescribeCompilationJob$InputConfig`): the configuration the job was accepted with,
    /// carrying the data input configuration IN FORCE for it.
    ///
    /// `DataInputConfig` is "the name and shape of the expected data inputs for your trained
    /// model with a JSON dictionary form" (`InputConfig$DataInputConfig`), so a job accepted
    /// without one carries the dictionary that states no inputs
    /// ([`EMPTY_DATA_INPUT_CONFIG`]) rather than no member at all, and a job accepted with one
    /// carries that value exactly as the request stated it. What the service DERIVED about a
    /// model whose request stated none is reported on its own member instead
    /// ([`Self::derived_information`]), so the two are never confused.
    #[must_use]
    pub fn reported_input_config(&self) -> InputConfig {
        InputConfig {
            data_input_config: Some(
                self.input_config
                    .data_input_config
                    .clone()
                    .unwrap_or_else(|| EMPTY_DATA_INPUT_CONFIG.to_string()),
            ),
            ..self.input_config.clone()
        }
    }


    /// "Provides a hash value that uniquely identifies the stored model artifacts"
    /// (`ModelDigests$ArtifactDigest`): the digest of the bytes this job's compilation stored,
    /// reported with the artifact itself and absent while there is none.
    #[must_use]
    pub fn model_digests(&self) -> Option<ModelDigests> {
        match self.reported_run()? {
            CompilationOutcome::Compiled { digest, .. } => Some(ModelDigests {
                artifact_digest: Some(digest.clone()),
            }),
            CompilationOutcome::Failed { .. } => None,
        }
    }

    /// "Information that SageMaker Neo automatically derived about the model"
    /// (`DescribeCompilationJob$DerivedInformation`), and `None` where the run derived
    /// nothing.
    #[must_use]
    pub fn derived_information(&self) -> Option<DerivedInformation> {
        match self.reported_run()? {
            CompilationOutcome::Compiled {
                derived_data_input_config,
                ..
            } => derived_data_input_config
                .clone()
                .map(|derived| DerivedInformation {
                    derived_data_input_config: Some(derived),
                }),
            CompilationOutcome::Failed { .. } => None,
        }
    }

    /// The compiled model's location, for a job that completed its compilation.
    #[must_use]
    fn compiled_artifact(&self) -> Option<String> {
        match self.reported_run()? {
            CompilationOutcome::Compiled { artifact, .. } => Some(artifact.clone()),
            CompilationOutcome::Failed { .. } => None,
        }
    }

    /// What the job's run produced, as any reader REPORTS it: the compilation is not over
    /// until the clock has settled the job, so a reader of a job still running reveals nothing
    /// of its outcome — and a job the caller stopped abandoned its run, so there is nothing to
    /// report for it either.
    #[must_use]
    fn reported_run(&self) -> Option<&CompilationOutcome> {
        (self.status == COMPILATION_STATUS_COMPLETED || self.status == COMPILATION_STATUS_FAILED)
            .then_some(self.run.as_ref())
            .flatten()
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another compilation job fits, i.e. the store is below
    /// [`COMPILATION_JOB_QUOTA`].
    #[must_use]
    pub fn compilation_jobs_below_quota(&self) -> bool {
        self.compilation_jobs.len() < COMPILATION_JOB_QUOTA
    }
}

/// Why a `CreateCompilationJob` naming a `CompilationJobName` the account already holds is
/// refused: `EntityName`'s own doc for this member says "the name must be unique within the
/// Amazon Web Services Region and within your Amazon Web Services account", so the name in use
/// is refused with the modelled `ResourceInUse` rather than overwritten.
#[must_use]
pub fn compilation_job_name_in_use(name: &str) -> String {
    format!(
        "Compilation job names must be unique within an Amazon Web Services account and \
         Region, and \"{name}\" already exists."
    )
}

/// Why a `CreateCompilationJob` past the store's bound is refused, naming the bound and what
/// is in use — the form every other store bound in this crate states.
#[must_use]
pub fn compilation_job_quota_exceeded(in_use: usize) -> String {
    format!(
        "The account-level service limit for compilation jobs is {COMPILATION_JOB_QUOTA}, with \
         current utilization of {in_use} and a request delta of 1."
    )
}

/// Why a request carrying BOTH an `InputConfig` and a `ModelPackageVersionArn` is refused:
/// "provide either a ModelPackageVersionArn or an InputConfig object in the request syntax.
/// The presence of both objects in the CreateCompilationJob request will return an exception"
/// (`CreateCompilationJobRequest$ModelPackageVersionArn`).
pub const COMPILATION_INPUT_IS_AMBIGUOUS: &str =
    "Provide either a ModelPackageVersionArn or an InputConfig object in the request, not both.";

/// Why a request carrying NEITHER of them is refused: the same sentence states that one of the
/// two is what a compilation job reads its model from.
pub const COMPILATION_INPUT_IS_MISSING: &str =
    "Provide either a ModelPackageVersionArn or an InputConfig object in the request.";

/// Why an `OutputConfig` naming both a target device and a target platform is refused:
/// "`TargetDevice` and `TargetPlatform` are mutually exclusive, so you need to choose one
/// between the two to specify your target device or platform" (`OutputConfig`'s own doc).
pub const COMPILATION_TARGET_IS_AMBIGUOUS: &str =
    "TargetDevice and TargetPlatform are mutually exclusive, so you need to choose one between \
     the two to specify your target device or platform.";

/// Why an `OutputConfig` naming neither of them is refused: the same sentence makes one of the
/// two the target the model is compiled for.
pub const COMPILATION_TARGET_IS_MISSING: &str =
    "Specify either a TargetDevice or a TargetPlatform in OutputConfig to name the target your \
     model runs on after the compilation has completed.";

/// How the compilation-job API words a `CompilationJobName` that resolves to no job for a call
/// that REPORTS it: fixed text, then the name the request presented.
///
/// Recorded wire behaviour: the read is refused with the error code `ValidationException` and
/// HTTP 400 — not with the `ResourceNotFound` the model lists — carrying this sentence, which is
/// the compilation-job API's own wording of the fact rather than the one the `Describe*Job`
/// readers of the processing and batch-transform families answer with
/// ([`job_not_found_for_read`]). The only variable part is the name, taken verbatim from the
/// request.
#[must_use]
pub fn compilation_job_not_found(name: &str) -> String {
    format!("No Compilation Job with name {name} found")
}

/// Why a `DeleteCompilationJob` this service will not perform is refused: the ONE sentence the
/// compilation-job API states for both conditions that leave it nothing to release, naming the
/// job and the statuses a job CAN be deleted in.
///
/// Recorded wire behaviour: a delete of a job this account does not hold and a delete of a job
/// whose run is not over are refused with the SAME sentence — the service does not say which of
/// the two it was — carrying the error code `ValidationException` and HTTP 400 rather than the
/// `ResourceNotFound` the model lists, exactly as the stop is
/// ([`compilation_job_cannot_be_stopped`]). The statuses it names are the ones the operation's
/// own doc admits: "you can delete a compilation job only if its current status is COMPLETED,
/// FAILED, or STOPPED". The only variable part is the name the request presented.
#[must_use]
pub fn compilation_job_cannot_be_deleted(name: &str) -> String {
    format!(
        "Failed to delete Compilation Job with name {name}. Job does not exist or its status \
         not {COMPILATION_STATUS_STOPPED}, {COMPILATION_STATUS_FAILED} or \
         {COMPILATION_STATUS_COMPLETED}."
    )
}

/// Why a `StopCompilationJob` this service will not perform is refused: the ONE sentence the
/// compilation-job API states for both conditions that leave it nothing to stop, naming the job
/// and the statuses a job CAN be stopped in.
///
/// Recorded wire behaviour: a stop of a job this account does not hold and a stop of a job whose
/// run is already over are refused with the SAME sentence — the service does not say which of
/// the two it was — carrying the error code `ValidationException` and HTTP 400 rather than the
/// `ResourceNotFound` the model lists. The statuses it names are the two a compilation job can
/// be stopped in ([`CompilationJob::is_running`]), so a job already stopping has nothing left to
/// stop either.
#[must_use]
pub fn compilation_job_cannot_be_stopped(name: &str) -> String {
    format!(
        "Failed to stop Compilation Job with name {name}. Job does not exist or its status not \
         {COMPILATION_STATUS_IN_PROGRESS} or {COMPILATION_STATUS_STARTING}."
    )
}

/// The input configuration a compilation job gets from the MODEL PACKAGE a request named
/// instead of one ("provide either a ModelPackageVersionArn or an InputConfig object"), and
/// `Err` with the refusal for a package that backs no compilation.
///
/// The model a versioned package registers IS the model to compile, so the configuration is
/// read off that package's own inference specification: the artifact its container declares
/// (`ModelPackageContainerDefinition$ModelDataUrl`), the framework it was trained in and that
/// framework's version (`$Framework`, `$FrameworkVersion`), and the data input configuration
/// the package records for it (`$ModelInput.DataInputConfig`). A package this account does not
/// hold, one whose containers declare no artifact, and one that records no framework each back
/// no compilation at all, so the create is refused for it rather than accepted into a job that
/// could only fail.
pub fn compilation_input_from_model_package(
    store: &ComAmazonawsSagemakerSagemakerState,
    region: &str,
    package_arn: &str,
) -> Result<InputConfig, String> {
    let Some(package) = store
        .model_packages
        .get(model_package_lookup_key(package_arn))
    else {
        return Err(model_package_not_found(region, package_arn));
    };
    let container = package
        .inference_specification
        .as_ref()
        .map(|specification| specification.containers.as_slice())
        .unwrap_or_default()
        .iter()
        .find(|container| container.model_data_url.is_some());
    let Some(container) = container else {
        return Err(format!(
            "The model package \"{package_arn}\" declares no model artifact, so there is \
             nothing to compile."
        ));
    };
    let Some(framework) = container.framework.clone() else {
        return Err(format!(
            "The model package \"{package_arn}\" records no Framework, which identifies the \
             framework the model to compile was trained in."
        ));
    };
    Ok(InputConfig {
        s3_uri: container.model_data_url.clone().unwrap_or_default(),
        data_input_config: container
            .model_input
            .as_ref()
            .map(|input| input.data_input_config.clone()),
        framework,
        framework_version: container.framework_version.clone(),
    })
}
