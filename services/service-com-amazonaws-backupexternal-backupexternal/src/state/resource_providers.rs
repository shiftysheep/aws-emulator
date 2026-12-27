// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE PROVIDERS an appliance holds, as stored.
//!
//! A resource provider is the external system an appliance protects — a vCenter, an MSSQL
//! server, a NAS share — and `CreateResourceProvider` mints one on a named appliance.
//! `GetResourceProvider` reads it back and `StartResourceProviderSync` starts the
//! synchronisation of its resource targets, both out of THIS record, so a create, a read and
//! a sync cannot disagree about an ARN, a configuration, a status or a timestamp.
//!
//! A provider belongs to the appliance its create named (`GetResourceProviderOutput$ApplianceArn`
//! is `@required`) and to the Region that create was signed for, which is the Region its own
//! ARN names, so an ARN of another Region resolves to nothing here.
//!
//! Every instant a transition falls due at is recorded on the record and compared against the
//! emulator's own clock ([`::service_common::clock`]), exactly as an appliance's is, so
//! nothing here sleeps and an emulator whose clock stands still owes nothing.

use super::*;

/// The resource type a resource provider's ARN names:
/// `arn:aws:backup-external:<region>:<account>:resource-provider:<type>/<id>`, per
/// `ResourceProviderArn`'s modelled pattern
/// `^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$`.
pub const RESOURCE_PROVIDER_RESOURCE_TYPE: &str = "resource-provider";

/// The values `ResourceProviderStatus` carries that this slice reaches
/// (`smithy_query(query="shape",shape="ResourceProviderStatus")`: `SYNCING | SYNC_COMPLETED |
/// SYNC_FAILED | MIGRATING | MIGRATION_FAILED | DELETING | DELETION_FAILED`).
///
/// `SYNCING` is where a provider starts: creating one starts the synchronisation of its
/// resource targets, and the model publishes no status for "created, nothing done yet".
pub const PROVIDER_STATUS_SYNCING: &str = "SYNCING";
/// See [`PROVIDER_STATUS_SYNCING`]: the status a provider reaches once a synchronisation of
/// its resource targets has completed.
pub const PROVIDER_STATUS_SYNC_COMPLETED: &str = "SYNC_COMPLETED";
/// See [`PROVIDER_STATUS_SYNCING`]: the status of a provider that is being deleted.
pub const PROVIDER_STATUS_DELETING: &str = "DELETING";
/// See [`PROVIDER_STATUS_SYNCING`]: the status of a provider that is being migrated to
/// another appliance.
pub const PROVIDER_STATUS_MIGRATING: &str = "MIGRATING";

/// The statuses a synchronisation may be started from: a provider that is on its way to
/// another appliance or out of the service altogether is not one whose resource targets can
/// be read ([`ResourceProvider::may_start_sync`]).
pub const PROVIDER_STATUSES_LEAVING: &[&str] = &[PROVIDER_STATUS_DELETING, PROVIDER_STATUS_MIGRATING];

/// How many resource providers this store holds at once.
///
/// `CreateResourceProvider` is the one operation of this service besides `CreateAppliance`
/// that models `ServiceQuotaExceededException` ("The request would exceed a service quota",
/// HTTP 402) and the model publishes no number for it, so this ceiling is the emulator's own:
/// a create past it is refused with that error and nothing is stored. Measured over the WHOLE
/// store rather than over one Region or one appliance, for the reason
/// [`MAX_LIVE_APPLIANCES`] gives, so what this emulator holds stays bounded by a constant.
pub const MAX_RESOURCE_PROVIDERS: usize = 50;

/// How many random bytes a resource provider's identifier is minted from: 16, rendered as 32
/// lowercase hexadecimal characters, which is inside the `[a-z0-9]{1,36}` its ARN's modelled
/// pattern admits (and where an appliance's `[a-zA-Z0-9-]{36}` UUID would not be: the
/// provider id admits no hyphen).
const PROVIDER_ID_BYTES: usize = 16;

/// The ARN of the resource provider `provider_id` of type `provider_type` in `region`:
/// `arn:aws:backup-external:<region>:<account>:resource-provider:<type slug>/<id>`.
///
/// The type SLUG is the `ResourceProviderType` value as an ARN spells it
/// ([`provider_type_slug`]), so the ARN names the kind of provider it addresses the way the
/// modelled pattern's `[a-z0-9-]{1,30}` segment does.
#[must_use]
pub fn resource_provider_arn(region: &str, provider_type: &str, provider_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!(
            "{RESOURCE_PROVIDER_RESOURCE_TYPE}:{}/{provider_id}",
            provider_type_slug(provider_type)
        ),
    )
}

/// The `ResourceProviderType` value `provider_type` as a resource provider's ARN spells it:
/// lowercase, with each underscore of the enumerated value written as the hyphen the ARN
/// segment's `[a-z0-9-]{1,30}` admits (`VMWARE_VCENTER` -> `vmware-vcenter`).
///
/// Derived from the value rather than tabled against it, so a type this service learns later
/// is spelled the same way without a table to update.
#[must_use]
pub fn provider_type_slug(provider_type: &str) -> String {
    provider_type.to_lowercase().replace('_', "-")
}

/// Mint the identifier a resource provider's ARN carries: [`PROVIDER_ID_BYTES`] bytes from
/// the system's random generator rendered as lowercase hexadecimal by the maintained `hex`
/// crate, which is inside the `[a-z0-9]{1,36}` the modelled `ResourceProviderArn` admits.
///
/// `None` when the system's generator cannot be read — a handler answers that with a modelled
/// server error rather than with a predictable identifier, exactly as
/// [`mint_appliance_id`] does.
#[must_use]
pub fn mint_resource_provider_id() -> Option<String> {
    Some(::hex::encode(random_bytes(PROVIDER_ID_BYTES)?))
}

/// One resource provider, as stored.
#[derive(Debug, Clone)]
pub struct ResourceProvider {
    /// The ARN this service minted for the provider; every answer about it carries this.
    pub arn: String,
    /// What the create asked for — the appliance, the name, the type, both configurations, the
    /// tag maps and the auto-delete window — held as the one record
    /// ([`ProviderCreateFingerprint`]), because no operation of this slice changes any of it and
    /// a repeat under one `ClientToken` is told from a reuse of that token by comparing exactly
    /// these parameters.
    pub requested: ProviderCreateFingerprint,
    /// The `ClientToken` the create that minted this provider carried, if any: a repeat under
    /// it is answered with this provider rather than minting a second one
    /// ([`ComAmazonawsBackupexternalBackupexternalState::resource_provider_for_client_token`]).
    pub client_token: Option<String>,
    /// `Status`: where the provider stands ([`PROVIDER_STATUS_SYNCING`]).
    pub status: String,
    /// The status transition the clock owes this provider, if any.
    pub pending: Option<PendingTransition>,
    /// `CreatedAt`.
    pub created_at: SystemTime,
    /// `UpdatedAt`: the instant a call last changed what the provider holds, and absent for
    /// one nothing has changed since it was created.
    pub updated_at: Option<SystemTime>,
    /// `LastSyncStartedAt`: when the provider's most recent synchronisation started.
    pub last_sync_started_at: Option<SystemTime>,
    /// `LastSyncCompletedAt`: when that synchronisation completed, and absent while one is
    /// still running.
    pub last_sync_completed_at: Option<SystemTime>,
}

impl ResourceProvider {
    /// A resource provider created now, from what a `CreateResourceProvider` request asked
    /// for.
    ///
    /// Stored `SYNCING` with the clock owing it `SYNC_COMPLETED` a span later: creating a
    /// provider starts the synchronisation of the resource targets it holds, so the provider
    /// a create hands back is one whose first synchronisation is already running.
    #[must_use]
    pub fn new(
        arn: String,
        requested: ProviderCreateFingerprint,
        client_token: Option<String>,
        now: Instant,
        now_at: SystemTime,
    ) -> Self {
        let mut provider = Self {
            arn,
            requested,
            client_token,
            status: PROVIDER_STATUS_SYNCING.to_string(),
            pending: None,
            created_at: now_at,
            // Nothing has changed the provider yet: the create is not an update of one.
            updated_at: None,
            last_sync_started_at: None,
            last_sync_completed_at: None,
        };
        provider.begin_sync(now, now_at);
        provider
    }

    /// The tags this provider holds, which are the ones its create carried: no operation of
    /// this slice changes them.
    #[must_use]
    pub fn tags(&self) -> &BTreeMap<String, String> {
        &self.requested.tags
    }

    /// Start a synchronisation of this provider's resource targets as of `now` / `now_at`:
    /// the provider enters `SYNCING`, the instant the synchronisation started is recorded,
    /// the instant the previous one completed is left behind, and the clock owes it
    /// `SYNC_COMPLETED` a span later.
    ///
    /// The one place a synchronisation is started, so the one a create starts and the one
    /// `StartResourceProviderSync` starts leave the same record behind.
    pub fn begin_sync(&mut self, now: Instant, now_at: SystemTime) {
        self.status = PROVIDER_STATUS_SYNCING.to_string();
        self.last_sync_started_at = Some(now_at);
        self.last_sync_completed_at = None;
        self.pending = Some(PendingTransition::due_after_span(
            PROVIDER_STATUS_SYNC_COMPLETED,
            now,
            now_at,
        ));
    }

    /// Materialise the status transition the clock already owes this provider by `now`, if
    /// any.
    ///
    /// A write every reader makes before it reports, for the reason [`Appliance::settle`]
    /// gives: the transition was owed at its due instant whether or not anybody called, so a
    /// synchronisation that has had its span completed at the instant it fell due rather
    /// than at the instant some later call noticed.
    pub fn settle(&mut self, now: Instant) {
        let Some(pending) = self.pending.as_ref().filter(|owed| now >= owed.due) else {
            return;
        };
        let reached = pending.status.clone();
        let reached_at = pending.due_at;
        self.pending = None;
        self.status = reached;
        if self.status == PROVIDER_STATUS_SYNC_COMPLETED {
            self.last_sync_completed_at = Some(reached_at);
        }
    }

    /// Whether a synchronisation of this provider's resource targets may be started.
    ///
    /// A provider that is being deleted or migrated is not one whose targets can be read
    /// ([`PROVIDER_STATUSES_LEAVING`]); one that is already synchronising starts another
    /// synchronisation, because `StartResourceProviderSync` is `@idempotent` and a
    /// synchronisation is repeatable.
    #[must_use]
    pub fn may_start_sync(&self) -> bool {
        !PROVIDER_STATUSES_LEAVING.contains(&self.status.as_str())
    }

    /// This record as `GetResourceProvider`'s answer.
    ///
    /// The AGENT members (`AgentVersionCurrent`, `AgentVersionLatest`,
    /// `AgentComplianceStatus`, `AgentUpgradeStatus`, `AgentUpgradeStatusMessage`) report
    /// what the agent deployed for this provider has reported, and no node of an appliance
    /// created through this API has come up to report one — the same reason
    /// [`Appliance::software_version`] gives — so they are absent rather than invented.
    /// `ProviderMetadata` describes what a synchronisation DISCOVERED on the external
    /// system (a datastore count, an OS name), which nothing in this emulator observes, so
    /// it is absent too. `StatusMessage` carries no message because no status this slice
    /// reaches is a failure with one.
    #[must_use]
    pub fn get_output(&self) -> GetResourceProviderOutput {
        GetResourceProviderOutput {
            agent_compliance_status: None,
            agent_upgrade_status: None,
            agent_upgrade_status_message: None,
            agent_version_current: None,
            agent_version_latest: None,
            appliance_arn: self.requested.appliance_arn.clone(),
            arn: self.arn.clone(),
            created_at: timestamp(self.created_at),
            last_sync_started_at: self.last_sync_started_at.map(timestamp),
            last_sync_completed_at: self.last_sync_completed_at.map(timestamp),
            name: self.requested.name.clone(),
            provider_configuration: self.requested.provider_configuration.clone(),
            provider_metadata: None,
            provider_type: self.requested.provider_type.clone(),
            secret_configuration_arn: self.requested.secret_configuration_arn.clone(),
            status: self.status.clone(),
            status_message: None,
            target_configuration: self.requested.target_configuration.clone(),
            target_tags_on_create: Some(
                self.requested
                    .target_tags_on_create
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            ),
            target_tag_keys_to_sync: Some(self.requested.target_tag_keys_to_sync.clone()),
            auto_delete_not_found_targets_after_days: self
                .requested
                .auto_delete_not_found_targets_after_days,
            updated_at: self.updated_at.map(timestamp),
        }
    }
}

/// The parameters one `CreateResourceProvider` request asked for: every member of the request
/// except the `ClientToken` itself, which identifies the request rather than describing it.
///
/// The same role [`CreateRequestFingerprint`] plays for an appliance create, and the record a
/// provider is built from ([`ResourceProvider::new`]), so what a repeat under one token is
/// compared against is exactly what the provider was created from.
///
/// The two modelled CONFIGURATION unions carry no equality of their own, so they are compared
/// by the rendering the store holds them in ([`ProviderCreateFingerprint::configuration_digest`]).
#[derive(Debug, Clone)]
pub struct ProviderCreateFingerprint {
    /// `ApplianceArn`.
    pub appliance_arn: String,
    /// `Name`.
    pub name: Option<String>,
    /// `ProviderType`.
    pub provider_type: String,
    /// `ProviderConfiguration`.
    pub provider_configuration: ResourceProviderConfiguration,
    /// `SecretConfigurationArn`.
    pub secret_configuration_arn: Option<String>,
    /// `TargetConfiguration`.
    pub target_configuration: ResourceTargetConfigurations,
    /// `TargetTagsOnCreate`, keyed by tag key, so one map and the same map in another order
    /// are one request.
    pub target_tags_on_create: BTreeMap<String, String>,
    /// `TargetTagKeysToSync`, whose ORDER is part of the request as much as its contents are.
    pub target_tag_keys_to_sync: Vec<String>,
    /// `AutoDeleteNotFoundTargetsAfterDays`.
    pub auto_delete_not_found_targets_after_days: Option<i32>,
    /// `Tags`, keyed by tag key.
    pub tags: BTreeMap<String, String>,
}

impl ProviderCreateFingerprint {
    /// The two configuration unions as the store renders them, which is how two requests are
    /// compared about them: the modelled unions derive no equality, and their rendering holds
    /// every member either carries, so two requests whose renderings agree asked for the same
    /// configuration. Nothing of it reaches the wire — it is compared, never reported.
    #[must_use]
    pub fn configuration_digest(&self) -> String {
        format!(
            "{:?}{CURSOR_SEPARATOR}{:?}",
            self.provider_configuration, self.target_configuration
        )
    }
}

/// Two requests are the same request exactly when every parameter besides the token matches,
/// the configurations compared by [`ProviderCreateFingerprint::configuration_digest`].
impl PartialEq for ProviderCreateFingerprint {
    fn eq(&self, other: &Self) -> bool {
        self.appliance_arn == other.appliance_arn
            && self.name == other.name
            && self.provider_type == other.provider_type
            && self.secret_configuration_arn == other.secret_configuration_arn
            && self.target_tags_on_create == other.target_tags_on_create
            && self.target_tag_keys_to_sync == other.target_tag_keys_to_sync
            && self.auto_delete_not_found_targets_after_days
                == other.auto_delete_not_found_targets_after_days
            && self.tags == other.tags
            && self.configuration_digest() == other.configuration_digest()
    }
}

impl Eq for ProviderCreateFingerprint {}

/// What a `ClientToken` a provider create presented resolves to — the three answers
/// [`ClientTokenAnswer`] names, about a resource provider.
#[derive(Debug)]
pub enum ProviderTokenAnswer<'a> {
    /// No create of this Region has been answered under this token, so the create mints a
    /// provider.
    Unused,
    /// The same request has already been answered under this token: it is answered with the
    /// provider that call minted, and mints no second one.
    Replay(&'a ResourceProvider),
    /// The token has been used, with OTHER parameters: the create is refused and writes
    /// nothing ([`client_token_reused_with_other_parameters`]).
    Reused,
}

impl ComAmazonawsBackupexternalBackupexternalState {
    /// Materialise every status transition the clock owes any stored resource provider by
    /// `now`.
    ///
    /// Bounded by [`MAX_RESOURCE_PROVIDERS`], so the walk one request takes over the
    /// providers is bounded by a constant.
    pub fn settle_resource_providers(&mut self, now: Instant) {
        for provider in self.resource_providers.values_mut() {
            provider.settle(now);
        }
    }

    /// The resource provider `arn` names in `region`, or `None` when this emulator holds no
    /// such provider there.
    ///
    /// A provider belongs to the Region its create was signed for — the Region its own ARN
    /// names — so a request signed for another Region resolves it no more than an ARN that
    /// was never minted does, exactly as [`Self::appliance`] reads an appliance.
    #[must_use]
    pub fn resource_provider(&self, region: &str, arn: &str) -> Option<&ResourceProvider> {
        if !arn_is_in_region(arn, region) {
            return None;
        }
        self.resource_providers.get(arn)
    }

    /// The resource provider `arn` names in `region` for a caller that may change it, or
    /// `None` when this emulator holds no such provider there.
    pub fn resource_provider_mut(
        &mut self,
        region: &str,
        arn: &str,
    ) -> Option<&mut ResourceProvider> {
        if !arn_is_in_region(arn, region) {
            return None;
        }
        self.resource_providers.get_mut(arn)
    }

    /// How many resource providers this store holds, which is what a create is measured
    /// against ([`MAX_RESOURCE_PROVIDERS`]).
    #[must_use]
    pub fn resource_provider_count(&self) -> usize {
        self.resource_providers.len()
    }

    /// What a `ClientToken` presented in `region` with the parameters `fingerprint` describes
    /// resolves to ([`ProviderTokenAnswer`]).
    ///
    /// The token is read off the providers themselves rather than out of a store of its own:
    /// each holds the token its create carried, and the walk over them is bounded by
    /// [`MAX_RESOURCE_PROVIDERS`]. A token resolves only within the Region it was presented in,
    /// because the provider it minted belongs to that Region.
    #[must_use]
    pub fn resource_provider_for_client_token(
        &self,
        region: &str,
        client_token: &str,
        requested: &ProviderCreateFingerprint,
    ) -> ProviderTokenAnswer<'_> {
        let Some(held) = self
            .resource_providers
            .values()
            .filter(|provider| arn_is_in_region(&provider.arn, region))
            .find(|provider| provider.client_token.as_deref() == Some(client_token))
        else {
            return ProviderTokenAnswer::Unused;
        };
        if &held.requested != requested {
            return ProviderTokenAnswer::Reused;
        }
        ProviderTokenAnswer::Replay(held)
    }

    /// Store `provider` under its own ARN.
    pub fn insert_resource_provider(&mut self, provider: ResourceProvider) {
        self.resource_providers
            .insert(provider.arn.clone(), provider);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a provider's ARN names the Region, the account, the kind of provider and the
    /// identifier this service minted for it, inside `ResourceProviderArn`'s modelled pattern.
    ///
    /// The rows span every `ResourceProviderType` the model publishes, so the type slug is
    /// asserted for each rather than for the one a test happened to pick.
    #[test]
    fn a_provider_arn_spells_every_modelled_provider_type() {
        for provider_type in crate::ops::types::RESOURCE_PROVIDER_TYPE_VALUES {
            let slug = provider_type_slug(provider_type);
            assert!(
                !slug.is_empty()
                    && slug.len() <= 30
                    && slug
                        .chars()
                        .all(|character| character.is_ascii_lowercase()
                            || character.is_ascii_digit()
                            || character == '-'),
                "case {provider_type:?}: the ARN segment must be inside [a-z0-9-]{{1,30}}, \
                 got {slug:?}"
            );
            let arn = resource_provider_arn("us-east-1", provider_type, "0123456789abcdef");
            assert_eq!(
                ::service_common::arn::resource_id_of_type(&arn, RESOURCE_PROVIDER_RESOURCE_TYPE),
                Some(format!("{slug}/0123456789abcdef").as_str()),
                "case {provider_type:?}: the ARN must name the provider by type and id, \
                 got {arn:?}"
            );
        }
    }

    /// RULE: the identifier a provider's ARN carries is unpredictable and inside the
    /// `[a-z0-9]{1,36}` its ARN admits — which admits no hyphen, so an appliance's UUID
    /// layout is not one.
    #[test]
    fn a_minted_provider_id_is_inside_the_modelled_character_class() {
        let first = mint_resource_provider_id().expect("the system generator can be read");
        let second = mint_resource_provider_id().expect("the system generator can be read");
        for minted in [&first, &second] {
            assert!(
                !minted.is_empty()
                    && minted.len() <= 36
                    && minted
                        .chars()
                        .all(|character| character.is_ascii_lowercase()
                            || character.is_ascii_digit()),
                "expected an id inside [a-z0-9]{{1,36}}, got {minted:?}"
            );
        }
        assert_ne!(
            first, second,
            "two minted identifiers must differ, got {first:?} twice"
        );
    }

    /// RULE: two provider creates are the same request exactly when every parameter besides
    /// the token matches — including the CONFIGURATIONS, which carry no equality of their own.
    ///
    /// The rows differ along one parameter each: a scalar, a collection, a collection's
    /// order, and each of the two configuration unions.
    #[test]
    fn a_provider_fingerprint_differs_along_every_parameter_of_the_request() {
        let base = ProviderCreateFingerprint {
            appliance_arn: appliance_arn("us-east-1", "00000000-0000-4000-8000-000000000000"),
            name: Some("vcenter-one".to_string()),
            provider_type: "VMWARE_VCENTER".to_string(),
            provider_configuration: ResourceProviderConfiguration::VmwareVcenter(
                crate::ops::types::ResourceProviderConfigurationForVmwareVcenter {
                    endpoint: "https://vcenter.example.internal".to_string(),
                    ..Default::default()
                },
            ),
            secret_configuration_arn: None,
            target_configuration: ResourceTargetConfigurations::default(),
            target_tags_on_create: BTreeMap::from([("team".to_string(), "orders".to_string())]),
            target_tag_keys_to_sync: vec!["team".to_string(), "stage".to_string()],
            auto_delete_not_found_targets_after_days: Some(7),
            tags: BTreeMap::from([("owner".to_string(), "platform".to_string())]),
        };
        assert_eq!(
            base,
            base.clone(),
            "a request must be equal to itself, got {base:?}"
        );

        let mut changed: Vec<(&str, ProviderCreateFingerprint)> = Vec::new();
        let mut row = base.clone();
        row.name = Some("renamed".to_string());
        changed.push(("the name", row));
        let mut row = base.clone();
        row.provider_type = "VMWARE_ESXI".to_string();
        changed.push(("the provider type", row));
        let mut row = base.clone();
        row.provider_configuration = ResourceProviderConfiguration::VmwareVcenter(
            crate::ops::types::ResourceProviderConfigurationForVmwareVcenter {
                endpoint: "https://other.example.internal".to_string(),
                ..Default::default()
            },
        );
        changed.push(("the provider configuration", row));
        let mut row = base.clone();
        row.target_configuration = ResourceTargetConfigurations {
            vmware_vm: Some(crate::ops::types::ResourceTargetConfigurationForVmwareVm {
                backup_consistency: Some("CRASH_CONSISTENT".to_string()),
            }),
            ..Default::default()
        };
        changed.push(("the target configuration", row));
        let mut row = base.clone();
        row.target_tag_keys_to_sync.reverse();
        changed.push(("the order of the synchronised tag keys", row));
        let mut row = base.clone();
        row.target_tags_on_create
            .insert("stage".to_string(), "beta".to_string());
        changed.push(("another tag on create", row));
        let mut row = base.clone();
        row.auto_delete_not_found_targets_after_days = None;
        changed.push(("no auto-delete window", row));
        let mut row = base.clone();
        row.tags.clear();
        changed.push(("no tag at all", row));

        for (case, other) in changed {
            assert_ne!(
                base, other,
                "case {case:?}: a request differing in {case} is another request, \
                 got {other:?}"
            );
        }
    }
}
