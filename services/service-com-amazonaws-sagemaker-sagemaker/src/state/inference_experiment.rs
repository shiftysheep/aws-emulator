// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE EXPERIMENT slice of this service's state: the shadow test
//! `CreateInferenceExperiment` schedules on an endpoint, as `DescribeInferenceExperiment`
//! replays it and `DeleteInferenceExperiment` releases it.
//!
//! An experiment is METADATA about an endpoint's model variants: it names the endpoint it
//! runs on and the variants it compares, and its whole lifecycle is a SCHEDULE — the
//! instants it is owed to begin and to conclude, which the record stores and the readers
//! only materialise. Deleting one "does not delete your endpoint, variants, or any
//! underlying resources" (`smithy_query(query="doc",shape="DeleteInferenceExperiment")`),
//! so nothing here owns another resource's state.
//!
//! Every name is re-exported from [`super`], so a handler keeps naming `crate::state::…`.

use super::*;

/// The ARN resource kind an inference experiment carries, i.e. the `<kind>` in
/// [`resource_arn`]. Fixed by `InferenceExperimentArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:inference-experiment/`), and named
/// once here so the create mints and the readers match the same ARN.
pub const INFERENCE_EXPERIMENT_KIND: &str = "inference-experiment";

/// The entity label the inference-experiment family's not-found sentence names the resource
/// by — one word, the way the shape itself spells it.
pub const INFERENCE_EXPERIMENT_ENTITY: &str = "InferenceExperiment";

/// How every operation that cannot resolve the inference experiment a request names states
/// it: the entity, the `Name` AS THE CALLER SENT IT — unquoted — and the ACCOUNT the
/// experiment was looked for in, which is the one scope an experiment name is unique within.
///
/// A different template from the hosting family's [`could_not_find`]: this family states
/// where it searched, so a cross-account caller reads whose namespace answered. Stated once
/// so the reader and the delete that resolve the same name word the one fact the same way.
pub fn inference_experiment_not_found(name: &str) -> String {
    format!(
        "{INFERENCE_EXPERIMENT_ENTITY} {name} not found for account {}",
        ::engine::emulator_account_id()
    )
}

/// See [`ENDPOINT_QUOTA`]. Bounds the inference-experiment store the same way, and is what
/// `CreateInferenceExperiment` answers `ResourceLimitExceeded` past.
pub const INFERENCE_EXPERIMENT_QUOTA: usize = 1_000;

/// `InferenceExperimentStatus`'s members an experiment nobody stops moves through
/// (`smithy_query(query="shape",shape="InferenceExperimentStatus")` also declares
/// `Updating`, `Stopping` and `Cancelled`, which an update and a stop reach). `Creating`
/// and `Completed` are this module's [`STATUS_CREATING`] and [`STATUS_COMPLETED`], so they
/// are not spelled again. Named once here so no handler compares a bare string literal.
pub const INFERENCE_EXPERIMENT_STATUS_CREATED: &str = "Created";
/// See [`INFERENCE_EXPERIMENT_STATUS_CREATED`]: "Amazon SageMaker is beginning your
/// experiment", i.e. the transient status between the scheduled start and the running
/// experiment.
pub const INFERENCE_EXPERIMENT_STATUS_STARTING: &str = "Starting";
/// See [`INFERENCE_EXPERIMENT_STATUS_CREATED`]: "Your experiment is in progress."
pub const INFERENCE_EXPERIMENT_STATUS_RUNNING: &str = "Running";
/// See [`INFERENCE_EXPERIMENT_STATUS_CREATED`]: the status an experiment concluded early
/// through `StopInferenceExperiment` carries.
pub const INFERENCE_EXPERIMENT_STATUS_CANCELLED: &str = "Cancelled";

/// Why an experiment whose creation could not reach its endpoint's runtime details ends up
/// `Cancelled`: the lookup the creation waits on gave up after its retries.
///
/// `InferenceExperimentStatus` states that an experiment shows as `Cancelled` "if any
/// operation fails with an unexpected error"
/// (`smithy_query(query="shape",shape="InferenceExperimentStatus")`), and the operation the
/// creation runs is the fetch of the endpoint's runtime details — so this is the sentence a
/// creation that never found an endpoint to run on reports as its `StatusReason`.
pub const INFERENCE_EXPERIMENT_ENDPOINT_RUNTIME_TIMED_OUT: &str =
    "Failed to fetch endpoint runtime details with reason: timed out after maximum retries";

/// How long an experiment created without a `Schedule` runs for: SEVEN DAYS, because
/// `CreateInferenceExperiment$Schedule` documents that "If you don't specify this field,
/// the experiment automatically starts immediately upon creation and concludes after 7
/// days." A documented duration, so it keeps its documented value.
pub const DEFAULT_INFERENCE_EXPERIMENT_DURATION: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The longest an experiment may be scheduled to run: THIRTY DAYS, because
/// `InferenceExperimentSchedule`'s own doc states "The maximum duration that you can set
/// for an inference experiment is 30 days."
pub const MAX_INFERENCE_EXPERIMENT_DURATION: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The instant a modelled `Timestamp` a REQUEST carried names, as this store keeps
/// instants — the inverse of [`timestamp`], and `None` for a value naming an instant the
/// host clock cannot represent at all.
///
/// A schedule is the only input this service compares against its own clock, so this is
/// where a wire timestamp becomes one, through the conversion the timestamp type itself
/// provides. The reading is TOTAL: a modelled timestamp carries any epoch offset a caller
/// cares to send, and one past the clock's own range is answered as no instant rather than
/// taken as one.
pub fn instant_of(at: ::aws_smithy_types::DateTime) -> Option<SystemTime> {
    SystemTime::try_from(at).ok()
}

/// `at` plus `span`, and `at` itself where the host clock cannot represent the sum — the one
/// reading this slice adds a span to a stored instant with.
///
/// A due instant is only ever compared against the clock, so an instant so far out that
/// adding the span leaves the clock's range is already past nothing: saturating keeps every
/// comparison total instead of making a schedule a caller chose able to end the process.
fn due_after(at: SystemTime, span: Duration) -> SystemTime {
    at.checked_add(span).unwrap_or(at)
}

/// Why a schedule naming an instant the service cannot schedule against is refused: a
/// modelled timestamp carries any epoch offset, and one outside the range the service keeps
/// instants in names no window at all ([`instant_of`]).
pub const INFERENCE_EXPERIMENT_SCHEDULE_OUT_OF_RANGE: &str =
    "The inference experiment schedule's StartTime and EndTime must name instants the \
     service can schedule an experiment against.";

/// Why a `ShadowModeConfig` naming a variant the experiment does not declare is refused.
///
/// `ShadowModeConfig` picks "a production variant which takes all the inference requests,
/// and a shadow variant to which Amazon SageMaker replicates a percentage of the inference
/// requests" out of the experiment's own `ModelVariants`, so a name that is not one of them
/// selects nothing to compare. The operation models no error for it, so the refusal is a
/// 400 `ValidationException` carrying this sentence.
pub fn inference_experiment_variant_not_declared(variant_name: &str) -> String {
    format!(
        "ShadowModeConfig names model variant \"{variant_name}\", which is not one of the \
         experiment's ModelVariants."
    )
}

/// Why a schedule whose end is not after its start is refused: an experiment is "the
/// duration for which you want the inference experiment to run"
/// (`CreateInferenceExperiment$Schedule`), and a window that does not open is no duration.
pub fn inference_experiment_schedule_not_a_window() -> String {
    "The inference experiment schedule's EndTime must be after its StartTime.".to_string()
}

/// Why a schedule longer than [`MAX_INFERENCE_EXPERIMENT_DURATION`] is refused, naming the
/// documented maximum in days.
pub fn inference_experiment_schedule_too_long() -> String {
    format!(
        "The maximum duration that you can set for an inference experiment is {} days.",
        MAX_INFERENCE_EXPERIMENT_DURATION.as_secs() / (24 * 60 * 60)
    )
}

/// Why a delete of an experiment whose schedule is still being served is refused: the status
/// it carries, as the service states the refusal.
///
/// `DeleteInferenceExperiment` releases an experiment's metadata, and an experiment the
/// service is still creating, beginning, running or stopping is one the service is moving:
/// such a delete is refused and the experiment survives it. The fixed text is
/// `Cannot delete InferenceExperiment with status ` and the closing period, and the only
/// variable part is the `Status` read from state — so a caller reads what to wait for. Stated
/// once here so the one refusal is worded the same wherever a delete is resolved.
pub fn inference_experiment_not_deletable(status: &str) -> String {
    format!("Cannot delete {INFERENCE_EXPERIMENT_ENTITY} with status {status}.")
}

/// Every variant a SHADOW-MODE experiment stands up on the endpoint as a shadow variant:
/// the `ModelVariants` entry each `ShadowModeConfig$ShadowModelVariants` name selects,
/// as the endpoint's own `ProductionVariant` form
/// ([`experiment_variant_deployment`]).
///
/// An experiment "routes traffic to your endpoint's model variants based on your specified
/// configuration" (`smithy_query(query="doc",shape="CreateInferenceExperiment")`), and for
/// a shadow test that means the source variant keeps taking every request while each shadow
/// variant is deployed BESIDE it and takes a replicated share — so the endpoint reports the
/// shadow variants from the moment the experiment is created. A name the experiment does
/// not declare selects nothing (the create refuses one with
/// [`inference_experiment_variant_not_declared`] before it reaches here).
pub fn shadow_variant_deployments(
    model_variants: &[crate::ops::types::ModelVariantConfig],
    shadow_mode_config: &crate::ops::types::ShadowModeConfig,
) -> Vec<ProductionVariant> {
    shadow_mode_config
        .shadow_model_variants
        .iter()
        .filter_map(|shadow| {
            model_variants
                .iter()
                .find(|variant| variant.variant_name == shadow.shadow_model_variant_name)
        })
        .map(experiment_variant_deployment)
        .collect()
}

/// One of an experiment's `ModelVariantConfig`s as the endpoint `ProductionVariant` it
/// stands up: the variant's name, the model it hosts and the capacity its
/// `ModelInfrastructureConfig` asks for.
///
/// The two shapes describe the same thing from two surfaces — "the infrastructure
/// configuration for the corresponding variant" — so the experiment's variant is read into
/// the endpoint's form ONCE, here, and the endpoint's own readings of a variant (its
/// summaries, its deployed images and the instances it holds) then apply to it unchanged.
/// Only `RealTimeInferenceConfig` carries capacity, which is the one member
/// `ModelInfrastructureType` has.
pub fn experiment_variant_deployment(
    variant: &crate::ops::types::ModelVariantConfig,
) -> ProductionVariant {
    let capacity = &variant.infrastructure_config.real_time_inference_config;
    ProductionVariant {
        variant_name: variant.variant_name.clone(),
        model_name: Some(variant.model_name.clone()),
        initial_instance_count: Some(capacity.instance_count),
        instance_type: Some(capacity.instance_type.clone()),
        ..ProductionVariant::default()
    }
}

/// An inference experiment created by `CreateInferenceExperiment`, as
/// `DescribeInferenceExperiment` replays it.
///
/// `starts_at` and `ends_at` are the RESOLVED schedule — the request's `Schedule` where it
/// named one, and otherwise the window its own doc fixes (immediately, for
/// [`DEFAULT_INFERENCE_EXPERIMENT_DURATION`]). Every status the clock owes this experiment
/// follows from them and from `creation_time`, and they are stored rather than slept on:
/// [`InferenceExperiment::settle_status`] materialises whatever was already due.
#[derive(Debug, Clone)]
pub struct InferenceExperiment {
    pub name: String,
    pub arn: String,
    /// The modelled `Type` the create declared (`InferenceExperimentType`, whose one member
    /// is `ShadowMode`), kept as sent because the read reports it back.
    pub experiment_type: String,
    pub role_arn: String,
    /// The endpoint this experiment runs on, by `EndpointName`: the key the endpoint store
    /// is kept under, so the read resolves the endpoint's CURRENT metadata rather than a
    /// copy taken at create time.
    pub endpoint_name: String,
    pub model_variants: Vec<crate::ops::types::ModelVariantConfig>,
    pub shadow_mode_config: crate::ops::types::ShadowModeConfig,
    pub data_storage_config: Option<crate::ops::types::InferenceExperimentDataStorageConfig>,
    pub kms_key: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<Tag>,
    pub status: String,
    pub status_reason: Option<String>,
    /// Whether the CREATION itself failed, i.e. the endpoint's runtime details were still
    /// unreachable when the creation fell due, so the experiment reached its terminal status
    /// without ever standing its variants up. Read by [`Self::model_variant_summaries`], which
    /// reports a variant as in service only for an experiment whose creation succeeded.
    pub creation_failed: bool,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// When the experiment concluded, which is reported only once it HAS: an experiment
    /// still scheduled or running has no completion instant.
    pub completion_time: Option<SystemTime>,
    pub starts_at: SystemTime,
    pub ends_at: SystemTime,
}

impl InferenceExperiment {
    /// The instant the `Creating` -> `Created` move is owed: creation plus the span this
    /// service fixes for a transient state ([`TRANSIENT_STATE_SETTLES_AFTER`]). Never zero,
    /// so a caller describing the experiment straight after creating it still observes
    /// `Creating`.
    pub fn created_at(&self) -> SystemTime {
        due_after(self.creation_time, TRANSIENT_STATE_SETTLES_AFTER)
    }

    /// The instant SageMaker begins the experiment: the scheduled start, but never before
    /// the creation itself has finished — "Amazon SageMaker has finished the creation of
    /// your experiment and will begin the experiment at the scheduled time"
    /// (`DescribeInferenceExperiment$Status`).
    pub fn starting_at(&self) -> SystemTime {
        self.starts_at.max(self.created_at())
    }

    /// The instant the experiment is in progress: the span after it began.
    pub fn running_at(&self) -> SystemTime {
        due_after(self.starting_at(), TRANSIENT_STATE_SETTLES_AFTER)
    }

    /// The instant the experiment concludes: the scheduled end, but never before it is
    /// running — an experiment cannot conclude a window it never entered.
    pub fn completed_at(&self) -> SystemTime {
        self.ends_at.max(self.running_at())
    }

    /// Materialise every transition the clock already owes this experiment:
    /// `Creating` -> `Created` once the creation is done, `Created` -> `Starting` at the
    /// scheduled start, `Starting` -> `Running` once it has begun, and
    /// `Running` -> `Completed` at the scheduled end.
    ///
    /// This is the one write a reporting operation may make: each move was due at a stored
    /// instant whether or not anybody read the experiment, so the observer makes no
    /// difference to the result, and `LastModifiedTime` (and `CompletionTime`) take the
    /// instant the move was DUE rather than "now", so they are stable across later reads. A
    /// schedule whose whole window has already passed settles through every status in one
    /// call, because each move was owed at its own instant.
    ///
    /// Answers whether anything moved on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        let mut settled = false;
        loop {
            let (next, due) = match self.status.as_str() {
                STATUS_CREATING => (INFERENCE_EXPERIMENT_STATUS_CREATED, self.created_at()),
                INFERENCE_EXPERIMENT_STATUS_CREATED => {
                    (INFERENCE_EXPERIMENT_STATUS_STARTING, self.starting_at())
                }
                INFERENCE_EXPERIMENT_STATUS_STARTING => {
                    (INFERENCE_EXPERIMENT_STATUS_RUNNING, self.running_at())
                }
                INFERENCE_EXPERIMENT_STATUS_RUNNING => (STATUS_COMPLETED, self.completed_at()),
                // Nothing the clock owes: the experiment has concluded, or it is in a
                // status only another call moves it out of.
                _ => return settled,
            };
            if now < due {
                return settled;
            }
            self.status = next.to_string();
            self.last_modified_time = due;
            if next == STATUS_COMPLETED {
                self.completion_time = Some(due);
            }
            settled = true;
        }
    }

    /// Materialise the outcome of the ENDPOINT RUNTIME LOOKUP the creation waits on: where
    /// the endpoint the experiment runs on still does not resolve once the creation falls
    /// due, the experiment is `Cancelled` carrying
    /// [`INFERENCE_EXPERIMENT_ENDPOINT_RUNTIME_TIMED_OUT`] instead of reaching `Created`.
    ///
    /// This is the precondition the create does NOT apply: an experiment is accepted for an
    /// endpoint that is not serving yet, and whether that endpoint can be reached is settled
    /// here, at the instant the creation was owed, by whichever call first reads the
    /// experiment at or after it. An endpoint that came up inside the window resolves, so a
    /// caller that creates the experiment while its endpoint is still coming up still gets a
    /// created experiment.
    ///
    /// Answers whether anything moved on this call, so the caller can record it.
    pub fn settle_endpoint_runtime_lookup(
        &mut self,
        now: SystemTime,
        endpoint_resolved: bool,
    ) -> bool {
        if endpoint_resolved || self.status != STATUS_CREATING {
            return false;
        }
        let due = self.created_at();
        if now < due {
            return false;
        }
        self.status = INFERENCE_EXPERIMENT_STATUS_CANCELLED.to_string();
        self.status_reason = Some(INFERENCE_EXPERIMENT_ENDPOINT_RUNTIME_TIMED_OUT.to_string());
        self.last_modified_time = due;
        self.creation_failed = true;
        true
    }

    /// Whether a delete is admitted: the experiment has finished being created and the
    /// service is not moving it — `Created` before its window opens, and `Completed` or
    /// `Cancelled` once it has concluded.
    pub fn accepts_deletion(&self) -> bool {
        matches!(
            self.status.as_str(),
            INFERENCE_EXPERIMENT_STATUS_CREATED
                | STATUS_COMPLETED
                | INFERENCE_EXPERIMENT_STATUS_CANCELLED
        )
    }

    /// The `ModelVariantConfigSummary` list `DescribeInferenceExperiment` reports: every
    /// variant the create declared, with the `ModelVariantStatus` the experiment's own
    /// progress gives it — `Creating` while SageMaker is still creating the experiment, and
    /// `InService` once it has, since the variants are what the experiment compares on the
    /// endpoint from then on.
    pub fn model_variant_summaries(&self) -> Vec<crate::ops::types::ModelVariantConfigSummary> {
        let status = if self.status == STATUS_CREATING || self.creation_failed {
            STATUS_CREATING
        } else {
            STATUS_IN_SERVICE
        };
        self.model_variants
            .iter()
            .map(
                |variant| crate::ops::types::ModelVariantConfigSummary {
                    model_name: variant.model_name.clone(),
                    variant_name: variant.variant_name.clone(),
                    infrastructure_config: variant.infrastructure_config.clone(),
                    status: status.to_string(),
                },
            )
            .collect()
    }

    /// The resolved schedule, as the modelled `InferenceExperimentSchedule` reports it:
    /// "the duration for which the inference experiment ran or will run"
    /// (`DescribeInferenceExperiment$Schedule`), which is the window the experiment's own
    /// statuses are owed against whether the create named it or left it to the default.
    pub fn schedule(&self) -> crate::ops::types::InferenceExperimentSchedule {
        crate::ops::types::InferenceExperimentSchedule {
            start_time: Some(timestamp(self.starts_at)),
            end_time: Some(timestamp(self.ends_at)),
        }
    }

    /// The `InferenceExperimentSummary` a listing reports, which is "a summary of
    /// properties of an inference experiment"
    /// (`smithy_query(query="shape",shape="InferenceExperimentSummary")`): every member of
    /// it read off this same record, so one listing and one `DescribeInferenceExperiment`
    /// at one instant cannot report different properties for one experiment. Like the
    /// describe, the completion instant is reported only for an experiment that HAS
    /// concluded.
    pub fn summary(&self) -> crate::ops::types::InferenceExperimentSummary {
        crate::ops::types::InferenceExperimentSummary {
            name: self.name.clone(),
            r#type: self.experiment_type.clone(),
            schedule: Some(self.schedule()),
            status: self.status.clone(),
            status_reason: self.status_reason.clone(),
            description: self.description.clone(),
            creation_time: timestamp(self.creation_time),
            completion_time: self.completion_time.map(timestamp),
            last_modified_time: timestamp(self.last_modified_time),
            role_arn: Some(self.role_arn.clone()),
        }
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another inference experiment fits, i.e. the store is below
    /// [`INFERENCE_EXPERIMENT_QUOTA`].
    pub fn inference_experiments_below_quota(&self) -> bool {
        self.inference_experiments.len() < INFERENCE_EXPERIMENT_QUOTA
    }

    /// Run the experiment state machine for ONE experiment: the endpoint-runtime lookup its
    /// creation waits on ([`InferenceExperiment::settle_endpoint_runtime_lookup`]) and then
    /// every status its schedule already owes ([`InferenceExperiment::settle_status`]).
    ///
    /// The lookup is resolved HERE rather than on the record, because the endpoint it asks
    /// about lives in another slice of this same store: the experiment carries the
    /// `EndpointName` alone, so the question "does this endpoint resolve" is answered against
    /// the endpoints the account holds AT THE INSTANT the creation falls due, not at the
    /// instant the create was accepted. Every operation that reads an experiment goes through
    /// this, so one experiment cannot report two different statuses at one instant.
    ///
    /// Answers whether anything moved, so the caller can record the state change. A name the
    /// store holds no experiment under moves nothing.
    pub fn settle_inference_experiment(&mut self, name: &str, now: SystemTime) -> bool {
        let Some(experiment) = self.inference_experiments.get(name) else {
            return false;
        };
        let endpoint_resolved = self.endpoints.contains_key(&experiment.endpoint_name);
        let Some(experiment) = self.inference_experiments.get_mut(name) else {
            return false;
        };
        let cancelled = experiment.settle_endpoint_runtime_lookup(now, endpoint_resolved);
        let settled = experiment.settle_status(now);
        cancelled || settled
    }

    /// [`Self::settle_inference_experiment`] for every stored experiment, answering the ARNs
    /// of the ones that moved — what a listing settles before it selects, so the listing
    /// reports the statuses a read at the same instant reports.
    pub fn settle_inference_experiments(&mut self, now: SystemTime) -> Vec<String> {
        let names: Vec<String> = self.inference_experiments.keys().cloned().collect();
        let mut settled = Vec::new();
        for name in names {
            if !self.settle_inference_experiment(&name, now) {
                continue;
            }
            if let Some(experiment) = self.inference_experiments.get(&name) {
                settled.push(experiment.arn.clone());
            }
        }
        settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A schedule-less experiment created at `at`, the way `CreateInferenceExperiment`
    /// stores one.
    fn experiment(at: SystemTime, starts_at: SystemTime, ends_at: SystemTime) -> InferenceExperiment {
        InferenceExperiment {
            name: "shadow-test".to_string(),
            arn: "arn:aws:sagemaker:us-east-1:000000000000:inference-experiment/shadow-test"
                .to_string(),
            experiment_type: "ShadowMode".to_string(),
            role_arn: "arn:aws:iam::000000000000:role/SageMakerRole".to_string(),
            endpoint_name: "shadow-endpoint".to_string(),
            model_variants: Vec::new(),
            shadow_mode_config: crate::ops::types::ShadowModeConfig::default(),
            data_storage_config: None,
            kms_key: None,
            description: None,
            tags: Vec::new(),
            status: STATUS_CREATING.to_string(),
            status_reason: None,
            creation_failed: false,
            creation_time: at,
            last_modified_time: at,
            completion_time: None,
            starts_at,
            ends_at,
        }
    }

    /// RULE: a wire timestamp read into an instant and back is the same timestamp, at the
    /// resolution the wire carries.
    #[test]
    fn a_request_timestamp_round_trips_through_an_instant() {
        // Rows span the axes the conversion generalises over: the epoch itself, a whole
        // second, a sub-second fraction, and an instant BEFORE the epoch.
        for secs in [0_i64, 1_700_000_000, -1_000] {
            for nanos in [0_u32, 123_000_000] {
                let wire = ::aws_smithy_types::DateTime::from_secs_and_nanos(secs, nanos);
                let read = timestamp(instant_of(wire).expect("an instant the clock holds"));
                assert_eq!(
                    (read.secs(), read.subsec_nanos()),
                    (secs, nanos),
                    "case secs={secs} nanos={nanos}: expected the timestamp to round-trip, \
                     got {read:?}"
                );
            }
        }
        // The reading is total: an extreme epoch offset is read as an instant or as none,
        // and a span added to whatever it answers saturates rather than ending the process
        // for the caller that sent it.
        for secs in [i64::MAX, i64::MIN] {
            let wire = ::aws_smithy_types::DateTime::from_secs(secs);
            if let Some(instant) = instant_of(wire) {
                assert!(
                    due_after(instant, TRANSIENT_STATE_SETTLES_AFTER) >= instant,
                    "case secs={secs}: expected a due instant at or after the one it is \
                     derived from"
                );
            }
        }
    }

    /// RULE: every status an experiment reaches is owed at a stored instant, so a reader at
    /// a given instant sees exactly the status the schedule had reached by then — and a
    /// reader before the first instant sees the transient `Creating`.
    #[test]
    fn the_schedule_decides_every_status_the_clock_owes() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let starts_at = created + Duration::from_secs(60);
        let ends_at = starts_at + Duration::from_secs(600);
        // Rows walk the window: before the creation settles, after it, before and after the
        // scheduled start, inside the running window, and past the scheduled end.
        let rows: [(&str, SystemTime, &str); 6] = [
            ("at the create", created, STATUS_CREATING),
            (
                "creation settled, schedule not open",
                created + TRANSIENT_STATE_SETTLES_AFTER,
                INFERENCE_EXPERIMENT_STATUS_CREATED,
            ),
            (
                "at the scheduled start",
                starts_at,
                INFERENCE_EXPERIMENT_STATUS_STARTING,
            ),
            (
                "the experiment has begun",
                starts_at + TRANSIENT_STATE_SETTLES_AFTER,
                INFERENCE_EXPERIMENT_STATUS_RUNNING,
            ),
            (
                "inside the window",
                starts_at + Duration::from_secs(300),
                INFERENCE_EXPERIMENT_STATUS_RUNNING,
            ),
            ("past the scheduled end", ends_at, STATUS_COMPLETED),
        ];
        for (case, now, expected) in rows {
            let mut subject = experiment(created, starts_at, ends_at);
            subject.settle_status(now);
            assert_eq!(
                subject.status, expected,
                "case {case:?}: expected the status the schedule owes, got {:?}",
                subject.status
            );
            // A concluded experiment reports WHEN it concluded, and one still scheduled or
            // running reports no completion instant at all.
            let completed = subject.status == STATUS_COMPLETED;
            assert_eq!(
                subject.completion_time.is_some(),
                completed,
                "case {case:?}: expected a completion instant only once concluded, got {:?}",
                subject.completion_time
            );
            if completed {
                assert_eq!(
                    subject.completion_time,
                    Some(subject.completed_at()),
                    "case {case:?}: expected the completion instant the schedule owed, got {:?}",
                    subject.completion_time
                );
            }
        }
    }

    /// RULE: reading twice at the same instant reports the same thing — the second read
    /// settles nothing, because the first materialised everything already due.
    #[test]
    fn a_second_read_at_the_same_instant_settles_nothing() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut subject = experiment(created, created, created + Duration::from_secs(600));
        let now = created + TRANSIENT_STATE_SETTLES_AFTER;
        assert!(
            subject.settle_status(now),
            "case first read: expected the creation the clock owed to be materialised"
        );
        let after_first = subject.clone();
        assert!(
            !subject.settle_status(now),
            "case second read: expected nothing further to be owed, got {:?}",
            subject.status
        );
        assert_eq!(
            (subject.status.as_str(), subject.last_modified_time),
            (after_first.status.as_str(), after_first.last_modified_time),
            "case second read: expected the same report as the first, got {:?}",
            subject.status
        );
    }

    /// RULE: a delete is admitted only in the statuses nothing is moving out of on its own.
    #[test]
    fn only_a_settled_experiment_admits_a_delete() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        // Every member of the modelled `InferenceExperimentStatus`
        // (smithy_query shape=InferenceExperimentStatus), with whether a delete is admitted.
        let rows: [(&str, bool); 8] = [
            (STATUS_CREATING, false),
            (INFERENCE_EXPERIMENT_STATUS_CREATED, true),
            (STATUS_UPDATING, false),
            (INFERENCE_EXPERIMENT_STATUS_STARTING, false),
            (INFERENCE_EXPERIMENT_STATUS_RUNNING, false),
            ("Stopping", false),
            (STATUS_COMPLETED, true),
            (INFERENCE_EXPERIMENT_STATUS_CANCELLED, true),
        ];
        for (status, admitted) in rows {
            let mut subject = experiment(created, created, created + Duration::from_secs(600));
            subject.status = status.to_string();
            assert_eq!(
                subject.accepts_deletion(),
                admitted,
                "case {status:?}: expected accepts_deletion to be {admitted}"
            );
            // However a delete is answered, the sentence carries the status read from state
            // and nothing else that varies.
            assert_eq!(
                inference_experiment_not_deletable(status),
                format!("Cannot delete InferenceExperiment with status {status}."),
                "case {status:?}: expected the refusal to name the status it read, got {:?}",
                inference_experiment_not_deletable(status)
            );
        }
    }

    /// RULE: the endpoint an experiment runs on is resolved when the CREATION falls due, not
    /// when the create is accepted — an endpoint that resolves by then leaves the experiment
    /// on its schedule, and one that still does not cancels the creation with the reason the
    /// lookup gave up with.
    #[test]
    fn an_unreachable_endpoint_cancels_the_creation_when_it_falls_due() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let due = created + TRANSIENT_STATE_SETTLES_AFTER;
        // Rows differ along WHEN the lookup is run and WHETHER the endpoint resolves by then.
        let rows: [(&str, SystemTime, bool, &str); 4] = [
            ("the creation is still in flight", created, false, STATUS_CREATING),
            (
                "the endpoint came up before the creation fell due",
                due,
                true,
                INFERENCE_EXPERIMENT_STATUS_CREATED,
            ),
            (
                "the lookup gave up as the creation fell due",
                due,
                false,
                INFERENCE_EXPERIMENT_STATUS_CANCELLED,
            ),
            (
                "the lookup gave up long before the read",
                due + Duration::from_secs(86_400),
                false,
                INFERENCE_EXPERIMENT_STATUS_CANCELLED,
            ),
        ];
        for (case, now, endpoint_resolved, expected) in rows {
            // A window that opens well after the creation falls due, so what each row reads is
            // the creation's own outcome rather than a schedule that has already opened.
            let mut subject = experiment(
                created,
                created + Duration::from_secs(3_600),
                created + Duration::from_secs(7_200),
            );
            subject.settle_endpoint_runtime_lookup(now, endpoint_resolved);
            subject.settle_status(now);
            assert_eq!(
                subject.status, expected,
                "case {case:?}: expected the status the lookup owes, got {:?}",
                subject.status
            );
            let cancelled = expected == INFERENCE_EXPERIMENT_STATUS_CANCELLED;
            assert_eq!(
                subject.status_reason.as_deref(),
                cancelled.then_some(INFERENCE_EXPERIMENT_ENDPOINT_RUNTIME_TIMED_OUT),
                "case {case:?}: expected the reason only for a cancelled creation, got {:?}",
                subject.status_reason
            );
            // A creation that failed never stood its variants up, and it concluded nothing:
            // an experiment reports a completion instant only once it has COMPLETED.
            assert!(
                subject.completion_time.is_none(),
                "case {case:?}: expected no completion instant, got {:?}",
                subject.completion_time
            );
            if cancelled {
                assert_eq!(
                    subject.last_modified_time, due,
                    "case {case:?}: expected the instant the cancellation was DUE, got {:?}",
                    subject.last_modified_time
                );
                // Reading again moves nothing: the lookup already gave up.
                assert!(
                    !subject.settle_endpoint_runtime_lookup(now, endpoint_resolved),
                    "case {case:?}: expected a second read to move nothing"
                );
            }
        }
    }
}
