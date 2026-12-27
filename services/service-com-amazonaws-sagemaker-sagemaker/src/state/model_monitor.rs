// SPDX-License-Identifier: CC0-1.0

//! The model-monitor slice of this service's state: the [`ModelMonitorConfig`] record
//! `CreateModelMonitorConfig` writes and `GetModelMonitorConfig` replays, with the ARN
//! kind, the statuses, the clock span and the lookup that belong to it.
//!
//! One submodule rather than more lines in [`crate::state`], because this is one resource
//! kind with its own key, quota, status span and lookup: a reader looking for how a model
//! monitor configuration is stored finds all of it here, and the parent module carries a
//! single map field for it.
//!
//! Keyed by `(Region, ModelMonitorConfigName)`: a model monitor configuration is a REGIONAL
//! resource whose ARN carries the Region beside the name, so the Region a caller created one
//! in is part of its identity and a reader signing for another Region does not find it. The
//! name is what every operation of the family addresses a configuration by in its
//! `ModelMonitorConfigNameOrArn` member; the ARN form resolves to the same record through
//! [`ComAmazonawsSagemakerSagemakerState::model_monitor_config_key`].
//!
//! A configuration is returned in a NON-TERMINAL status, so its move to `Active` is owed by
//! the clock: the due instant is stored at create time and the readers only materialise what
//! is already due ([`ModelMonitorConfig::settle_status`]), so a read never changes what a
//! later caller sees and the transient status is observable because the span is never zero.

use super::*;

use crate::ops::types::{EvaluationConfig, ModelMonitorScheduleConfig, MonitoringSource};

/// The ARN resource kind a model monitor configuration carries, i.e. the `<kind>` in
/// [`resource_arn`]. Fixed by `ModelMonitorConfigArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:model-monitor-config/\S+$`), and named
/// once here so the create mints and the readers match the same ARN.
pub const MODEL_MONITOR_CONFIG_KIND: &str = "model-monitor-config";

/// See [`MODEL_QUOTA`]. Bounds the model monitor configuration store the same way, and is
/// what `CreateModelMonitorConfig` answers `ResourceLimitExceeded` past.
pub const MODEL_MONITOR_CONFIG_QUOTA: usize = 1_000;

/// `ModelMonitorConfigStatus`'s members this slice reaches
/// (`smithy_query(query="shape",shape="ModelMonitorConfigStatus")` also declares `Updating`,
/// `Failed` and `DeleteFailed`, which nothing here reaches). Named once here so no handler
/// compares a bare string literal.
pub const MODEL_MONITOR_CONFIG_STATUS_CREATING: &str = "Creating";
/// See [`MODEL_MONITOR_CONFIG_STATUS_CREATING`]: "The configuration is enabled and runs on
/// its schedule", i.e. where a configuration nobody pauses settles.
pub const MODEL_MONITOR_CONFIG_STATUS_ACTIVE: &str = "Active";
/// See [`MODEL_MONITOR_CONFIG_STATUS_CREATING`]: "The configuration is paused. Its schedule is
/// kept, but the configuration doesn't run" — where `UpdateModelMonitorConfig$Enabled` set to
/// `false` puts it.
pub const MODEL_MONITOR_CONFIG_STATUS_INACTIVE: &str = "Inactive";
/// See [`MODEL_MONITOR_CONFIG_STATUS_CREATING`]: "The configuration is being deleted", i.e.
/// where `DeleteModelMonitorConfig` puts it until the removal it started completes.
pub const MODEL_MONITOR_CONFIG_STATUS_DELETING: &str = "Deleting";

/// The version `CreateModelMonitorConfig` mints a configuration at. `ModelMonitorConfigVersion`
/// is modelled `range 1..`, and its doc states the version "increments each time you update the
/// configuration", so the first one is 1.
pub const MODEL_MONITOR_CONFIG_FIRST_VERSION: i64 = 1;

/// How long after `CreateModelMonitorConfig` the clock owes the `Creating` -> `Active`
/// transition.
///
/// A caller that reads the configuration straight after creating it still observes
/// `Creating`; one that waits observes `Active`. Real SageMaker takes its own time; the span
/// here is compressed, never zero, and the due instant is STORED rather than slept on — see
/// [`ModelMonitorConfig::settle_status`].
pub const MODEL_MONITOR_CONFIG_ACTIVE_AFTER: Duration = Duration::from_secs(3);

/// How long after `DeleteModelMonitorConfig` the configuration is gone.
///
/// "Deletion is asynchronous: the status of the configuration changes to `Deleting`, and
/// SageMaker AI removes the configuration when deletion completes"
/// (`smithy_query(query="doc",shape="DeleteModelMonitorConfig")`), so a caller that reads the
/// configuration straight after deleting it still observes `Deleting`, and one that waits
/// finds nothing. Stored as an instant and never slept on ([`ModelMonitorConfig::is_released`]).
pub const MODEL_MONITOR_CONFIG_DELETED_AFTER: Duration = Duration::from_secs(3);

/// The entity label this family's not-found sentence names a model monitor configuration by:
/// the subject as the SENTENCE words it, which is shorter than the resource name its ARN and
/// its shapes spell (`model-monitor-config`, `ModelMonitorConfig`).
pub const MODEL_MONITOR_CONFIG_ENTITY: &str = "Config";

/// Why a reader could not resolve a model monitor configuration — named once here so every
/// operation that reads one refuses an unknown identifier the same way.
///
/// The `<Entity> [<arn>] does not exist` sentence, with the subject in SQUARE BRACKETS and no
/// closing period — the shape this family of SageMaker configuration refusals is worded in,
/// and the one a parser that cuts on the brackets finds the identifier in.
///
/// The bracketed identifier is the ARN, because `ModelMonitorConfigNameOrArn` is addressed by
/// NAME OR BY ARN: the refusal reports the ARN the identifier resolves to in the Region the
/// request signed for, whichever form arrived, so the identifier a consumer extracts is the
/// one a successful call would have answered with. See [`arn_from_name_or_arn`], which decides
/// the name-or-ARN split for every refusal of this shape.
pub fn model_monitor_config_not_found(region: &str, identifier: &str) -> Option<String> {
    Some(format!(
        "{MODEL_MONITOR_CONFIG_ENTITY} [{}] does not exist",
        arn_from_name_or_arn(region, MODEL_MONITOR_CONFIG_KIND, identifier)
    ))
}

/// Why a create carried no monitoring criteria at all: SageMaker admits a model monitor
/// configuration only with its evaluation configuration RESOLVED to one choice.
///
/// `EvaluationConfig` is a union documented "Specify exactly one member"
/// (`smithy_query(query="shape",shape="EvaluationConfig")`), and a create that names no
/// evaluation configuration at all has specified none — so the configuration has no criteria
/// to run and is refused before it is admitted. All fixed text: there is nothing of the
/// request to quote, because what is wrong with it is the ABSENCE of a member.
pub const MODEL_MONITOR_EVALUATION_CONFIG_REQUIRED: &str =
    "Exactly one of EvaluationConfig or DataDriftConfig is required";

/// Why a create could not resolve the SageMaker AI endpoint its monitoring source names.
///
/// The `Endpoint [<name>] does not exist in the caller's account` sentence, with the subject
/// in SQUARE BRACKETS like every other refusal of this family
/// ([`model_monitor_config_not_found`]) and the endpoint name taken from the request's
/// `MonitoringSource.SageMakerEndpoint.EndpointName`, which is what the caller has to fix.
pub fn monitoring_source_endpoint_not_found(endpoint_name: &str) -> String {
    format!("Endpoint [{endpoint_name}] does not exist in the caller's account")
}

/// Why a pause or a resume could not be applied: the configuration is in a status that admits
/// neither.
///
/// `UpdateModelMonitorConfig$Enabled` states the rule — "You can enable or disable a
/// configuration only when its status is `Active` or `Inactive`. Otherwise, you get a
/// `ConflictException`" — so the sentence names the configuration and the status that stands
/// in the way, which is what a caller has to wait out.
pub fn model_monitor_config_not_pausable(arn: &str, status: &str) -> String {
    format!("ModelMonitorConfig '{arn}' is in status {status} and cannot be enabled or disabled.")
}

/// A model monitor configuration created by `CreateModelMonitorConfig`, as
/// `GetModelMonitorConfig` replays it.
///
/// Holds exactly what the create carried plus what the service assigns: the ARN it minted,
/// the version it starts at, the status it is in and the two instants it reports.
/// `active_due_at` is the instant the clock owes the `Creating` -> `Active` transition; it is
/// stored, never slept on, and materialised by whichever reporting call first runs at or
/// after it.
#[derive(Debug, Clone)]
pub struct ModelMonitorConfig {
    pub name: String,
    pub arn: String,
    pub monitoring_source: MonitoringSource,
    pub evaluation_config: Option<EvaluationConfig>,
    pub schedule_config: ModelMonitorScheduleConfig,
    pub role_arn: String,
    pub tags: Vec<Tag>,
    /// The `ClientToken` the create presented, or `None` when it presented none: what makes a
    /// retry of that one call answer the ARN it already minted instead of a second record
    /// (`CreateModelMonitorConfig$ClientToken` is modelled `@idempotencyToken`).
    pub client_token: Option<String>,
    pub status: String,
    pub status_reason: Option<String>,
    pub version: i64,
    pub created_at: SystemTime,
    /// When the CONFIGURATION itself last changed — the create, and then each update that
    /// bumps [`Self::version`]. A clock-owed status move is not a change to the
    /// configuration, so [`Self::settle_status`] leaves this alone: `Version`'s own doc ties
    /// the revision trail to updating the configuration, not to the service standing it up.
    pub updated_at: SystemTime,
    pub active_due_at: SystemTime,
    /// When the removal `DeleteModelMonitorConfig` started completes, or `None` while nothing
    /// has asked for one. Stored, never slept on: past that instant the configuration is gone
    /// whether or not the record has been dropped yet ([`Self::is_released`]).
    pub release_due_at: Option<SystemTime>,
    /// The `ClientToken` of the update last applied to this configuration, or `None` while no
    /// update presented one: what makes a retry of that one call answer the result it already
    /// answered instead of applying the change again
    /// (`UpdateModelMonitorConfig$ClientToken` is modelled `@idempotencyToken`).
    pub update_client_token: Option<String>,
    /// The runs this configuration's schedule has already made due, OLDEST FIRST — its own
    /// execution history, which `ListModelMonitorExecutions` reports newest first. Bounded and
    /// materialised by [`ModelMonitorConfig::settle_executions`]; see
    /// [`super::model_monitor_execution`] for what a run is and what one reports.
    pub executions: Vec<ModelMonitorExecution>,
    /// The next instant this configuration's schedule has made, or will make, due — the first
    /// one is the instant the configuration starts running, i.e. [`Self::active_due_at`].
    ///
    /// Stored and never slept on, like every other clock-owed instant of this slice: a run at
    /// or before the caller's instant is one the clock already owes, and `None` means the
    /// schedule names no further instant at all (a one-shot expression already past).
    pub next_run_due_at: Option<SystemTime>,
}

impl ModelMonitorConfig {
    /// Materialise the `Creating` -> `Active` transition the clock already owes, the way
    /// [`crate::state::Endpoint::settle_status`] does for an endpoint: the transition was due
    /// at `active_due_at` whether or not anybody called, so the observer makes no difference
    /// to the result.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == MODEL_MONITOR_CONFIG_STATUS_CREATING && now >= self.active_due_at {
            self.status = MODEL_MONITOR_CONFIG_STATUS_ACTIVE.to_string();
            return true;
        }
        false
    }

    /// Whether the removal a delete started has completed, i.e. the configuration is gone.
    ///
    /// Past the stored instant the configuration no longer exists whether or not anybody
    /// called, so every lookup treats such a record as absent
    /// ([`ComAmazonawsSagemakerSagemakerState::model_monitor_config_key`]) and the reader that
    /// arrives before it still observes `Deleting`.
    pub fn is_released(&self, now: SystemTime) -> bool {
        self.release_due_at.is_some_and(|due| now >= due)
    }

    /// Whether the configuration can be paused or resumed right now: "You can enable or
    /// disable a configuration only when its status is `Active` or `Inactive`. Otherwise, you
    /// get a `ConflictException`" (`UpdateModelMonitorConfig$Enabled`).
    pub fn accepts_enabled_change(&self) -> bool {
        self.status == MODEL_MONITOR_CONFIG_STATUS_ACTIVE
            || self.status == MODEL_MONITOR_CONFIG_STATUS_INACTIVE
    }

    /// The target this configuration monitors, as `ModelMonitorConfigSummary$Target` reports
    /// it: the `ModelMonitorTargetType` member of [`MonitoringSource`] the create named, and
    /// "the endpoint name or the Amazon Bedrock model ID, depending on `TargetType`".
    ///
    /// "A configuration that you create with `MonitoringSource.SageMakerEndpoint` is listed
    /// under `SageMakerEndpoint`, and a configuration that you create with
    /// `MonitoringSource.BedrockModel` is listed under `BedrockModel`"
    /// (`ModelMonitorTargetType`'s own doc), so the target is READ OFF the monitoring source
    /// rather than stored a second time.
    pub fn target(&self) -> (&'static str, String) {
        match &self.monitoring_source {
            MonitoringSource::SageMakerEndpoint(source) => (
                MODEL_MONITOR_TARGET_SAGEMAKER_ENDPOINT,
                source.endpoint_name.clone(),
            ),
            MonitoringSource::BedrockModel(source) => (
                MODEL_MONITOR_TARGET_BEDROCK_MODEL,
                source.model_id.clone(),
            ),
        }
    }
}

/// `ModelMonitorTargetType`'s two members, named once here so no handler compares a bare
/// string literal: the type of target a configuration is attached to.
pub const MODEL_MONITOR_TARGET_SAGEMAKER_ENDPOINT: &str = "SageMakerEndpoint";
/// See [`MODEL_MONITOR_TARGET_SAGEMAKER_ENDPOINT`].
pub const MODEL_MONITOR_TARGET_BEDROCK_MODEL: &str = "BedrockModel";

impl ComAmazonawsSagemakerSagemakerState {
    /// The store key of the model monitor configuration a `ModelMonitorConfigNameOrArn` names
    /// in `region`, or `None` when no configuration there answers to it.
    ///
    /// Every operation of this family takes that member ("The name or Amazon Resource Name
    /// (ARN) of the model monitor configuration"), so both forms resolve to the one record
    /// here rather than in each handler. A `ModelMonitorConfigName` cannot contain `:` (its
    /// modelled pattern is `^[a-zA-Z][a-zA-Z0-9-_]{0,127}$`), so the two forms never collide,
    /// and the ARN form is matched in FULL against the stored ARN — an ARN naming another
    /// Region, account or partition answers to no configuration.
    ///
    /// A configuration whose deletion the clock already completed resolves to nothing: past
    /// that instant the configuration is gone whether or not the record has been released yet
    /// ([`ModelMonitorConfig::is_released`]). `now` is the caller's instant, as every other
    /// clock-owed helper of this slice takes it, so one handler never mixes two.
    pub fn model_monitor_config_key(
        &self,
        now: SystemTime,
        region: &str,
        name_or_arn: &str,
    ) -> Option<(String, String)> {
        let key = (region.to_string(), name_or_arn.to_string());
        if self
            .model_monitor_configs
            .get(&key)
            .is_some_and(|config| !config.is_released(now))
        {
            return Some(key);
        }
        self.model_monitor_configs
            .iter()
            .find(|((config_region, _), config)| {
                config_region == region
                    && config.arn == name_or_arn
                    && !config.is_released(now)
            })
            .map(|(key, _)| key.clone())
    }

    /// The configuration a `ModelMonitorConfigNameOrArn` names in `region`, for a caller that
    /// writes — [`Self::model_monitor_config_key`]'s record rather than its key, so no caller
    /// resolves an identifier and then looks the result up a second time.
    pub fn model_monitor_config_mut(
        &mut self,
        now: SystemTime,
        region: &str,
        name_or_arn: &str,
    ) -> Option<&mut ModelMonitorConfig> {
        let key = self.model_monitor_config_key(now, region, name_or_arn)?;
        self.model_monitor_configs.get_mut(&key)
    }

    /// The configuration a retry of `CreateModelMonitorConfig` presenting `client_token`
    /// already created in `region`, or `None` when the token is new there.
    ///
    /// An idempotency token identifies one CALL of the operation, so the record it created is
    /// what a request presenting it again answers with — rather than a second configuration,
    /// or a refusal of a name the same caller already took.
    pub fn model_monitor_config_by_client_token(
        &self,
        region: &str,
        client_token: &str,
    ) -> Option<&ModelMonitorConfig> {
        self.model_monitor_configs
            .iter()
            .find(|((config_region, _), config)| {
                config_region == region && config.client_token.as_deref() == Some(client_token)
            })
            .map(|(_, config)| config)
    }

    /// Whether another model monitor configuration fits, i.e. the store is below
    /// [`MODEL_MONITOR_CONFIG_QUOTA`].
    pub fn model_monitor_configs_below_quota(&self) -> bool {
        self.model_monitor_configs.len() < MODEL_MONITOR_CONFIG_QUOTA
    }

    /// Why the monitoring source a create names resolves to nothing this account holds, or
    /// `None` when it resolves.
    ///
    /// `MonitoringSource` names "the source that a model monitor configuration monitors", so a
    /// configuration can only be admitted for a source that is there to be monitored: a
    /// SageMaker AI endpoint is THIS service's own resource ([`Self::endpoints`]), so the name
    /// is resolved against the endpoints the account holds and an unknown one is what the
    /// request is refused for ([`monitoring_source_endpoint_not_found`]).
    ///
    /// A Bedrock model is another service's resource and this emulator holds no Bedrock state
    /// to resolve it against, so a `BedrockModel` source is taken as named rather than checked
    /// against a store that could only answer "no" for every id.
    pub fn unresolved_monitoring_source(&self, source: &MonitoringSource) -> Option<String> {
        match source {
            MonitoringSource::SageMakerEndpoint(endpoint) => (!self
                .endpoints
                .contains_key(&endpoint.endpoint_name))
            .then(|| monitoring_source_endpoint_not_found(&endpoint.endpoint_name)),
            MonitoringSource::BedrockModel(_) => None,
        }
    }

    /// Drop every configuration whose deletion the clock has completed, and answer the ARNs
    /// dropped so the caller can record each removal.
    ///
    /// The one write a reporting operation may make about a delete: each removal was due at
    /// its stored instant whether or not anybody called, so materialising it leaves what a
    /// later caller sees unchanged.
    pub fn release_due_model_monitor_configs(&mut self, now: SystemTime) -> Vec<String> {
        let released: Vec<(String, String)> = self
            .model_monitor_configs
            .iter()
            .filter(|(_, config)| config.is_released(now))
            .map(|(key, _)| key.clone())
            .collect();
        released
            .into_iter()
            .filter_map(|key| self.model_monitor_configs.remove(&key))
            .map(|config| config.arn)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration created at `created_at`, as `CreateModelMonitorConfig` writes one.
    fn config(created_at: SystemTime) -> ModelMonitorConfig {
        ModelMonitorConfig {
            name: "monitor".to_string(),
            arn: resource_arn("us-east-1", MODEL_MONITOR_CONFIG_KIND, "monitor"),
            monitoring_source: MonitoringSource::BedrockModel(
                crate::ops::types::BedrockModelSource {
                    model_id: "anthropic.claude-v2".to_string(),
                    request_metadata: None,
                },
            ),
            evaluation_config: None,
            schedule_config: ModelMonitorScheduleConfig {
                schedule_expression: "rate(1 hour)".to_string(),
            },
            role_arn: format!(
                "arn:aws:iam::{}:role/service-role/monitor",
                ::engine::EMULATOR_ACCOUNT_ID
            ),
            tags: Vec::new(),
            client_token: None,
            status: MODEL_MONITOR_CONFIG_STATUS_CREATING.to_string(),
            status_reason: None,
            version: MODEL_MONITOR_CONFIG_FIRST_VERSION,
            created_at,
            updated_at: created_at,
            active_due_at: created_at + MODEL_MONITOR_CONFIG_ACTIVE_AFTER,
            release_due_at: None,
            update_client_token: None,
            executions: Vec::new(),
            next_run_due_at: Some(created_at + MODEL_MONITOR_CONFIG_ACTIVE_AFTER),
        }
    }

    /// The transition is owed by the CLOCK: it is not materialised before it falls due, it is
    /// materialised at or after the due instant, and a second settle at any later instant
    /// changes nothing — so a read never changes what a later caller sees.
    #[test]
    fn status_settles_only_once_the_span_is_over() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let span = MODEL_MONITOR_CONFIG_ACTIVE_AFTER;
        // Each case is (how long after the create the read arrives, the status it reports).
        let cases = [
            (Duration::ZERO, MODEL_MONITOR_CONFIG_STATUS_CREATING),
            (span / 2, MODEL_MONITOR_CONFIG_STATUS_CREATING),
            (span - Duration::from_millis(1), MODEL_MONITOR_CONFIG_STATUS_CREATING),
            (span, MODEL_MONITOR_CONFIG_STATUS_ACTIVE),
            (span + Duration::from_secs(60), MODEL_MONITOR_CONFIG_STATUS_ACTIVE),
        ];
        for (elapsed, expected) in cases {
            let mut subject = config(created_at);
            let settled = subject.settle_status(created_at + elapsed);
            assert_eq!(
                subject.status, expected,
                "case {elapsed:?} after the create: expected status {expected}, got {:?}",
                subject.status
            );
            assert_eq!(
                settled,
                expected == MODEL_MONITOR_CONFIG_STATUS_ACTIVE,
                "case {elapsed:?} after the create: expected the transition to be reported \
                 only when it happened, got settled={settled}"
            );
            // Settling again at the same instant is a no-op: a materialised move is not
            // materialised twice, and one not yet due is still not due.
            assert!(
                !subject.settle_status(created_at + elapsed),
                "case {elapsed:?} after the create: a second settle at the same instant \
                 reported another transition"
            );
        }
    }

    /// The configuration's own revision trail is untouched by the clock: a status move bumps
    /// neither `Version` nor `UpdatedAt`, which belong to updates of the configuration.
    #[test]
    fn settling_the_status_leaves_the_revision_trail_alone() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut subject = config(created_at);
        assert!(
            subject.settle_status(created_at + MODEL_MONITOR_CONFIG_ACTIVE_AFTER),
            "the transition was due, so settling it must report the move"
        );
        assert_eq!(
            subject.version, MODEL_MONITOR_CONFIG_FIRST_VERSION,
            "expected the version to stay at the created one, got {:?}",
            subject.version
        );
        assert_eq!(
            subject.updated_at, created_at,
            "expected UpdatedAt to stay at the create instant, got {:?}",
            subject.updated_at
        );
    }
}
