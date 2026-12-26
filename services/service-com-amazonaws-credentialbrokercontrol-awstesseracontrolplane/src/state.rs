// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-credentialbrokercontrol-awstesseracontrolplane service:
//! the credential provider pools of this account, and the credential providers
//! nested in them.
//!
//! Everything the pool -> provider lifecycle reports is read out of here, and every
//! rule the lifecycle enforces lives here rather than in one `ops/` file, so the
//! create, the read, the list and the delete cannot drift apart about it:
//!
//! * the identifiers: a pool and a provider are addressed EITHER by the id this
//!   store minted or by the ARN it composed ([`pool_id_from_identifier`],
//!   [`provider_ref_from_identifier`]), and both spellings resolve to the same
//!   record;
//! * the asynchronous lifecycle: a create answers with a transitional status and
//!   the record carries the instant the clock owes it its terminal one
//!   ([`PendingTransition`]); a delete answers `DELETING` and the record carries
//!   the instant it owes its own removal. Nothing sleeps — whichever later call
//!   reads the store materialises what is due ([`settle`](ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState::settle));
//! * the uniqueness rules: a pool name is unique in the account and a provider
//!   name is unique in its pool, and a repeated `clientToken` replays the record it
//!   created rather than creating a second one;
//! * the wording of every refusal the operations share.

pub mod declared_bounds;
pub mod managed_secrets;
pub mod pool_encryption;
pub mod provider_configuration;
pub mod service_principal_call;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    ConflictException, CredentialProviderConfigurationOutput, CredentialProviderPoolSummary,
    CredentialProviderSummary, CreateCredentialProviderOutput, CreateCredentialProviderPoolOutput,
    DeleteCredentialProviderOutput, DeleteCredentialProviderPoolOutput, EncryptionConfiguration,
    GetCredentialProviderOutput, GetCredentialProviderPoolOutput, IdentityCenterConfiguration,
    ResourceNotFoundException, ServiceQuotaExceededException, UpdateCredentialProviderOutput,
    UpdateCredentialProviderPoolOutput, ValidationException,
};

/// The Region a request that named none is served in, which is the Region an
/// emulator defaults to.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The `arnNamespace` of this service (`smithy_query(query="service_info")`), which
/// is the service segment of every ARN it composes.
pub const ARN_SERVICE: &str = "credentialbroker";

/// The ARN resource type of a `CredentialProviderPool`, as its own ARN template
/// spells it (`CredentialProviderPoolArn`'s pattern).
pub const POOL_ARN_TYPE: &str = "credentialproviderpool";

/// The ARN resource type of a `CredentialProvider`, nested under the pool that
/// holds it (`CredentialProviderArn`'s pattern).
pub const PROVIDER_ARN_TYPE: &str = "credentialprovider";

/// The longest resource id this service mints, from the one form a
/// `CredentialProviderPoolId` and a `CredentialProviderId` share
/// (`^[a-z0-9]{1,64}$`).
pub const RESOURCE_ID_MAX: usize = 64;

/// The `Status`/`ProviderStatus` value a create answers with: "Creation is
/// asynchronous. The operation returns the pool with a transitional `status`".
pub const STATUS_CREATING: &str = "CREATING";
/// The terminal status a create settles to.
pub const STATUS_READY: &str = "READY";
/// The status a delete answers with: "Deletion is asynchronous; the pool
/// transitions to DELETING."
pub const STATUS_DELETING: &str = "DELETING";
/// The `Status`/`ProviderStatus` value an accepted update answers with: "The update
/// is applied asynchronously … The operation returns the pool with a transitional
/// `status`."
pub const STATUS_UPDATING: &str = "UPDATING";

/// `ProviderType` for a provider created with `oauthConfiguration`.
pub const PROVIDER_TYPE_OAUTH: &str = "OAUTH";
/// `ProviderType` for a provider created with `apiKeyConfiguration`.
pub const PROVIDER_TYPE_API_KEY: &str = "API_KEY";

/// `ConflictExceptionReason` for a name the account (or the pool) already holds.
pub const REASON_RESOURCE_ALREADY_EXISTS: &str = "RESOURCE_ALREADY_EXISTS";
/// `ConflictExceptionReason` for a resource whose current status cannot serve the
/// request.
pub const REASON_RESOURCE_STATE_CONFLICT: &str = "RESOURCE_STATE_CONFLICT";
/// `ValidationExceptionReason` for a `clientToken` replayed with other parameters.
pub const REASON_IDEMPOTENT_PARAMETER_MISMATCH: &str = "IDEMPOTENT_PARAMETER_MISMATCH";
/// `ValidationExceptionReason` for a field the request had to carry and did not.
pub const REASON_MISSING_REQUIRED_FIELD: &str = "MISSING_REQUIRED_FIELD";
/// `ValidationExceptionReason` for a field whose value cannot be served.
pub const REASON_INVALID_FIELD_VALUE: &str = "INVALID_FIELD_VALUE";
/// `ValidationExceptionReason` for a reference to a secret that cannot be read.
pub const REASON_INVALID_SECRET_REFERENCE: &str = "INVALID_SECRET_REFERENCE";
/// `ValidationExceptionReason` for a request whose fields are each valid on their own
/// but whose combination the service does not serve: "every field is individually
/// valid, but the service does not support this combination".
pub const REASON_UNSUPPORTED_CONFIGURATION: &str = "UNSUPPORTED_CONFIGURATION";
/// `ValidationExceptionReason` for a customer-managed KMS key identifier that names
/// no key this account and Region hold.
pub const REASON_KMS_KEY_NOT_FOUND: &str = "KMS_KEY_NOT_FOUND";

/// `EncryptionSource` for a provider that uses whatever its pool uses.
pub const ENCRYPTION_SOURCE_INHERITED: &str = "INHERITED";
/// `EncryptionSource` for a provider that overrides its pool's key with its own.
pub const ENCRYPTION_SOURCE_PROVIDER_OVERRIDE: &str = "PROVIDER_OVERRIDE";

/// The most credential provider pools this emulator holds for the account.
///
/// CHOSEN: the API publishes no quota, and the model declares
/// `ServiceQuotaExceededException` for the creates, so there is a bound to serve.
/// It is also the emulator's OWN bound — a caller can create a pool as often as it
/// likes, so without one this store would grow in the number of requests served.
pub const POOL_QUOTA: usize = 100;

/// The most credential providers this emulator holds in one pool; CHOSEN for the
/// same reason as [`POOL_QUOTA`].
pub const PROVIDERS_PER_POOL_QUOTA: usize = 100;

/// The service code the account's quotas for this service are held under, which is
/// this service's own signing name (`smithy_query(query="service_info")`).
pub const SERVICE_CODE: &str = ARN_SERVICE;

/// The most tags one taggable resource carries, from the length of the tag set
/// itself (`smithy_query(query="shape",shape="TagMap")`, `length 0..50`): a tag
/// listing reports that same map, so a resource cannot hold more tags than the map
/// admits.
pub const TAGS_PER_RESOURCE_MAX: usize = 50;

/// How long after the call that started it a lifecycle transition falls due.
///
/// Create and delete are asynchronous ("the operation returns the pool with a
/// transitional `status`", "poll `GetCredentialProviderPool` until it returns a
/// resource-not-found error"), so the transient status has to be observable: the
/// span is deliberately NOT zero, and a caller acting straight after the call sees
/// `CREATING` or `DELETING`. The instant is stored on the record and materialised
/// by whichever later call reads it — nothing sleeps.
pub const LIFECYCLE_TRANSITION: Duration = Duration::from_secs(3);

/// A lifecycle instant as this service MINTS it: `at` at the granularity the service
/// reports its `createdAt`/`updatedAt` in.
///
/// Those members target `smithy.api#Timestamp` with no `timestampFormat`, which
/// `restJson1` serializes as epoch seconds, and the service mints them at
/// whole-second granularity, so a response carries a plain epoch-seconds value and
/// never the sub-second tail of the clock that read it. Applied once, where a record
/// is written, so every projection of that record — the create, the read, the
/// listing, the update — inherits it, and so does every instant derived from it
/// ([`PendingTransition::owed_from`], whose span is whole seconds).
pub fn lifecycle_instant(at: SystemTime) -> SystemTime {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since_epoch) => SystemTime::UNIX_EPOCH + Duration::from_secs(since_epoch.as_secs()),
        // An instant before the epoch is not one this store mints: it is left as it
        // came rather than rounded in an unstated direction.
        Err(_) => at,
    }
}

/// How many providers one `ListCredentialProviders` page carries when the request
/// asks for no `maxResults`.
///
/// CHOSEN: the model publishes no default and no bound for `maxResults` — only
/// that "the service might return fewer than the number you request even when more
/// results are available". A hundred is small enough to page a large pool and
/// large enough that an ordinary pool comes back in one call.
pub const DEFAULT_PAGE_SIZE: usize = 100;

/// The largest page `ListCredentialProviders` serves, whatever `maxResults` asks
/// for. CHOSEN for the same reason as [`DEFAULT_PAGE_SIZE`].
pub const MAX_PAGE_SIZE: usize = 100;

/// `arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/<poolId>` —
/// the ARN of the pool `pool_id`, in the one spelling `CredentialProviderPoolArn`
/// admits.
pub fn pool_arn(region: &str, pool_id: &str) -> String {
    ::engine::emulator_arn(ARN_SERVICE, region, &format!("{POOL_ARN_TYPE}/{pool_id}"))
}

/// The ARN of the provider `provider_id` of the pool `pool_id`: the provider
/// nested under its parent, as `CredentialProviderArn`'s pattern requires.
pub fn provider_arn(region: &str, pool_id: &str, provider_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{POOL_ARN_TYPE}/{pool_id}/{PROVIDER_ARN_TYPE}/{provider_id}"),
    )
}

/// The signing region of the request being served, which is the Region the
/// resources it creates belong to.
///
/// The Region travels in the SigV4 credential scope; a request carrying no usable
/// `Authorization` header is served in [`DEFAULT_REGION`].
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The pool id a `credentialProviderPoolIdentifier` names: the identifier itself
/// when it is an id, or the id embedded in it when it is a pool ARN.
///
/// "Accepts either the pool's ARN or its service-generated ID; both refer to the
/// same pool." An ARN that is not a pool ARN of this service names no pool.
pub fn pool_id_from_identifier(identifier: &str) -> Option<String> {
    let Some(rest) = identifier.strip_prefix(ARN_PREFIX) else {
        return Some(identifier.to_string());
    };
    // partition : service : region : account : resource
    let resource = rest.splitn(5, ':').nth(4)?;
    let mut segments = resource.split('/');
    (segments.next()? == POOL_ARN_TYPE).then_some(())?;
    let pool_id = segments.next()?;
    // A pool ARN ends at the pool: anything further is another resource's ARN.
    if segments.next().is_some() || pool_id.is_empty() {
        return None;
    }
    Some(pool_id.to_string())
}

/// The provider a `credentialProviderIdentifier` names: the pool the ARN embeds
/// (`None` when the identifier is a bare id) and the provider id.
///
/// "Accepts either the provider's ARN or its service-generated ID; both refer to
/// the same provider." The pool an ARN embeds is reported so a caller that named a
/// provider of ANOTHER pool is answered the same way as one that named a provider
/// nobody holds.
pub fn provider_ref_from_identifier(identifier: &str) -> Option<(Option<String>, String)> {
    let Some(rest) = identifier.strip_prefix(ARN_PREFIX) else {
        return Some((None, identifier.to_string()));
    };
    let resource = rest.splitn(5, ':').nth(4)?;
    let mut segments = resource.split('/');
    (segments.next()? == POOL_ARN_TYPE).then_some(())?;
    let pool_id = segments.next()?;
    (segments.next()? == PROVIDER_ARN_TYPE).then_some(())?;
    let provider_id = segments.next()?;
    if segments.next().is_some() || pool_id.is_empty() || provider_id.is_empty() {
        return None;
    }
    Some((Some(pool_id.to_string()), provider_id.to_string()))
}

/// The prefix every ARN carries, which is what tells an ARN identifier from an id
/// (`CredentialProviderPoolIdentifier` admits either).
const ARN_PREFIX: &str = "arn:";

/// A change the clock owes a record: the instant it falls due, and what it does to
/// the record from then on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTransition {
    pub due: SystemTime,
    pub owed: OwedChange,
}

impl PendingTransition {
    /// The transition owed [`LIFECYCLE_TRANSITION`] after `started`.
    pub fn owed_from(started: SystemTime, owed: OwedChange) -> Self {
        Self {
            due: started + LIFECYCLE_TRANSITION,
            owed,
        }
    }
}

/// What the clock owes a record at [`PendingTransition::due`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwedChange {
    /// The record carries this status from the due instant on: the `READY` a
    /// create is owed.
    Status(String),
    /// The record is gone from the store from the due instant on: the removal an
    /// accepted delete is owed, which is what makes `DELETING` observable at all.
    Removal,
}

/// One credential provider, as `CreateCredentialProvider` persisted it.
///
/// No secret VALUE is here: a provider's API key and client secrets live in the
/// Secrets Manager secrets [`managed_secrets`] put them in, and what is stored is
/// the configuration as a read reports it — ARNs of those secrets, never values.
#[derive(Debug, Clone)]
pub struct Provider {
    pub id: String,
    pub arn: String,
    pub pool_id: String,
    pub name: String,
    /// `OAUTH` or `API_KEY`, fixed by the configuration member the create set.
    pub provider_type: String,
    pub status: String,
    pub status_reason: Option<String>,
    pub provider_configuration: CredentialProviderConfigurationOutput,
    /// The issuer identifier of the authorization server this provider's vendor
    /// configuration names, as the create that stored it derived it
    /// ([`provider_configuration::authorization_server_issuer`]), when that
    /// configuration names one.
    ///
    /// Not a member of any output shape of this API — no read reports it — so it is
    /// held here for the broker's DATA plane, which obtains tokens from that server
    /// and has only the provider's record to learn it from.
    pub authorization_server_issuer: Option<String>,
    /// The discriminator the secrets this service manages for THIS provider are named
    /// with ([`managed_secrets::managed_secret_name`]): minted once, by the create
    /// that minted the provider, and kept here so a later write of the provider's
    /// material goes into the secret of the same name rather than leaving a second
    /// secret behind it.
    pub managed_secret_discriminator: String,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The status change the clock owes this provider, if any.
    pub pending: Option<PendingTransition>,
}

impl Provider {
    /// Whether the clock owes this provider its own removal by `now`.
    fn removal_due(&self, now: SystemTime) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.owed == OwedChange::Removal && pending.due <= now)
    }

    /// Materialise whatever the clock owes this provider by `now`. A removal is
    /// NOT applied here — the pool owns the provider map, so it does that.
    fn settle(&mut self, now: SystemTime) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        if pending.due > now {
            return;
        }
        if let OwedChange::Status(status) = pending.owed {
            self.status = status;
            self.updated_at = pending.due;
            self.pending = None;
        }
    }

    /// This provider as `CreateCredentialProvider`'s response envelope.
    pub fn create_output(&self) -> CreateCredentialProviderOutput {
        CreateCredentialProviderOutput {
            credential_provider_arn: self.arn.clone(),
            credential_provider_id: self.id.clone(),
            credential_provider_pool_id: self.pool_id.clone(),
            name: self.name.clone(),
            provider_type: self.provider_type.clone(),
            status: self.status.clone(),
            provider_configuration: Some(self.provider_configuration.clone()),
            status_reason: self.status_reason.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
            // An absent map and an empty one are different values to a client: a
            // provider carrying no tags has no `tags` member at all, since this
            // service reports tags only where it has them.
            tags: (!self.tags.is_empty()).then(|| self.tags.clone()),
        }
    }

    /// This provider as `GetCredentialProvider`'s response envelope. The read
    /// carries no tags: "The response does not include the provider's tags."
    pub fn get_output(&self) -> GetCredentialProviderOutput {
        GetCredentialProviderOutput {
            credential_provider_arn: self.arn.clone(),
            credential_provider_id: self.id.clone(),
            credential_provider_pool_id: self.pool_id.clone(),
            name: self.name.clone(),
            provider_type: self.provider_type.clone(),
            status: self.status.clone(),
            provider_configuration: Some(self.provider_configuration.clone()),
            status_reason: self.status_reason.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }

    /// This provider as `UpdateCredentialProvider`'s response envelope.
    pub fn update_output(&self) -> UpdateCredentialProviderOutput {
        UpdateCredentialProviderOutput {
            credential_provider_arn: self.arn.clone(),
            credential_provider_id: self.id.clone(),
            credential_provider_pool_id: self.pool_id.clone(),
            name: self.name.clone(),
            provider_type: self.provider_type.clone(),
            status: self.status.clone(),
            provider_configuration: Some(self.provider_configuration.clone()),
            status_reason: self.status_reason.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }

    /// This provider as `DeleteCredentialProvider`'s response envelope.
    pub fn delete_output(&self) -> DeleteCredentialProviderOutput {
        DeleteCredentialProviderOutput {
            credential_provider_arn: self.arn.clone(),
            credential_provider_id: self.id.clone(),
            credential_provider_pool_id: self.pool_id.clone(),
            provider_type: self.provider_type.clone(),
            status: self.status.clone(),
        }
    }

    /// This provider as one `ListCredentialProviders` item: "a summary that omits
    /// the provider's type-specific configuration".
    pub fn summary(&self) -> CredentialProviderSummary {
        CredentialProviderSummary {
            credential_provider_arn: self.arn.clone(),
            credential_provider_id: self.id.clone(),
            credential_provider_pool_id: self.pool_id.clone(),
            name: self.name.clone(),
            provider_type: self.provider_type.clone(),
            status: self.status.clone(),
            status_reason: self.status_reason.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }
}

/// One credential provider pool, as `CreateCredentialProviderPool` persisted it.
#[derive(Debug, Clone)]
pub struct Pool {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub status: String,
    pub status_reason: Option<String>,
    /// How the cached tokens of this pool's providers are encrypted at rest, as the
    /// pool HOLDS it: a pool whose create named none is on the service-managed variant
    /// ([`pool_encryption::or_service_managed`]), so there is always one to report.
    pub encryption_configuration: EncryptionConfiguration,
    pub identity_center_configuration: Option<IdentityCenterConfiguration>,
    /// The IAM Identity Center application created for this pool, when one has
    /// been. This emulator creates no Identity Center application, so it reports
    /// none: the member says an application EXISTS, and none does.
    pub identity_center_application_arn: Option<String>,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The change the clock owes this pool, if any.
    pub pending: Option<PendingTransition>,
    /// The providers of this pool, in the order their ids were minted — the stable
    /// total order `ListCredentialProviders` pages through. They live on the pool
    /// because they belong to it, and the pool is deletable only once this map is
    /// empty, so a pool never takes a provider away with it.
    pub providers: BTreeMap<String, Provider>,
    /// `clientToken` -> the provider id that token created, so a repeated create
    /// replays the provider it made.
    pub provider_client_tokens: BTreeMap<String, String>,
}

impl Pool {
    /// Whether the clock owes this pool its own removal by `now`.
    fn removal_due(&self, now: SystemTime) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.owed == OwedChange::Removal && pending.due <= now)
    }

    /// Materialise whatever the clock owes this pool and its providers by `now`.
    /// The POOL's own removal is not applied here — the store owns the pool, so it
    /// does that — but a PROVIDER's is, because this pool owns the provider map.
    fn settle(&mut self, now: SystemTime) {
        if let Some(pending) = self.pending.clone() {
            if pending.due <= now {
                if let OwedChange::Status(status) = pending.owed {
                    self.status = status;
                    self.updated_at = pending.due;
                    self.pending = None;
                }
            }
        }
        for provider in self.providers.values_mut() {
            provider.settle(now);
        }
        let gone: Vec<String> = self
            .providers
            .iter()
            .filter(|(_, provider)| provider.removal_due(now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.providers.remove(&id);
            // An idempotency token outlives nothing: replaying the create of a
            // provider that is gone creates a new provider, as it does for a token
            // never used.
            self.provider_client_tokens
                .retain(|_, provider_id| *provider_id != id);
        }
    }

    /// The provider of this pool named `name`, if it holds one.
    ///
    /// Scanned rather than indexed: a provider name "must be unique among the
    /// providers that currently exist in the same pool", and the providers of one
    /// pool are the only candidates, so the one source of truth is the provider
    /// map itself — an index beside it could disagree with it.
    pub fn provider_named(&self, name: &str) -> Option<&Provider> {
        self.providers
            .values()
            .find(|provider| provider.name == name)
    }

    /// This pool as `CreateCredentialProviderPool`'s response envelope.
    pub fn create_output(&self) -> CreateCredentialProviderPoolOutput {
        CreateCredentialProviderPoolOutput {
            credential_provider_pool_arn: self.arn.clone(),
            credential_provider_pool_id: self.id.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            encryption_configuration: Some(self.encryption_configuration.clone()),
            identity_center_configuration: self.identity_center_configuration.clone(),
            identity_center_application_arn: self.identity_center_application_arn.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }

    /// This pool as `GetCredentialProviderPool`'s response envelope. The read
    /// carries no tags: "The response does not include the pool's tags."
    pub fn get_output(&self) -> GetCredentialProviderPoolOutput {
        GetCredentialProviderPoolOutput {
            credential_provider_pool_arn: self.arn.clone(),
            credential_provider_pool_id: self.id.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            encryption_configuration: Some(self.encryption_configuration.clone()),
            identity_center_configuration: self.identity_center_configuration.clone(),
            identity_center_application_arn: self.identity_center_application_arn.clone(),
            status_reason: self.status_reason.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }

    /// This pool as one `ListCredentialProviderPools` item: a summary that omits the
    /// pool's configurations, which a read of the pool itself reports.
    pub fn summary(&self) -> CredentialProviderPoolSummary {
        CredentialProviderPoolSummary {
            credential_provider_pool_arn: self.arn.clone(),
            credential_provider_pool_id: self.id.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }

    /// This pool as `UpdateCredentialProviderPool`'s response envelope.
    pub fn update_output(&self) -> UpdateCredentialProviderPoolOutput {
        UpdateCredentialProviderPoolOutput {
            credential_provider_pool_arn: self.arn.clone(),
            credential_provider_pool_id: self.id.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            encryption_configuration: Some(self.encryption_configuration.clone()),
            identity_center_configuration: self.identity_center_configuration.clone(),
            identity_center_application_arn: self.identity_center_application_arn.clone(),
            created_at: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            updated_at: Some(::aws_smithy_types::DateTime::from(self.updated_at)),
        }
    }

    /// This pool as `DeleteCredentialProviderPool`'s response envelope.
    pub fn delete_output(&self) -> DeleteCredentialProviderPoolOutput {
        DeleteCredentialProviderPoolOutput {
            credential_provider_pool_arn: self.arn.clone(),
            credential_provider_pool_id: self.id.clone(),
            status: self.status.clone(),
        }
    }
}

/// What a create supplies for a new pool, beside the identifiers the store mints.
#[derive(Debug, Clone, Default)]
pub struct NewPool {
    pub name: String,
    pub client_token: Option<String>,
    pub encryption_configuration: Option<EncryptionConfiguration>,
    pub identity_center_configuration: Option<IdentityCenterConfiguration>,
    pub tags: BTreeMap<String, String>,
}

/// What a create supplies for a new provider, beside the identifiers the store
/// mints and the configuration the create resolved.
#[derive(Debug, Clone)]
pub struct NewProvider {
    pub name: String,
    pub client_token: Option<String>,
    pub provider_type: String,
    pub provider_configuration: CredentialProviderConfigurationOutput,
    /// The issuer of the authorization server that configuration names, as the create
    /// derived it ([`provider_configuration::authorization_server_issuer`]).
    pub authorization_server_issuer: Option<String>,
    /// The discriminator the secrets of this provider are named with, as the create
    /// minted it ([`ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState::mint_managed_secret_discriminator`]).
    pub managed_secret_discriminator: String,
    pub tags: BTreeMap<String, String>,
}

/// Why a create cannot be served. Each maps to one modelled failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateRefusal {
    /// The account, or the pool, already holds as many of these as it may: the
    /// modelled 402.
    QuotaExceeded { limit: usize },
    /// A name the account, or the pool, already holds: the modelled 409.
    NameTaken { name: String },
    /// A `clientToken` already used with other parameters: the modelled 400.
    IdempotentParameterMismatch { client_token: String },
    /// The parent pool's current status cannot accept a provider: the modelled 409.
    PoolNotReady { pool_id: String, status: String },
}

/// Why a tagging write cannot be served. Each maps to one modelled failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagRefusal {
    /// The `resourceArn` names no resource this account holds: the modelled 404.
    Missing,
    /// The resource would be left carrying more tags than one may: the modelled
    /// 400, since a tagging operation models no quota error.
    TooManyTags { limit: usize },
}

/// Why a delete cannot be served. Each maps to one modelled failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeletionRefusal {
    /// The identifier names no resource this account holds: the modelled 404.
    Missing,
    /// The resource still holds resources of its own, which it has to be empty of
    /// before it can go: the modelled 409.
    ChildrenHeld,
}

/// What an update supplies for a pool: "Partial update, only provided fields are
/// modified; omitted fields are left unchanged", so a member left `None` here is a
/// member the request did not carry.
#[derive(Debug, Clone, Default)]
pub struct PoolUpdate {
    /// The pool's new name, which must not be one ANOTHER pool of the account holds.
    pub name: Option<String>,
    /// The pool's new encryption configuration, already resolved to the key it names
    /// ([`pool_encryption`]).
    pub encryption_configuration: Option<EncryptionConfiguration>,
    /// What the request's `identityCenterUpdate` asked for: `None` to "preserve the
    /// existing binding (no-op)", `Some(Some(configuration))` to associate that
    /// instance, and `Some(None)` to disassociate — the two members of
    /// `IdentityCenterUpdate`.
    pub identity_center: Option<Option<IdentityCenterConfiguration>>,
}

/// What an update supplies for a provider. The configuration is the one the update
/// resolved, with its type as the configuration member fixed it.
#[derive(Debug, Clone, Default)]
pub struct ProviderUpdate {
    /// The provider's new name, which must not be one ANOTHER provider of the same
    /// pool holds.
    pub name: Option<String>,
    /// The provider's new configuration and the type that configuration carries,
    /// when the request carried one at all.
    pub provider_configuration: Option<(String, CredentialProviderConfigurationOutput)>,
    /// The issuer of the authorization server the new configuration names, derived from
    /// the request the same way a create derives it. Read only where that configuration
    /// is written, so a provider whose configuration the request left alone keeps the
    /// issuer it already had.
    pub authorization_server_issuer: Option<String>,
}

/// Why an update cannot be served. Each maps to one modelled failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateRefusal {
    /// The identifier names no resource this account holds: the modelled 404.
    Missing,
    /// The new name is one a sibling resource already holds: the modelled 409.
    NameTaken { name: String },
    /// The resource's current status cannot serve the request: the modelled 409.
    /// `resource_type` says WHICH resource the conflict is about, so a provider's
    /// own conflict is never reported as its pool's.
    StateConflict {
        resource_type: String,
        resource_id: String,
        status: String,
    },
}

/// Per-service state for com-amazonaws-credentialbrokercontrol-awstesseracontrolplane. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState {
    /// Every pool of this account, keyed by the id this store minted.
    pools: BTreeMap<String, Pool>,
    /// `clientToken` -> the pool id that token created, so a repeated create
    /// replays the pool it made.
    pool_client_tokens: BTreeMap<String, String>,
    /// The counter pool ids are minted from.
    pool_id_seq: u64,
    /// The counter provider ids are minted from. Store-wide rather than per pool:
    /// a `CredentialProviderId` has to be "unique within its parent pool", and one
    /// that is unique across the store satisfies that and keeps a bare id of
    /// another pool's provider from resolving in this one.
    provider_id_seq: u64,
    /// The counter the discriminator of a provider's managed secrets is derived from,
    /// so two providers of one name created at the same instant still name distinct
    /// secrets.
    secret_mint_seq: u64,
}

impl ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState {
    /// Materialise every change the clock owes by `now`: a create's terminal
    /// status, and an accepted delete's removal.
    ///
    /// Called by every operation before it reads or writes. It only makes due what
    /// was already owed at `now` — nothing here depends on a call having happened,
    /// so a read answers exactly as it would have answered had nobody called.
    pub fn settle(&mut self, now: SystemTime) {
        for pool in self.pools.values_mut() {
            pool.settle(now);
        }
        let gone: Vec<String> = self
            .pools
            .iter()
            .filter(|(_, pool)| pool.removal_due(now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.pools.remove(&id);
            // An idempotency token outlives nothing: replaying the create of a pool
            // that is gone creates a new pool, as it does for a token never used.
            self.pool_client_tokens.retain(|_, pool_id| *pool_id != id);
        }
    }

    /// Pull every owed transition forward so it is due now, and materialise it.
    ///
    /// The seam a test uses to observe a settled record without waiting out
    /// [`LIFECYCLE_TRANSITION`]; no handler calls it.
    pub fn settle_now(&mut self) {
        // At the granularity this store MINTS a lifecycle instant at, since whatever
        // becomes due here is reported as a lifecycle timestamp.
        let now = lifecycle_instant(SystemTime::now());
        for pool in self.pools.values_mut() {
            if let Some(pending) = pool.pending.as_mut() {
                pending.due = now;
            }
            for provider in pool.providers.values_mut() {
                if let Some(pending) = provider.pending.as_mut() {
                    pending.due = now;
                }
            }
        }
        self.settle(now);
    }

    /// The pool `pool_id`, if this account holds one.
    pub fn pool(&self, pool_id: &str) -> Option<&Pool> {
        self.pools.get(pool_id)
    }

    /// Hold `pool` exactly as given, with the providers it carries, under its own id —
    /// replacing whatever stood there.
    ///
    /// The seam whatever stands an emulator up, or a test that needs a pool and its providers
    /// under ids of its own, seeds a pool through; no handler calls it, because a pool a
    /// CALLER makes is minted by [`Self::create_pool`].
    pub fn put_pool(&mut self, pool: Pool) {
        self.pools.insert(pool.id.clone(), pool);
    }

    /// How many pools this account holds.
    pub fn pool_count(&self) -> usize {
        self.pools.len()
    }

    /// The pool a `credentialProviderPoolIdentifier` names, by id or by ARN.
    ///
    /// An ARN identifier has to be the pool's OWN ARN: an otherwise well-formed ARN
    /// of another account or another Region names a pool this store does not hold,
    /// whatever id it ends in.
    pub fn pool_for_identifier(&self, identifier: &str) -> Option<&Pool> {
        let pool = self.pools.get(&pool_id_from_identifier(identifier)?)?;
        if identifier.starts_with(ARN_PREFIX) && pool.arn != identifier {
            return None;
        }
        Some(pool)
    }

    /// The provider a pair of identifiers names: the provider of THAT pool, so a
    /// provider of another pool resolves to nothing.
    pub fn provider_for_identifiers(
        &self,
        pool_identifier: &str,
        provider_identifier: &str,
    ) -> Option<&Provider> {
        let pool = self.pool_for_identifier(pool_identifier)?;
        let (arn_pool_id, provider_id) = provider_ref_from_identifier(provider_identifier)?;
        if arn_pool_id.is_some_and(|embedded| embedded != pool.id) {
            return None;
        }
        let provider = pool.providers.get(&provider_id)?;
        if provider_identifier.starts_with(ARN_PREFIX) && provider.arn != provider_identifier {
            return None;
        }
        Some(provider)
    }

    /// The tags attached to the taggable resource `resource_arn` names: a
    /// credential provider pool, or a credential provider nested under its pool.
    ///
    /// `ResourceArn` admits ONE spelling per resource — the resource's own ARN,
    /// `credentialproviderpool/<poolId>` optionally followed by
    /// `/credentialprovider/<providerId>` — so a bare id, and an otherwise
    /// well-formed ARN of another account or another Region, name no resource this
    /// store holds. A resource that carries no tags has an empty tag set, which is
    /// not the same answer as a resource nobody holds (`None`).
    pub fn resource_tags(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        if !resource_arn.starts_with(ARN_PREFIX) {
            return None;
        }
        if let Some((Some(pool_id), provider_id)) = provider_ref_from_identifier(resource_arn) {
            let provider = self.pools.get(&pool_id)?.providers.get(&provider_id)?;
            // The tags of the provider that ARN belongs to, never of a provider
            // whose id it merely ends in: the Region and the account have to match
            // too.
            return (provider.arn == resource_arn).then_some(&provider.tags);
        }
        Some(&self.pool_for_identifier(resource_arn)?.tags)
    }

    /// The tag set of the resource `resource_arn` names, to write on.
    ///
    /// Resolved exactly as [`resource_tags`](Self::resource_tags) resolves it — the
    /// resource's OWN ARN and no other spelling — so a tagging write and a tagging
    /// read never disagree about which record an ARN names.
    fn resource_tags_mut(&mut self, resource_arn: &str) -> Option<&mut BTreeMap<String, String>> {
        if !resource_arn.starts_with(ARN_PREFIX) {
            return None;
        }
        if let Some((Some(pool_id), provider_id)) = provider_ref_from_identifier(resource_arn) {
            let provider = self.pools.get_mut(&pool_id)?.providers.get_mut(&provider_id)?;
            return (provider.arn == resource_arn).then_some(&mut provider.tags);
        }
        let pool = self.pools.get_mut(&pool_id_from_identifier(resource_arn)?)?;
        (pool.arn == resource_arn).then_some(&mut pool.tags)
    }

    /// Add or replace `tags` on the taggable resource `resource_arn` names.
    ///
    /// "A key that is already present on the resource has its value overwritten;
    /// keys that are not named are left alone" — so the stored set is MERGED with
    /// the request's, never replaced by it, which is also what makes repeating the
    /// same call change nothing further.
    ///
    /// Only the keys the resource does not already carry grow its set, and a set
    /// that would grow past [`TAGS_PER_RESOURCE_MAX`] is refused with nothing
    /// written.
    pub fn tag_resource(
        &mut self,
        resource_arn: &str,
        tags: &BTreeMap<String, String>,
    ) -> Result<(), TagRefusal> {
        let held = self.resource_tags(resource_arn).ok_or(TagRefusal::Missing)?;
        let resulting = held.len() + tags.keys().filter(|key| !held.contains_key(*key)).count();
        if resulting > TAGS_PER_RESOURCE_MAX {
            return Err(TagRefusal::TooManyTags {
                limit: TAGS_PER_RESOURCE_MAX,
            });
        }
        let stored = self.resource_tags_mut(resource_arn).ok_or(TagRefusal::Missing)?;
        for (key, value) in tags {
            stored.insert(key.clone(), value.clone());
        }
        Ok(())
    }

    /// Remove the tag keys `keys` from the taggable resource `resource_arn` names.
    ///
    /// "Keys that are not present on the resource are ignored, so removing the same
    /// keys twice succeeds", and a key the request does not name is left alone — so
    /// this is the exact inverse of [`tag_resource`](Self::tag_resource) over the one
    /// record a tag listing reads from. `None` is the only way a removal can be
    /// refused: the ARN names no resource this account holds. A removal never grows a
    /// set, so it cannot reach the ceiling a write can.
    pub fn untag_resource(&mut self, resource_arn: &str, keys: &[String]) -> Option<()> {
        let stored = self.resource_tags_mut(resource_arn)?;
        for key in keys {
            stored.remove(key);
        }
        Some(())
    }

    /// The provider of the pool `pool_id` the `clientToken` `client_token`
    /// created, if that token created one.
    ///
    /// The seam an idempotent create replays through BEFORE it resolves any secret
    /// material: a retry of a create that already happened must not write anything
    /// a second time.
    pub fn provider_for_client_token(&self, pool_id: &str, client_token: &str) -> Option<&Provider> {
        let pool = self.pools.get(pool_id)?;
        pool.providers.get(pool.provider_client_tokens.get(client_token)?)
    }

    /// Mint the discriminator the managed secrets of a provider named `provider_name`
    /// in the pool `pool_id` are named with
    /// ([`managed_secrets::managed_secret_discriminator`]).
    ///
    /// Minted ONCE per provider, by the create that mints the provider, and kept on
    /// its record: every later write of that provider's material goes into the secret
    /// of the same name, so an update replaces the material the provider reports
    /// rather than leaving a second secret behind it.
    pub fn mint_managed_secret_discriminator(
        &mut self,
        pool_id: &str,
        provider_name: &str,
        at: SystemTime,
    ) -> String {
        self.secret_mint_seq = self.secret_mint_seq.wrapping_add(1);
        managed_secrets::managed_secret_discriminator(
            pool_id,
            provider_name,
            self.secret_mint_seq,
            at,
        )
    }

    /// Create the pool `new_pool` names, or replay the one its `clientToken`
    /// already created.
    ///
    /// The ARN and the id are minted here, so no handler invents one. `region` is
    /// the Region the ARN belongs to and `now` the instant the pool was created at,
    /// from which its `READY` falls due.
    pub fn create_pool(
        &mut self,
        region: &str,
        now: SystemTime,
        new_pool: NewPool,
    ) -> Result<Pool, CreateRefusal> {
        let now = lifecycle_instant(now);
        // A pool that named no configuration still HAS one, so the resolved union is
        // what the store holds and what an idempotent replay is compared against.
        let encryption_configuration =
            pool_encryption::or_service_managed(new_pool.encryption_configuration);
        if let Some(client_token) = new_pool.client_token.as_deref() {
            if let Some(pool) = self
                .pool_client_tokens
                .get(client_token)
                .and_then(|pool_id| self.pools.get(pool_id))
            {
                // "Repeating the same clientToken must return the SAME stored
                // pool": the same request replays it, a different one is the
                // modelled idempotent-parameter mismatch.
                return if pool.name == new_pool.name
                    && pool.encryption_configuration == encryption_configuration
                    && pool.identity_center_configuration == new_pool.identity_center_configuration
                    && pool.tags == new_pool.tags
                {
                    Ok(pool.clone())
                } else {
                    Err(CreateRefusal::IdempotentParameterMismatch {
                        client_token: client_token.to_string(),
                    })
                };
            }
        }
        if self.pools.values().any(|pool| pool.name == new_pool.name) {
            return Err(CreateRefusal::NameTaken {
                name: new_pool.name,
            });
        }
        // The account's quota is checked after the replay and the name, so a retry
        // of a create that already happened is never refused for it.
        if self.pools.len() >= POOL_QUOTA {
            return Err(CreateRefusal::QuotaExceeded { limit: POOL_QUOTA });
        }

        self.pool_id_seq += 1;
        let id = minted_id(POOL_ID_PREFIX, self.pool_id_seq);
        let pool = Pool {
            arn: pool_arn(region, &id),
            id: id.clone(),
            name: new_pool.name,
            status: STATUS_CREATING.to_string(),
            status_reason: None,
            encryption_configuration,
            identity_center_configuration: new_pool.identity_center_configuration,
            identity_center_application_arn: None,
            tags: new_pool.tags,
            created_at: now,
            updated_at: now,
            pending: Some(PendingTransition::owed_from(
                now,
                OwedChange::Status(STATUS_READY.to_string()),
            )),
            providers: BTreeMap::new(),
            provider_client_tokens: BTreeMap::new(),
        };
        if let Some(client_token) = new_pool.client_token {
            self.pool_client_tokens.insert(client_token, id.clone());
        }
        self.pools.insert(id, pool.clone());
        Ok(pool)
    }

    /// Create a provider in the pool `pool_id`, or replay the one its
    /// `clientToken` already created.
    pub fn create_provider(
        &mut self,
        region: &str,
        now: SystemTime,
        pool_id: &str,
        new_provider: NewProvider,
    ) -> Result<Provider, CreateRefusal> {
        let now = lifecycle_instant(now);
        let Some(pool) = self.pools.get(pool_id) else {
            // The caller resolved the pool before resolving the configuration, so
            // a pool that is gone by now is a pool whose removal fell due: report
            // it as the state conflict it is rather than panicking.
            return Err(CreateRefusal::PoolNotReady {
                pool_id: pool_id.to_string(),
                status: STATUS_DELETING.to_string(),
            });
        };
        if pool.status == STATUS_DELETING {
            return Err(CreateRefusal::PoolNotReady {
                pool_id: pool.id.clone(),
                status: pool.status.clone(),
            });
        }
        if let Some(client_token) = new_provider.client_token.as_deref() {
            if let Some(provider) = pool
                .provider_client_tokens
                .get(client_token)
                .and_then(|provider_id| pool.providers.get(provider_id))
            {
                // The parameters compared are the ones that identify the provider
                // the token created. The configuration is not among them: it is
                // held in its STORED form, whose secrets are ARNs, and resolving
                // the request's form to compare it would write the secret material
                // a retry must not write a second time.
                return if provider.name == new_provider.name
                    && provider.provider_type == new_provider.provider_type
                    && provider.tags == new_provider.tags
                {
                    Ok(provider.clone())
                } else {
                    Err(CreateRefusal::IdempotentParameterMismatch {
                        client_token: client_token.to_string(),
                    })
                };
            }
        }
        if pool.provider_named(&new_provider.name).is_some() {
            return Err(CreateRefusal::NameTaken {
                name: new_provider.name,
            });
        }
        if pool.providers.len() >= PROVIDERS_PER_POOL_QUOTA {
            return Err(CreateRefusal::QuotaExceeded {
                limit: PROVIDERS_PER_POOL_QUOTA,
            });
        }

        self.provider_id_seq += 1;
        let id = minted_id(PROVIDER_ID_PREFIX, self.provider_id_seq);
        let Some(pool) = self.pools.get_mut(pool_id) else {
            return Err(CreateRefusal::PoolNotReady {
                pool_id: pool_id.to_string(),
                status: STATUS_DELETING.to_string(),
            });
        };
        let provider = Provider {
            arn: provider_arn(region, &pool.id, &id),
            id: id.clone(),
            pool_id: pool.id.clone(),
            name: new_provider.name,
            provider_type: new_provider.provider_type,
            status: STATUS_CREATING.to_string(),
            status_reason: None,
            provider_configuration: new_provider.provider_configuration,
            authorization_server_issuer: new_provider.authorization_server_issuer,
            managed_secret_discriminator: new_provider.managed_secret_discriminator,
            tags: new_provider.tags,
            created_at: now,
            updated_at: now,
            pending: Some(PendingTransition::owed_from(
                now,
                OwedChange::Status(STATUS_READY.to_string()),
            )),
        };
        if let Some(client_token) = new_provider.client_token {
            pool.provider_client_tokens.insert(client_token, id.clone());
        }
        pool.providers.insert(id, provider.clone());
        Ok(provider)
    }

    /// Apply `update` to the pool `pool_id`, which carries `UPDATING` from now on and
    /// is owed its `READY` [`LIFECYCLE_TRANSITION`] later.
    ///
    /// "Partial update, only provided fields are modified; omitted fields are left
    /// unchanged", so only the members `update` carries are written. A new name a
    /// SIBLING pool already holds is refused with nothing written — a pool name "must
    /// be unique among the pools that currently exist in your account" — while the
    /// pool's OWN name is not a conflict with itself, which is what makes repeating
    /// the same update answer the same way.
    pub fn update_pool(
        &mut self,
        pool_id: &str,
        now: SystemTime,
        update: PoolUpdate,
    ) -> Result<Pool, UpdateRefusal> {
        let now = lifecycle_instant(now);
        if !self.pools.contains_key(pool_id) {
            return Err(UpdateRefusal::Missing);
        }
        if let Some(name) = update.name.as_deref() {
            if self
                .pools
                .values()
                .any(|pool| pool.name == name && pool.id != pool_id)
            {
                return Err(UpdateRefusal::NameTaken {
                    name: name.to_string(),
                });
            }
        }
        let pool = self.pools.get_mut(pool_id).ok_or(UpdateRefusal::Missing)?;
        // A pool on its way out cannot take an update: the request conflicts with the
        // state the pool is in, and nothing is written.
        if pool.status == STATUS_DELETING {
            return Err(UpdateRefusal::StateConflict {
                resource_type: POOL_ARN_TYPE.to_string(),
                resource_id: pool.id.clone(),
                status: pool.status.clone(),
            });
        }
        if let Some(name) = update.name {
            pool.name = name;
        }
        if let Some(encryption_configuration) = update.encryption_configuration {
            pool.encryption_configuration = encryption_configuration;
            // "Changes how cached tokens are encrypted at rest for the providers in
            // this pool … Providers that override the pool with a key of their own are
            // unaffected": the pool's configuration governs every provider that
            // inherits it, so the change reaches those providers and stops at the ones
            // holding a key of their own. Their own lifecycle is untouched — nothing
            // about the PROVIDER was updated, so neither its status nor its
            // `updatedAt` moves.
            for provider in pool.providers.values_mut() {
                provider_configuration::follow_pool_encryption(
                    &mut provider.provider_configuration,
                    &pool.encryption_configuration,
                );
            }
        }
        if let Some(identity_center) = update.identity_center {
            // "Disassociate Identity Center from the pool. The existing application is
            // deleted" — and this emulator creates none, so there is none to report
            // either way.
            pool.identity_center_configuration = identity_center;
            pool.identity_center_application_arn = None;
        }
        pool.status = STATUS_UPDATING.to_string();
        pool.updated_at = now;
        pool.pending = Some(PendingTransition::owed_from(
            now,
            OwedChange::Status(STATUS_READY.to_string()),
        ));
        Ok(pool.clone())
    }

    /// Apply `update` to the provider `provider_id` of the pool `pool_id`, which
    /// carries `UPDATING` from now on and is owed its `READY`
    /// [`LIFECYCLE_TRANSITION`] later.
    ///
    /// Only the members `update` carries are written, and the provider's TYPE is not
    /// among them: "an update cannot change the provider type", so a configuration
    /// carrying another type's member is refused with nothing written. A new name a
    /// sibling provider of the same pool already holds is refused the same way.
    pub fn update_provider(
        &mut self,
        pool_id: &str,
        provider_id: &str,
        now: SystemTime,
        update: ProviderUpdate,
    ) -> Result<Provider, UpdateRefusal> {
        let now = lifecycle_instant(now);
        let pool = self.pools.get_mut(pool_id).ok_or(UpdateRefusal::Missing)?;
        if pool.status == STATUS_DELETING {
            return Err(UpdateRefusal::StateConflict {
                resource_type: POOL_ARN_TYPE.to_string(),
                resource_id: pool.id.clone(),
                status: pool.status.clone(),
            });
        }
        let held_type = pool
            .providers
            .get(provider_id)
            .ok_or(UpdateRefusal::Missing)?
            .provider_type
            .clone();
        // The provider's TYPE is not among the fields an update writes: "an update
        // cannot change the provider type", which the caller refuses before it
        // resolves any configuration, so what arrives here already matches.
        debug_assert!(
            update
                .provider_configuration
                .as_ref()
                .is_none_or(|(requested, _)| *requested == held_type),
            "a configuration of another provider type is refused before it is stored"
        );
        if let Some(name) = update.name.as_deref() {
            if pool
                .providers
                .values()
                .any(|provider| provider.name == name && provider.id != provider_id)
            {
                return Err(UpdateRefusal::NameTaken {
                    name: name.to_string(),
                });
            }
        }
        let provider = pool
            .providers
            .get_mut(provider_id)
            .ok_or(UpdateRefusal::Missing)?;
        if provider.status == STATUS_DELETING {
            return Err(UpdateRefusal::StateConflict {
                resource_type: PROVIDER_ARN_TYPE.to_string(),
                resource_id: provider.id.clone(),
                status: provider.status.clone(),
            });
        }
        if let Some(name) = update.name {
            provider.name = name;
        }
        if let Some((_, provider_configuration)) = update.provider_configuration {
            provider.provider_configuration = provider_configuration;
            // The issuer follows the configuration it was derived from: an update that
            // re-points the provider at another authorization server re-points the
            // issuer its tokens name with it.
            provider.authorization_server_issuer = update.authorization_server_issuer;
        }
        provider.status = STATUS_UPDATING.to_string();
        provider.updated_at = now;
        provider.pending = Some(PendingTransition::owed_from(
            now,
            OwedChange::Status(STATUS_READY.to_string()),
        ));
        Ok(provider.clone())
    }

    /// Accept the deletion of the pool `pool_id`: it carries `DELETING` from now
    /// on, and its own removal falls due [`LIFECYCLE_TRANSITION`] later.
    ///
    /// A pool that still holds a credential provider is REFUSED, and nothing about
    /// it is written: a container is deleted only once it is empty, so the delete of
    /// a pool whose providers still exist is the state conflict it is rather than a
    /// cascade that takes those providers with it.
    ///
    /// Repeating it on a pool already deleting leaves the first acceptance's
    /// deadline alone, which is what makes the operation `@idempotent`.
    pub fn accept_pool_deletion(
        &mut self,
        pool_id: &str,
        now: SystemTime,
    ) -> Result<Pool, DeletionRefusal> {
        let now = lifecycle_instant(now);
        let pool = self.pools.get_mut(pool_id).ok_or(DeletionRefusal::Missing)?;
        if !pool.providers.is_empty() {
            return Err(DeletionRefusal::ChildrenHeld);
        }
        if pool.status != STATUS_DELETING {
            pool.status = STATUS_DELETING.to_string();
            pool.updated_at = now;
            pool.pending = Some(PendingTransition::owed_from(now, OwedChange::Removal));
        }
        Ok(pool.clone())
    }

    /// Accept the deletion of the provider `provider_id` of the pool `pool_id`: it
    /// carries `DELETING` from now on, and its own removal from the pool falls due
    /// [`LIFECYCLE_TRANSITION`] later — which is what makes that status observable
    /// and what frees the name it held.
    ///
    /// Repeating it on a provider already deleting leaves the first acceptance's
    /// deadline alone, which is what makes the operation `@idempotent`.
    pub fn accept_provider_deletion(
        &mut self,
        pool_id: &str,
        provider_id: &str,
        now: SystemTime,
    ) -> Option<Provider> {
        let now = lifecycle_instant(now);
        let provider = self.pools.get_mut(pool_id)?.providers.get_mut(provider_id)?;
        if provider.status != STATUS_DELETING {
            provider.status = STATUS_DELETING.to_string();
            provider.updated_at = now;
            provider.pending = Some(PendingTransition::owed_from(now, OwedChange::Removal));
        }
        Some(provider.clone())
    }

    /// One page of the pools of this account that match the name filter, and the
    /// `nextToken` a further page is asked for with.
    ///
    /// The filter is the modelled one: `nameContains` ("Return only pools whose name
    /// contains this substring. Matching is case-sensitive"). The page is taken from
    /// the store's own stable order over the ids it minted, and the token is the pool
    /// to resume AFTER, so a pool created between two pages cannot displace the page
    /// boundary.
    pub fn pool_page(
        &self,
        name_contains: Option<&str>,
        page_size: usize,
        after: Option<&str>,
    ) -> (Vec<CredentialProviderPoolSummary>, Option<String>) {
        let mut matching = self
            .pools
            .values()
            .filter(|pool| {
                name_contains.is_none_or(|substring| pool.name.contains(substring))
            })
            .skip_while(|pool| after.is_some_and(|resume| pool.id.as_str() <= resume))
            .peekable();
        let items: Vec<CredentialProviderPoolSummary> = matching
            .by_ref()
            .take(page_size)
            .map(Pool::summary)
            .collect();
        // A token is emitted only when a further page really exists, so a caller that
        // pages until the token is absent is never handed an empty page.
        let next_token = match (matching.peek().is_some(), items.last()) {
            (true, Some(last)) => Some(encode_page_token(&last.credential_provider_pool_id)),
            _ => None,
        };
        (items, next_token)
    }

    /// One page of the providers of the pool `pool_id` that match the filters, and
    /// the `nextToken` a further page is asked for with.
    ///
    /// The filters are the modelled ones: `nameContains` ("Return only providers
    /// whose name contains this substring. Matching is case-sensitive") and
    /// `providerTypes` ("Provider types to include. When omitted, all provider
    /// types are returned"). The page is taken from the pool's own stable order,
    /// and the token is the provider to resume AFTER, so a provider created between
    /// two pages cannot displace the page boundary.
    pub fn provider_page(
        &self,
        pool_id: &str,
        filters: &ProviderFilters<'_>,
        page_size: usize,
        after: Option<&str>,
    ) -> Option<(Vec<CredentialProviderSummary>, Option<String>)> {
        let pool = self.pools.get(pool_id)?;
        let mut matching = pool
            .providers
            .values()
            .filter(|provider| filters.admits(provider))
            .skip_while(|provider| after.is_some_and(|resume| provider.id.as_str() <= resume))
            .peekable();
        let mut items = Vec::new();
        while items.len() < page_size {
            let Some(provider) = matching.next() else {
                break;
            };
            items.push(provider.summary());
        }
        // A token is emitted only when a further page really exists, so a caller
        // that pages until the token is absent is never handed an empty page.
        let next_token = match (matching.peek().is_some(), items.last()) {
            (true, Some(last)) => Some(encode_page_token(&last.credential_provider_id)),
            _ => None,
        };
        Some((items, next_token))
    }
}

/// The filters one `ListCredentialProviders` call applies.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProviderFilters<'a> {
    /// `nameContains`: a case-sensitive substring of the provider's name.
    pub name_contains: Option<&'a str>,
    /// `providerTypes`: the provider types to include.
    pub provider_types: Option<&'a [String]>,
}

impl ProviderFilters<'_> {
    /// Whether `provider` passes every filter this call carries.
    fn admits(&self, provider: &Provider) -> bool {
        self.name_contains
            .is_none_or(|needle| provider.name.contains(needle))
            && self
                .provider_types
                .is_none_or(|types| types.contains(&provider.provider_type))
    }
}

/// The prefix of a minted pool id.
const POOL_ID_PREFIX: &str = "cpp";
/// The prefix of a minted provider id.
const PROVIDER_ID_PREFIX: &str = "cpr";

/// The id the counter `seq` mints: the prefix and the counter in lowercase hex, so
/// every id this store hands out is of the modelled form `^[a-z0-9]{1,64}$`, is
/// opaque to a caller, and is minted exactly once.
fn minted_id(prefix: &str, seq: u64) -> String {
    format!("{prefix}{seq:013x}")
}

/// The opaque `nextToken` that resumes a listing after the provider `provider_id`.
///
/// Hex rather than the id itself: a pagination token is opaque ("Set it to the
/// nextToken the previous response returned, passed back unchanged"), so a caller
/// cannot read a resource id out of it or build one by hand.
pub fn encode_page_token(provider_id: &str) -> String {
    ::hex::encode(provider_id)
}

/// The provider id a `nextToken` resumes after, or `None` when the token is not
/// one this service issued.
///
/// "There is no dedicated error for a token that is invalid or no longer current,
/// so one is rejected as ValidationException" — which is what `None` becomes.
pub fn decode_page_token(next_token: &str) -> Option<String> {
    String::from_utf8(::hex::decode(next_token).ok()?).ok()
}

/// How many providers a page carries for the `maxResults` a request asked for.
///
/// `maxResults` has no modelled bound, so a value at or below zero is no page at
/// all and is refused by the caller; anything larger than [`MAX_PAGE_SIZE`] is
/// served as that many, which the model allows ("The service might return fewer
/// than the number you request even when more results are available").
pub fn page_size(max_results: Option<i32>) -> usize {
    match max_results {
        None => DEFAULT_PAGE_SIZE,
        Some(asked) => usize::try_from(asked)
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .min(MAX_PAGE_SIZE),
    }
}

/// A `ResourceNotFoundException` worded as this service words every one of them:
/// the @required `message` and nothing else.
///
/// `resourceId` ("echoed from the request") and `resourceType` ("the type of the
/// resource named by `resourceId`, when present") are OPTIONAL members this service
/// does not fill on a not-found: it reports that the resource could not be found
/// rather than attributing the miss to a resource descriptor, so a client that
/// branches on either member's presence sees it absent on every one of these
/// refusals. Every not-found this crate words goes through here, so the read path
/// and the write path cannot drift apart.
fn not_found(message: String) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message,
        resource_id: None,
        resource_type: None,
    }
}

/// The `ResourceNotFoundException` for a pool identifier that names no pool: one
/// never created, or one whose deletion has finished.
///
/// The sentence names the pool's ID, not the spelling the request carried: an
/// identifier is resolved to the resource it names before the refusal is worded, so
/// the two spellings a `CredentialProviderPoolIdentifier` admits — the id and the
/// pool's ARN, which "both refer to the same pool" — are refused with ONE message.
///
/// `resourceId` and `resourceType` stay unset, as they do on every not-found this
/// service words: both are optional members reported only "when present", and this
/// service reports a resource it cannot find by its message alone.
pub fn pool_not_found(identifier: &str) -> ResourceNotFoundException {
    let pool_id = resolved_pool_id(identifier);
    not_found(format!("CredentialProviderPool [{pool_id}] not found"))
}

/// The `ResourceNotFoundException` for a provider identifier that names no
/// provider OF THE POOL the request named: one never created, or one whose
/// deletion has finished.
///
/// Both identifiers are resolved to the ids they name before the sentence is worded,
/// for the reason [`pool_not_found`] gives.
pub fn provider_not_found(pool_identifier: &str, identifier: &str) -> ResourceNotFoundException {
    let pool_id = resolved_pool_id(pool_identifier);
    let provider_id = provider_ref_from_identifier(identifier)
        .map(|(_, provider_id)| provider_id)
        .unwrap_or_else(|| identifier.to_string());
    not_found(format!(
        "CredentialProvider [{provider_id}] not found in pool [{pool_id}]"
    ))
}

/// The pool id an identifier names, or the identifier itself when it names no pool
/// at all (an ARN of another resource kind, which resolves to no id to name).
fn resolved_pool_id(identifier: &str) -> String {
    pool_id_from_identifier(identifier).unwrap_or_else(|| identifier.to_string())
}

/// The `ResourceNotFoundException` a tagging operation answers for a `resourceArn`
/// that names no resource this account holds.
///
/// A tagging operation addresses its resource by ARN alone, whatever kind of
/// resource that ARN names, so the refusal names the ARN the request carried and
/// nothing else — as [`not_found`] leaves every not-found of this service.
pub fn tagged_resource_not_found(resource_arn: &str) -> ResourceNotFoundException {
    not_found(format!("Resource not found: {resource_arn}"))
}

/// The `ValidationException` a tagging operation answers when the request would
/// leave the resource carrying more tags than one may.
///
/// A tagging operation models no quota failure, so the only channel for a request
/// that cannot be served at all is the modelled 400. The sentence states the rule the
/// resulting tag set broke and names the service's constant ceiling, and nothing of
/// the one request that broke it — not the member, not the key and not the count the
/// request would have produced.
pub fn tag_ceiling_exceeded(limit: usize) -> ValidationException {
    ValidationException {
        message: format!("The resultant tag set must not have more than {limit} user tags."),
        reason: REASON_INVALID_FIELD_VALUE.to_string(),
    }
}

/// The `ValidationException` `TagResource` answers a request that carries the `tags`
/// member with nothing in it.
///
/// `TagResource`'s own `tags` member is `@required` with `@length` 1..50, so a tag set
/// of no entries is a request the operation does not serve: there is no tag to apply,
/// and answering it as a success would tell a caller whose own code produced an empty
/// set that the tagging landed. The sentence is FIXED — it names no key, no value and
/// no resource — because the member itself is what is missing, which is the reason the
/// refusal carries.
pub fn tags_missing() -> ValidationException {
    ValidationException {
        message: "Tags are missing from request".to_string(),
        reason: REASON_MISSING_REQUIRED_FIELD.to_string(),
    }
}

/// The `ValidationException` a tagging operation answers for a `resourceArn` whose
/// own form is within the ARN pattern but whose embedded resource id is not a
/// resource id this service can have minted.
///
/// `ResourceArn`'s pattern bounds neither id it embeds, while
/// `CredentialProviderPoolId` and `CredentialProviderId` are `^[a-z0-9]{1,64}$`:
/// an id longer than that names no resource that could exist, so the ARN is
/// refused as the invalid input it is rather than reported as a resource nobody
/// holds.
pub fn invalid_resource_arn(resource_arn: &str) -> Option<ValidationException> {
    let (kind, embedded) = match provider_ref_from_identifier(resource_arn) {
        // The ARN the caller supplied is the resource it names, so a provider ARN
        // is reported as a provider ARN whichever of the two ids it embeds is out
        // of bounds.
        Some((Some(pool_id), provider_id)) => ("credential provider", vec![pool_id, provider_id]),
        _ => (
            "credential provider pool",
            pool_id_from_identifier(resource_arn)
                .into_iter()
                .collect::<Vec<String>>(),
        ),
    };
    embedded
        .iter()
        .any(|id| id.chars().count() > RESOURCE_ID_MAX)
        .then(|| ValidationException {
            message: format!("Invalid {kind} ARN"),
            reason: REASON_INVALID_FIELD_VALUE.to_string(),
        })
}

/// The `ConflictException` for a pool name the account already holds: the create
/// "may require different input (for example a name that is not already taken)".
///
/// `resourceId` and `resourceType` stay unset: an already-exists conflict is
/// attributed to the NAME the request asked for, not to the resource that happens to
/// hold it, and both members are reported only when the service attributes the failure
/// to a single resource.
pub fn pool_name_taken(name: &str) -> ConflictException {
    ConflictException {
        message: format!("CredentialProviderPool with name [{name}] already exists"),
        resource_id: None,
        resource_type: None,
        reason: REASON_RESOURCE_ALREADY_EXISTS.to_string(),
    }
}

/// The `ConflictException` for a provider name the pool already holds, attributed to
/// the name and the pool it was asked for in for the reason [`pool_name_taken`] gives.
pub fn provider_name_taken(name: &str, pool_id: &str) -> ConflictException {
    ConflictException {
        message: format!("Credential provider [{name}] in pool [{pool_id}] already exists"),
        resource_id: None,
        resource_type: None,
        reason: REASON_RESOURCE_ALREADY_EXISTS.to_string(),
    }
}

/// The `ConflictException` for a resource whose current status cannot serve the
/// request, whichever of this service's two resources it is.
///
/// `resource_type` is the ARN resource type of the resource the conflict is about
/// ([`POOL_ARN_TYPE`] or [`PROVIDER_ARN_TYPE`]), which is what the refusal reports and
/// what decides how it names it — so a conflict with a provider is never reported as
/// one with a pool.
pub fn state_conflict(resource_type: &str, resource_id: &str, status: &str) -> ConflictException {
    let resource = if resource_type == PROVIDER_ARN_TYPE {
        "Credential provider"
    } else {
        "Credential provider pool"
    };
    ConflictException {
        message: format!("{resource} {resource_id} is {status} and cannot accept this request."),
        resource_id: Some(resource_id.to_string()),
        resource_type: Some(resource_type.to_string()),
        reason: REASON_RESOURCE_STATE_CONFLICT.to_string(),
    }
}

/// The `ConflictException` for a pool whose current status cannot serve the
/// request.
pub fn pool_state_conflict(pool_id: &str, status: &str) -> ConflictException {
    state_conflict(POOL_ARN_TYPE, pool_id, status)
}

/// The `ConflictException` for the delete of a pool that still holds credential
/// providers, which has to be empty before it can go.
///
/// `resourceId`/`resourceType` stay unset: the conflict is with whatever the pool
/// still holds rather than with one resource the refusal could name, and both
/// members are reported only "when the service attributes the conflict to a single
/// resource". The sentence names the pool's id, resolved from the identifier for the
/// reason [`pool_not_found`] gives.
pub fn pool_holds_providers(pool_identifier: &str) -> ConflictException {
    let pool_id = resolved_pool_id(pool_identifier);
    ConflictException {
        message: format!("Cannot delete CredentialProviderPool [{pool_id}]: child providers exist"),
        resource_id: None,
        resource_type: None,
        reason: REASON_RESOURCE_STATE_CONFLICT.to_string(),
    }
}

/// The `ValidationException` for a `clientToken` replayed with other parameters.
///
/// `operation` is the operation the token was spent on, which is the only variable
/// part of the sentence: the token VALUE is not in it, because the refusal is about
/// which request the token already stands for and not about the token's text.
pub fn idempotent_parameter_mismatch(operation: &str) -> ValidationException {
    ValidationException {
        message: format!("clientToken was already used for a different {operation} request"),
        reason: REASON_IDEMPOTENT_PARAMETER_MISMATCH.to_string(),
    }
}

/// The `ValidationException` for a field the request had to carry and did not.
pub fn missing_required_field(field: &str, detail: &str) -> ValidationException {
    ValidationException {
        message: format!("{field} is required: {detail}"),
        reason: REASON_MISSING_REQUIRED_FIELD.to_string(),
    }
}

/// The `ValidationException` for a field whose value cannot be served.
pub fn invalid_field_value(field: &str, detail: &str) -> ValidationException {
    ValidationException {
        message: format!("{field} is not valid: {detail}"),
        reason: REASON_INVALID_FIELD_VALUE.to_string(),
    }
}

/// The `ValidationException` for a customer-managed KMS key identifier that names no
/// key this account and Region hold, as KMS itself answered.
pub fn kms_key_not_found(identifier: &str) -> ValidationException {
    ValidationException {
        message: format!("KMS key [{identifier}] not found"),
        reason: REASON_KMS_KEY_NOT_FOUND.to_string(),
    }
}

/// The `ValidationException` for an update whose configuration carries the member of
/// a provider type other than the one the provider holds.
///
/// `providerType` is not an input member of the update at all, so a configuration of
/// another type is not a field change the request asked for: it is a combination the
/// service does not serve, which is what `UNSUPPORTED_CONFIGURATION` is declared for
/// ("every field is individually valid, but the service does not support this
/// combination"). The sentence names the member the STORED provider's type requires —
/// derived from the record, never from the request — so the operator is told which
/// configuration to send instead.
pub fn configuration_member_required(provider_type: &str) -> ValidationException {
    let (member, kind) = configuration_member_of(provider_type);
    ValidationException {
        message: format!("configuration must specify {member} for {kind} credential provider."),
        reason: REASON_UNSUPPORTED_CONFIGURATION.to_string(),
    }
}

/// The `CredentialProviderConfigurationInput` member a provider of `provider_type` is
/// configured with, and how that type reads in a sentence.
///
/// "The provider type is determined by which member of `providerConfigurationInput`
/// you set: `oauthConfiguration` creates an `OAUTH` provider, `apiKeyConfiguration` an
/// `API_KEY` provider" — so the pairing is the model's, not this emulator's.
fn configuration_member_of(provider_type: &str) -> (&'static str, &'static str) {
    if provider_type == PROVIDER_TYPE_OAUTH {
        ("oauthConfiguration", "an OAuth")
    } else {
        ("apiKeyConfiguration", "an API key")
    }
}

/// The `ValidationException` for a `nextToken` this service did not issue, or that is
/// no longer current — one naming a resource the account, or the pool, no longer
/// holds.
///
/// "There is no dedicated error for a token that is invalid or no longer current, so
/// one is rejected as `ValidationException`", and the two are refused with ONE
/// sentence: a caller cannot act differently on them, and the remedy is the same for
/// both — start the listing again and page it with the rest of the request unchanged,
/// which is what the sentence states. It is FIXED text: a pagination token is opaque
/// and is a value the caller already holds, so the refusal quotes neither it nor
/// anything else of the request, and a client may match the message exactly. Shared by
/// every listing this service pages, so the two cannot word one refusal two ways.
pub fn invalid_next_token() -> ValidationException {
    ValidationException {
        message: "The provided nextToken is invalid or expired. Restart pagination from the \
                  first page, and keep all other request parameters unchanged across pages."
            .to_string(),
        reason: REASON_INVALID_FIELD_VALUE.to_string(),
    }
}

/// The `ServiceQuotaExceededException` for a resource the account, or the pool,
/// already holds as many of as it may.
pub fn quota_exceeded(resource_type: &str, limit: usize) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: format!(
            "The maximum number of {resource_type} resources ({limit}) has been reached. Delete \
             one before creating another, or request a quota increase."
        ),
        resource_id: None,
        resource_type: Some(resource_type.to_string()),
        service_code: Some(SERVICE_CODE.to_string()),
        quota_code: None,
    }
}

/// The modelled failure a [`CreateRefusal`] is answered with — kept here so the pool
/// create and the provider create word one refusal one way.
#[derive(Debug, Clone)]
pub enum RefusedCreate {
    Conflict(ConflictException),
    Validation(ValidationException),
    Quota(ServiceQuotaExceededException),
}

impl CreateRefusal {
    /// This refusal as the modelled failure it is answered with. `resource_type`
    /// says which resource's name was taken, and `operation` is the operation whose
    /// `clientToken` an idempotency mismatch is about.
    pub fn modelled(self, pool_id: Option<&str>, operation: &str) -> RefusedCreate {
        let resource_type = match pool_id {
            Some(_) => PROVIDER_ARN_TYPE,
            None => POOL_ARN_TYPE,
        };
        match self {
            Self::QuotaExceeded { limit } => {
                RefusedCreate::Quota(quota_exceeded(resource_type, limit))
            }
            Self::NameTaken { name } => match pool_id {
                Some(pool_id) => RefusedCreate::Conflict(provider_name_taken(&name, pool_id)),
                None => RefusedCreate::Conflict(pool_name_taken(&name)),
            },
            Self::IdempotentParameterMismatch { .. } => {
                RefusedCreate::Validation(idempotent_parameter_mismatch(operation))
            }
            Self::PoolNotReady { pool_id, status } => {
                RefusedCreate::Conflict(pool_state_conflict(&pool_id, &status))
            }
        }
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState>)
}
