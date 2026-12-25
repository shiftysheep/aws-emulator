// SPDX-License-Identifier: CC0-1.0

//! The API key credential providers of this account's token vault: the record a
//! create persists, the ARNs it mints, and the Secrets Manager secret the API key
//! itself lives in.
//!
//! One concern, kept beside the token vault rather than inside one `ops/` file:
//! the provider's own ARN, the secret its key is stored under and the response
//! envelopes are shared by the create and by every later read, so two operations
//! cannot report one provider two ways.
//!
//! ## Where the API key lives
//!
//! The key is NOT held in this service's own store. A provider carries a
//! `MANAGED` or an `EXTERNAL` secret source:
//!
//! * `MANAGED` — "the secret is managed by the service" — so the create itself
//!   puts the caller's key into a secret in Secrets Manager, under a name derived
//!   from the vault and the provider ([`managed_api_key_secret_name`]), as the
//!   JSON document a secret's value is ([`managed_api_key_secret_value`]), and
//!   reports that secret's ARN — and no JSON key, the document's layout being
//!   the service's own rather than a secret reference the caller supplied. The
//!   ARN is part of the create's own answer, so it names a secret Secrets
//!   Manager really holds: a client that reads the provider and then reads the
//!   secret finds the key there;
//! * `EXTERNAL` — "you manage the secret yourself in Amazon Web Services Secrets
//!   Manager" — so the create READS the secret the request's `apiKeySecretConfig`
//!   names and reports the ARN Secrets Manager answered with, together with the
//!   `jsonKey` the caller extracts the key with. Nothing is written into it: the
//!   key is the caller's. The read is `GetSecretValue`, which DECRYPTS: a secret
//!   whose KMS key will not decrypt is the modelled `DecryptionFailure`, because
//!   a key the provider cannot read is of no use to it.
//!
//! Secrets Manager is reached the way this crate reaches every other emulated
//! service — through the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) — so this crate names
//! no other service crate.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    ApiKeyCredentialProviderItem, CreateApiKeyCredentialProviderOutput,
    GetApiKeyCredentialProviderOutput, ResourceNotFoundException, Secret, SecretReference,
    UpdateApiKeyCredentialProviderOutput,
};

use super::{timestamp, DEFAULT_REGION};

/// The ARN path segment an API key credential provider of a token vault is
/// addressed under: `ApiKeyCredentialProviderArnType` nests the provider under
/// the vault holding it, `token-vault/<vaultId>/apikeycredentialprovider/<name>`
/// (`smithy_query shape=ApiKeyCredentialProviderArnType`).
pub const API_KEY_CREDENTIAL_PROVIDER_ARN_TYPE: &str = "apikeycredentialprovider";

/// The resource noun [`super::resource_not_found`] names for a SECRET this
/// service could not resolve for a provider.
pub const RESOURCE_SECRET: &str = "secret";

/// How the READ route words the 404 for an API key credential provider this
/// account does not hold: the resource type and the name the request addressed
/// it by ("ApiKeyCredentialProvider not found for <name>").
///
/// The DELETE route answers no 404 for a merely absent name — its empty 204
/// success is satisfied by the provider's absence — so this sentence belongs to
/// the routes that have to resolve the provider to answer at all.
///
/// The credential-provider routes do NOT take the shared
/// [`super::resource_not_found`] sentence — they name the resource type and echo
/// the `name` the caller asked for, which is the identifier those routes address
/// a provider by. Kept here rather than in one `ops/` file so a route that words
/// it this way cannot drift from another; the UPDATE
/// route words it differently
/// ([`api_key_credential_provider_not_found_on_update`]).
pub fn api_key_credential_provider_not_found(name: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("ApiKeyCredentialProvider not found for {name}")),
    }
}

/// How the UPDATE route words the same miss: the resource type spelled as that
/// route spells it, and that it is not there.
///
/// Entirely fixed text — nothing of the request is echoed, because the remedy
/// does not depend on which name was asked for: the caller creates the provider
/// or corrects the name. The routes of this service do not share one sentence
/// for a missing resource — the read and the delete above echo the `name` they
/// could not resolve, while this one states the resource type alone, as the
/// payment credential provider's routes do
/// ([`super::PAYMENT_CREDENTIAL_PROVIDER_NOT_FOUND_MESSAGE`]) — so each route's
/// wording lives beside the resource it is about rather than being guessed from
/// another's.
pub const API_KEY_CREDENTIAL_PROVIDER_NOT_FOUND_ON_UPDATE_MESSAGE: &str =
    "ApiKey CredentialProvider not found";

/// The modelled not-found error the UPDATE route answers with for an API key
/// credential provider this account does not hold.
pub fn api_key_credential_provider_not_found_on_update() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(API_KEY_CREDENTIAL_PROVIDER_NOT_FOUND_ON_UPDATE_MESSAGE.to_string()),
    }
}

/// The sentence a credential-provider create is refused with when the `name` it
/// carries is one this account already holds a provider under ("Credential
/// provider with name: <name> already exists").
///
/// A `CredentialProviderName` "must be unique within your account"
/// (`smithy_query doc shape=CreateApiKeyCredentialProvider member=name`), and
/// the token vault reports a repeated one as a failure of the REQUEST — the 400
/// `ValidationException` — rather than as a conflict with the stored provider:
/// nothing about the held provider changes, the caller's input is what cannot be
/// served. The refusal carries this sentence and nothing besides, which is why
/// the handlers answer it through [`crate::scaffolded::Scaffolded::validation`]
/// rather than through the modelled shape, whose `@required` `reason` would add
/// a member the identity plane does not report.
///
/// The text around the name is fixed; the name is the one the request carried.
/// Shared by every credential-provider create of the vault — the API key, the
/// OAuth2 and the payment plane all address a provider by that one name — so one
/// taken name cannot be refused in three different sentences.
pub fn credential_provider_name_taken(name: &str) -> String {
    format!("Credential provider with name: {name} already exists")
}

/// `SecretSourceType` values. The enum's full value list is `MANAGED | EXTERNAL`
/// (`smithy_query shape=SecretSourceType`).
pub const SECRET_SOURCE_MANAGED: &str = "MANAGED";
pub const SECRET_SOURCE_EXTERNAL: &str = "EXTERNAL";

/// The `SecretSourceType` value set this plane's refusal of a value outside the type
/// ENUMERATES, in the order this endpoint lists it.
///
/// This is the endpoint's OWN datum, not the shipped snapshot's: the set a refusal
/// enumerates is the one the service publishes to a caller correcting its request, and this
/// endpoint lists the two values the type declares in an order of its own — the shipped
/// snapshot declares them `[MANAGED, EXTERNAL]`
/// (`smithy_query(query="shape",shape="SecretSourceType")`), and the recorded refusal of an
/// `apiKeySecretSource` outside the type enumerates `[EXTERNAL, MANAGED]`.
///
/// Only the SENTENCE is this set's. What ADMITS a value is still the model, walked by the
/// framework: both values name a source this plane serves ([`RequestedApiKeySecret`]). It is
/// stated once here and read by the one place each refusal is worded
/// (`crate::service::validation`).
pub const PUBLISHED_SECRET_SOURCES: &[&str] = &[SECRET_SOURCE_EXTERNAL, SECRET_SOURCE_MANAGED];

/// The request members whose rules the model states in prose, so the framework's
/// constraint walk cannot refuse them and a handler must.
pub const API_KEY_MEMBER: &str = "apiKey";
pub const API_KEY_SECRET_CONFIG_MEMBER: &str = "apiKeySecretConfig";

/// The sentence a request is refused with when the member its secret source
/// NEEDS is not there ("ApiKeySecretConfig is required when secret source is
/// EXTERNAL").
///
/// The text around the two names is fixed; the variable parts are the member the
/// source needs and the source that needs it. The member is named as this
/// plane's prose names it — the wire's own spelling with its first letter
/// capitalised ([`member_in_prose`]) — rather than as the camelCase token the
/// request carried, and the source is the `SecretSourceType` value in effect.
///
/// Shared by both halves of the rule and by both operations that enforce it, so
/// one missing member cannot be refused in two different sentences.
pub fn secret_member_required(member: &str, source: &str) -> String {
    format!(
        "{} is required when secret source is {source}",
        member_in_prose(member)
    )
}

/// A request member's name as this plane's prose spells it: the wire spelling
/// with its first character upper-cased (`apiKeySecretConfig` ->
/// `ApiKeySecretConfig`), the rest of the camelCase name left as the model
/// declares it.
fn member_in_prose(member: &str) -> String {
    let mut characters = member.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// How many API key credential providers this emulator will hold.
///
/// `CreateApiKeyCredentialProvider` models `ServiceQuotaExceededException` (HTTP
/// 402) for exceeding the real service's quota; this number is not a fidelity
/// claim about that quota but the emulator's own ceiling, set generously so no
/// realistic workflow meets it, so a caller looping on create cannot grow this
/// process's memory without bound.
pub const MAX_API_KEY_CREDENTIAL_PROVIDERS: usize = 1_000;

/// The prefix the service holds its OWN managed secrets under in the caller's
/// Secrets Manager, so a managed secret is recognisable as this service's and
/// cannot collide with a name a client chose for a secret of its own.
pub const MANAGED_SECRET_PREFIX: &str = "bedrock-agentcore-identity";

/// What separates that prefix from the PATH of the resource a managed secret
/// belongs to: a secret a service manages on the caller's behalf is named
/// `<service-namespace>!<path>`, and `SecretArn`'s own pattern admits `!` in a
/// secret name for exactly that reason (`smithy_query shape=Secret`) while no
/// name a client chooses for itself may carry it. So the separator is what tells
/// a secret of this service's namespace from a path segment inside it, and a
/// client that parses the name back recovers the namespace from it.
pub const MANAGED_SECRET_NAMESPACE_SEPARATOR: char = '!';

/// The name a secret this service manages for `path` is created under: the
/// service's own namespace, then the path of the resource the secret belongs to.
///
/// Every managed secret of this service is named through here — an API key
/// provider's ([`managed_api_key_secret_name`]), an OAuth2 provider's and a
/// payment provider's — so one rule states where the namespace ends and the
/// resource path begins, and a client that recovers the namespace from one of
/// them recovers it from all of them.
pub fn managed_secret_name(path: &str) -> String {
    format!("{MANAGED_SECRET_PREFIX}{MANAGED_SECRET_NAMESPACE_SEPARATOR}{path}")
}

/// The segment of a managed secret's name that says what is in it.
const MANAGED_SECRET_KIND: &str = "apikey";

/// How many characters the DISCRIMINATOR that ends a managed API key secret's name
/// carries.
///
/// The name of the secret this service mints for a provider ends in a discriminator of
/// its own, after the provider's name: the recorded service creates the secret at
/// `<namespace>!<vault>/apikey/<name>-<discriminator>`, which Secrets Manager then appends
/// its own six random characters to. So the name carries TWO values after the provider's
/// own: one this service mints per provider, and one the secret's owner mints per secret.
/// What is fixed is that the discriminator is there, is this width, and comes between the
/// provider's name and Secrets Manager's suffix; the characters themselves are a per-run
/// value, which is why nothing reads them back.
const MANAGED_SECRET_DISCRIMINATOR_LEN: usize = 8;

/// A discriminator for the managed secret of ONE credential provider: 8 characters of
/// `[0-9a-f]`, derived from the provider's path, the store's mint counter and the instant
/// the provider was created, so two providers created under the same name in the same
/// instant still get distinct secret names.
///
/// Derived through the crate's own hashed-suffix derivation rather than drawn from a
/// random source, for the reason every minted identifier of this service is: a value a
/// response carries has to be reproducible from what was stored. It names a SECRET's path,
/// never a credential — the key itself is in Secrets Manager.
fn managed_secret_discriminator(path: &str, counter: u64, at: SystemTime) -> String {
    super::hex_suffix_of_length(path, counter, at, MANAGED_SECRET_DISCRIMINATOR_LEN)
}

impl super::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState {
    /// Mint the discriminator the managed secret of the provider `provider_name` in the
    /// vault `token_vault_id` is named with ([`managed_secret_discriminator`]).
    ///
    /// Minted ONCE per provider, by the create that mints the provider, and kept on its
    /// record: every later write of that provider's key goes into the secret of the same
    /// name, so an update replaces the key the provider reports rather than leaving a
    /// second secret behind it.
    pub fn mint_managed_secret_discriminator(
        &mut self,
        token_vault_id: &str,
        provider_name: &str,
        at: SystemTime,
    ) -> String {
        self.mint_counter = self.mint_counter.wrapping_add(1);
        managed_secret_discriminator(
            &format!("{token_vault_id}/{MANAGED_SECRET_KIND}/{provider_name}"),
            self.mint_counter,
            at,
        )
    }
}

/// The JSON key the service's own managed secret holds the API key under: a
/// secret's value is a JSON document, so the key sits in it under a name of its
/// own. That name is the layout of a secret this SERVICE manages rather than a
/// secret reference the caller supplied, so it is NOT what the provider reports
/// as its `apiKeySecretJsonKey` — see
/// [`StoredApiKeySecret::json_key`].
pub const MANAGED_SECRET_JSON_KEY: &str = "apiKey";

/// The value the secret holding a `MANAGED` provider's key is stored with: the
/// JSON document carrying the caller's key under [`MANAGED_SECRET_JSON_KEY`].
pub fn managed_api_key_secret_value(api_key: &str) -> String {
    ::serde_json::json!({ MANAGED_SECRET_JSON_KEY: api_key }).to_string()
}

/// The name the secret holding a `MANAGED` provider's API key is created under:
/// the service's own prefix, the token vault the provider belongs to, the
/// provider's name and the discriminator this service minted for that provider
/// ([`MANAGED_SECRET_DISCRIMINATOR_LEN`]), so the name is a function of the
/// resource rather than of anything else the caller sent.
///
/// Every character of it is one Secrets Manager admits in a secret name (ASCII
/// letters, numbers and `/_+=.@-!`, which `CreateSecret` refuses anything
/// outside of), and a `CredentialProviderName` is `^[a-zA-Z0-9\-_]+$` of at most
/// 128 characters (`smithy_query shape=CredentialProviderName`), so the whole
/// name stays well inside that operation's 1..512 length.
pub fn managed_api_key_secret_name(
    token_vault_id: &str,
    provider_name: &str,
    discriminator: &str,
) -> String {
    managed_secret_name(&format!(
        "{token_vault_id}/{MANAGED_SECRET_KIND}/{provider_name}-{discriminator}"
    ))
}

/// `arn:aws:bedrock-agentcore:{region}:{account}:token-vault/{tokenVaultId}/apikeycredentialprovider/{name}`
/// — the provider nested under the token vault that holds it, ending in the name
/// the caller chose, in the ARN namespace of the service that holds the vault
/// ([`super::ARN_SERVICE`]): the namespace every other resource of this service
/// is addressed in, and the one a consumer of a credential provider's ARN
/// requires — `ConsentPortalIdpConfig.credentialProviderArn`'s pattern is
/// `arn:…:bedrock-agentcore:…:token-vault/…/oauth2credentialprovider/…`
/// (`smithy_query shape=ConsentPortalIdpConfig`).
///
/// `ApiKeyCredentialProviderArnType`'s own pattern still spells the legacy `acps`
/// namespace, which the service no longer issues.
pub fn api_key_credential_provider_arn(
    region: &str,
    token_vault_id: &str,
    name: &str,
) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("token-vault/{token_vault_id}/{API_KEY_CREDENTIAL_PROVIDER_ARN_TYPE}/{name}"),
    )
}

/// One API key credential provider of this account, as
/// `CreateApiKeyCredentialProvider` persisted it.
///
/// The name is the identifier: the read, the update and the delete all address a
/// provider by `name`, and it "must be unique within your account"
/// (`smithy_query doc shape=CreateApiKeyCredentialProviderRequest member=name`),
/// so the store is keyed by it.
#[derive(Debug, Clone)]
pub struct ApiKeyCredentialProviderRecord {
    pub name: String,
    pub credential_provider_arn: String,
    /// The secret the provider's API key lives in, as its owner reported it.
    pub secret: StoredApiKeySecret,
    /// The discriminator the secret this service manages for THIS provider is
    /// named with ([`managed_api_key_secret_name`]), minted once by the create
    /// that minted the provider: an update puts the new key into the secret of
    /// that same name rather than leaving a second secret behind the provider.
    pub secret_discriminator: String,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl ApiKeyCredentialProviderRecord {
    /// This provider as `CreateApiKeyCredentialProvider`'s response envelope.
    pub fn create_output(&self) -> CreateApiKeyCredentialProviderOutput {
        CreateApiKeyCredentialProviderOutput {
            api_key_secret_arn: Secret {
                secret_arn: self.secret.secret_arn.clone(),
            },
            api_key_secret_json_key: self.secret.json_key.clone(),
            api_key_secret_source: Some(self.secret.source.clone()),
            name: self.name.clone(),
            credential_provider_arn: self.credential_provider_arn.clone(),
        }
    }

    /// This provider as `GetApiKeyCredentialProvider`'s response envelope — the
    /// members [`Self::create_output`] renders plus the two instants the read
    /// reports, off the one record, so a create and a later read cannot disagree.
    pub fn get_output(&self) -> GetApiKeyCredentialProviderOutput {
        let created = self.create_output();
        GetApiKeyCredentialProviderOutput {
            api_key_secret_arn: created.api_key_secret_arn,
            api_key_secret_json_key: created.api_key_secret_json_key,
            api_key_secret_source: created.api_key_secret_source,
            name: created.name,
            credential_provider_arn: created.credential_provider_arn,
            created_time: timestamp(self.created_at),
            last_updated_time: timestamp(self.updated_at),
        }
    }

    /// Replace the secret this provider's API key lives in with the one an
    /// update supplied, and record the instant it happened.
    ///
    /// An update carries the whole secret configuration — the new key "replaces
    /// the existing API key", and the source and the reference describe where it
    /// is to live — so the provider afterwards carries exactly the secret the
    /// update asked for, with nothing of the previous one left mixed in. What
    /// the update does NOT touch is what identifies the provider rather than
    /// configures it: the name it is addressed by, the ARN minted from that
    /// name, the tags it carries and the instant it was created.
    ///
    /// `lastUpdatedTime` reports when the PROVIDER last changed, so an update that
    /// leaves every member the provider reports exactly as it was leaves that instant
    /// where it was too: rotating the key inside the one managed secret changes the
    /// credential, not the provider, so the get and the list item a client reconciles
    /// against each other stay as they were. An update that moves the key to another
    /// secret, or changes the source or the JSON key the value is read under, DOES
    /// change the provider, and dates it at the change.
    pub fn apply_update(&mut self, secret: StoredApiKeySecret, at: SystemTime) {
        let reconfigured = secret.secret_arn != self.secret.secret_arn
            || secret.json_key != self.secret.json_key
            || secret.source != self.secret.source;
        self.secret = secret;
        if reconfigured {
            self.updated_at = at;
        }
    }

    /// This provider as `UpdateApiKeyCredentialProvider`'s response envelope —
    /// the same members the read reports, off the one record the update has just
    /// written, so the update and a later read cannot disagree.
    pub fn update_output(&self) -> UpdateApiKeyCredentialProviderOutput {
        let read = self.get_output();
        UpdateApiKeyCredentialProviderOutput {
            api_key_secret_arn: read.api_key_secret_arn,
            api_key_secret_json_key: read.api_key_secret_json_key,
            api_key_secret_source: read.api_key_secret_source,
            name: read.name,
            credential_provider_arn: read.credential_provider_arn,
            created_time: read.created_time,
            last_updated_time: read.last_updated_time,
        }
    }

    /// This provider as `ListApiKeyCredentialProviders` reports it: the members
    /// `ApiKeyCredentialProviderItem` declares — the name, the ARN and the two
    /// instants — off the same record the create answered from, so a listing and
    /// a read cannot report one provider two ways.
    ///
    /// The secret the key lives in is NOT among them: the listing's own item
    /// shape declares no secret member
    /// (`smithy_query shape=ApiKeyCredentialProviderItem`).
    pub fn item(&self) -> ApiKeyCredentialProviderItem {
        ApiKeyCredentialProviderItem {
            name: self.name.clone(),
            credential_provider_arn: self.credential_provider_arn.clone(),
            created_time: timestamp(self.created_at),
            last_updated_time: timestamp(self.updated_at),
        }
    }
}

/// The API key secret of one provider, as every response that reports the
/// provider carries it: who manages it, the ARN its owner holds it at and the
/// JSON key the value is extracted under. The KEY itself is not here — it is in
/// Secrets Manager.
#[derive(Debug, Clone)]
pub struct StoredApiKeySecret {
    /// The ARN Secrets Manager answered with: the secret this service minted for
    /// a `MANAGED` provider, or the one it resolved for the secret an `EXTERNAL`
    /// provider references.
    pub secret_arn: String,
    /// The JSON key the API key is extracted from that secret with, as every
    /// response reporting this provider carries it: the one the caller's own
    /// `SecretReference` named, and NONE for a secret the service manages, whose
    /// document layout the caller never named.
    pub json_key: Option<String>,
    /// The EFFECTIVE [`SECRET_SOURCE_MANAGED`] / [`SECRET_SOURCE_EXTERNAL`].
    pub source: String,
}

/// The API key secret ONE request asks a provider to carry: where the key is to
/// live, and therefore what the request has to do about it.
///
/// Shared by the create and the update, which describe the secret with the same
/// three members and so decide it by the same rule: neither can accept a secret
/// configuration the other would refuse, and a provider's secret is reported one
/// way whichever operation wrote it.
#[derive(Debug, Clone)]
pub enum RequestedApiKeySecret {
    /// The service manages the secret, so the request's own key is what goes
    /// into it.
    Managed(String),
    /// The caller manages the secret, which the request references by id and
    /// extracts the key from under `json_key`.
    External { secret_id: String, json_key: String },
}

impl RequestedApiKeySecret {
    /// What the request asks for the provider's secret, or the sentence its
    /// members are refused with.
    ///
    /// Two rules the model states in PROSE on the members themselves, so the
    /// framework's constraint walk cannot refuse them and this must: the secret
    /// reference "is required when apiKeySecretSource is set to EXTERNAL"
    /// (`smithy_query doc shape=CreateApiKeyCredentialProviderRequest
    /// member=apiKeySecretConfig`), and a service-managed secret is the place
    /// the key is "encrypted and stored securely" — the value member has a
    /// modelled default of `""`, so a request that leaves it out is
    /// indistinguishable from one that sends it empty, and either way there is
    /// nothing to store.
    ///
    /// The refusal is the SENTENCE alone ([`secret_member_required`]), which is
    /// what the caller of either operation answers with: the identity plane
    /// reports a validation failure of its own as the message and nothing
    /// besides, the way a taken provider name is reported
    /// ([`credential_provider_name_taken`]), so the modelled shape's `reason` and
    /// `fieldList` — members that plane does not report — are not filled in.
    pub fn from_input(
        api_key: Option<&str>,
        requested_source: Option<&str>,
        config: Option<&SecretReference>,
    ) -> Result<Self, String> {
        let source = effective_secret_source(requested_source, config.is_some());
        if source == SECRET_SOURCE_EXTERNAL {
            let reference = config.ok_or_else(|| {
                secret_member_required(API_KEY_SECRET_CONFIG_MEMBER, SECRET_SOURCE_EXTERNAL)
            })?;
            return Ok(Self::External {
                secret_id: reference.secret_id.clone(),
                json_key: reference.json_key.clone(),
            });
        }
        let api_key = api_key.unwrap_or_default();
        if api_key.is_empty() {
            return Err(secret_member_required(API_KEY_MEMBER, SECRET_SOURCE_MANAGED));
        }
        Ok(Self::Managed(api_key.to_string()))
    }

    /// Carry out what the request asked for, against the service that owns the
    /// secrets, and report the secret the provider is to carry.
    ///
    /// An EXTERNAL provider's secret is the CALLER's: nothing is written into
    /// it, so an `apiKey` sent alongside the reference is not stored anywhere.
    /// The model states no rule making the two members exclusive, so a request
    /// carrying both is served rather than refused over it.
    ///
    /// Call it with NO state guard held — it awaits.
    pub async fn resolve<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
        self,
        engine: &Eng,
        ctx: &::smithy_server_runtime::OperationContext<'_>,
        region: &str,
        token_vault_id: &str,
        provider_name: &str,
        discriminator: &str,
    ) -> Result<StoredApiKeySecret, ApiKeySecretProblem> {
        match self {
            Self::Managed(api_key) => Ok(StoredApiKeySecret {
                secret_arn: store_managed_api_key(
                    engine,
                    ctx,
                    region,
                    token_vault_id,
                    provider_name,
                    discriminator,
                    &api_key,
                )
                .await?,
                // A secret the SERVICE manages carries the key under a JSON key
                // of the service's own choosing, which no `SecretReference` of
                // the request named: there is no caller-supplied JSON key to
                // report, so the optional member is omitted.
                json_key: None,
                source: SECRET_SOURCE_MANAGED.to_string(),
            }),
            Self::External {
                secret_id,
                json_key,
            } => Ok(StoredApiKeySecret {
                secret_arn: referenced_external_secret_arn(ctx, region, &secret_id).await?,
                json_key: Some(json_key),
                source: SECRET_SOURCE_EXTERNAL.to_string(),
            }),
        }
    }
}

/// The secret source a request asks for: the one it named, else the one its
/// members imply.
///
/// A request that references a secret of its own
/// (`apiKeySecretConfig`, "Required when apiKeySecretSource is set to EXTERNAL")
/// is asking for that secret to be used; anything else is the service managing
/// the secret it stores the caller's `apiKey` in.
pub fn effective_secret_source(requested: Option<&str>, has_secret_config: bool) -> &str {
    match requested {
        Some(SECRET_SOURCE_EXTERNAL) => SECRET_SOURCE_EXTERNAL,
        Some(SECRET_SOURCE_MANAGED) => SECRET_SOURCE_MANAGED,
        _ if has_secret_config => SECRET_SOURCE_EXTERNAL,
        _ => SECRET_SOURCE_MANAGED,
    }
}

/// The message this service refuses a credential provider with when a secret
/// the caller references cannot be decrypted.
///
/// Fixed text: nothing of the request or of the state is interpolated, because
/// the remedy does not depend on which secret or which key was at fault — the
/// caller fixes the key's permissions and retries. Shared by every credential
/// provider plane of this crate, so one undecryptable secret is reported in one
/// sentence whichever provider referenced it.
pub const SECRET_UNDECRYPTABLE_MESSAGE: &str =
    "Unable to decrypt the provided secret. Verify KMS key permissions.";

/// Why the secret an API key credential provider's key lives in could not be
/// reported.
#[derive(Debug)]
pub enum ApiKeySecretProblem {
    /// Secrets Manager answered that this account holds no such secret, so the
    /// request references a resource that does not exist.
    Absent,
    /// Secrets Manager will not decrypt the secret: the state of its own KMS
    /// key. The secret is there, but its value cannot be read, so a credential
    /// provider over it would carry a credential nothing can use.
    Undecryptable,
    /// Secrets Manager could not be asked, or refused the call: nothing is known
    /// about the secret, so there is no ARN to report. Carries the rendering of
    /// what came back, for the trace.
    Unavailable(String),
}

/// Put `api_key` into the Secrets Manager secret a `MANAGED` provider's key lives
/// in, and report that secret's ARN.
///
/// The secret is created under [`managed_api_key_secret_name`], carrying the key
/// as the JSON document [`managed_api_key_secret_value`] builds; the store itself
/// is the shared one every credential-provider plane of this crate uses
/// ([`store_managed_secret`]), so the ARN reported is the one Secrets Manager
/// answered with.
///
/// Call it with NO state guard held — it awaits.
pub async fn store_managed_api_key<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    token_vault_id: &str,
    provider_name: &str,
    discriminator: &str,
    api_key: &str,
) -> Result<String, ApiKeySecretProblem> {
    store_managed_secret(
        engine,
        ctx,
        region,
        token_vault_id,
        &managed_api_key_secret_name(token_vault_id, provider_name, discriminator),
        &managed_api_key_secret_value(api_key),
    )
    .await
}

/// Put `value` into the Secrets Manager secret named `name`, which is a secret
/// this SERVICE manages for a credential provider of the token vault
/// `token_vault_id`, and report that secret's ARN.
///
/// A secret already standing under that name is the provider's own — the name is
/// derived from the provider — so the value is put into it as a new version
/// rather than refused. Shared by the credential-provider stores of this crate
/// (the API key provider above and the payment provider beside it), so no two of
/// them differ about how a managed secret is written or which ARN is reported
/// for it.
///
/// The write is made as this service's OWN principal
/// ([`super::service_principal_call`]), for the token vault the provider belongs
/// to: the name is in the namespace Secrets Manager reserves for this service's
/// managed secrets, which only this service may write in, and a secret it holds
/// is likewise only this service's to change. A call that cannot be made that way
/// falls back to this emulator's own identity, which is the narrower of the two.
///
/// Call it with NO state guard held — it awaits.
pub(crate) async fn store_managed_secret<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    token_vault_id: &str,
    name: &str,
    value: &str,
) -> Result<String, ApiKeySecretProblem> {
    let own_call = super::service_principal_call::ServicePrincipalCall::begin(
        engine,
        ctx,
        &super::token_vault_arn(region, token_vault_id),
    );
    let client = match &own_call {
        Some(call) => call.secrets_manager_client(ctx, region),
        None => secrets_manager_client(ctx, region),
    };
    let created = client
        .create_secret()
        .name(name)
        .secret_string(value)
        .send()
        .await;
    match created {
        Ok(answer) => arn_of(answer.arn, "CreateSecret"),
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|service| service.is_resource_exists_exception()) =>
        {
            put_managed_secret_value(&client, name, value).await
        }
        // The one other way this name can be taken is by this service's OWN
        // secret under a deletion a previous provider of the name had scheduled
        // for it
        // ([`super::credential_provider_secret_retirement::retire_minted_secrets`]):
        // Secrets Manager refuses a create naming a secret scheduled for
        // deletion rather than reporting the name as merely taken. The schedule
        // is this service's own to lift, so the secret is taken back out of it
        // and the new value put into it — which is what makes the provider's
        // name reusable, and leaves the provider reporting the secret ITS own
        // create stored.
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|service| service.is_invalid_request_exception()) =>
        {
            client
                .restore_secret()
                .secret_id(name)
                .send()
                .await
                .map_err(|error| {
                    unavailable(::aws_smithy_types::error::display::DisplayErrorContext(&error))
                })?;
            put_managed_secret_value(&client, name, value).await
        }
        Err(error) => Err(unavailable(
            ::aws_smithy_types::error::display::DisplayErrorContext(&error),
        )),
    }
}

/// Put `value` into the secret already standing under `name` as a new version,
/// and report the ARN Secrets Manager answered with.
async fn put_managed_secret_value(
    client: &::aws_sdk_secretsmanager::Client,
    name: &str,
    value: &str,
) -> Result<String, ApiKeySecretProblem> {
    let put = client
        .put_secret_value()
        .secret_id(name)
        .secret_string(value)
        .send()
        .await
        .map_err(|error| {
            unavailable(::aws_smithy_types::error::display::DisplayErrorContext(&error))
        })?;
    arn_of(put.arn, "PutSecretValue")
}

/// The ARN of the secret an `EXTERNAL` credential provider references, as
/// Secrets Manager reports it for the `secretId` the caller named — which may be
/// the secret's name or its whole ARN, both of which that service resolves.
///
/// Nothing is written: the secret is the caller's. The read is `GetSecretValue`,
/// the call that DECRYPTS the value, because a credential the provider cannot
/// read is of no use to it: a secret whose KMS key will not decrypt is
/// [`ApiKeySecretProblem::Undecryptable`] and a `secretId` Secrets Manager holds
/// no secret for is [`ApiKeySecretProblem::Absent`]. The ARN reported is the one
/// Secrets Manager answered with, never the string the request carried, so a
/// provider is never recorded against a secret nothing holds.
///
/// Shared by every credential-provider plane of this crate, so none of them can
/// accept a secret another would refuse.
///
/// Call it with NO state guard held — it awaits.
pub async fn referenced_external_secret_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    secret_id: &str,
) -> Result<String, ApiKeySecretProblem> {
    referenced_external_secret(ctx, region, secret_id)
        .await
        .map(|secret| secret.arn)
}

/// One secret of the CALLER's own, as the read above resolved it: the ARN its
/// owner holds it at and the value that read decrypted.
///
/// The value is here for the ONE thing a credential provider's create does with
/// it: a vendor that fixes what kind of key its credential is has that key held
/// to that kind wherever the key lives, so the create reads the referenced
/// secret's document to find it. Nothing else of this crate looks at it, and no
/// response carries it.
pub struct ReferencedSecret {
    /// The ARN Secrets Manager answered with, which is what a provider reports.
    pub arn: String,
    /// The secret's current `SecretString`, when it holds one — a secret holding
    /// binary carries none.
    pub secret_string: Option<String>,
}

/// Prints the ARN and whether a value came back, never the value: the value is a
/// credential of the caller's, so nothing formats it.
impl ::std::fmt::Debug for ReferencedSecret {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ReferencedSecret")
            .field("arn", &self.arn)
            .field("holds_a_value", &self.secret_string.is_some())
            .finish()
    }
}

/// [`referenced_external_secret_arn`], with the decrypted value beside the ARN.
///
/// Call it with NO state guard held — it awaits.
pub async fn referenced_external_secret(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    secret_id: &str,
) -> Result<ReferencedSecret, ApiKeySecretProblem> {
    match secrets_manager_client(ctx, region)
        .get_secret_value()
        .secret_id(secret_id)
        .send()
        .await
    {
        Ok(answer) => Ok(ReferencedSecret {
            arn: arn_of(answer.arn, "GetSecretValue")?,
            secret_string: answer.secret_string,
        }),
        Err(error) => {
            let service = error.as_service_error();
            if service.is_some_and(|failure| failure.is_decryption_failure()) {
                return Err(ApiKeySecretProblem::Undecryptable);
            }
            if service.is_some_and(|failure| failure.is_resource_not_found_exception()) {
                return Err(ApiKeySecretProblem::Absent);
            }
            Err(unavailable(
                ::aws_smithy_types::error::display::DisplayErrorContext(&error),
            ))
        }
    }
}

/// The ARN a Secrets Manager answer reported, or [`ApiKeySecretProblem`] when it
/// reported none: the provider's own answer names that secret, so there is
/// nothing to report without it.
fn arn_of(arn: Option<String>, operation: &str) -> Result<String, ApiKeySecretProblem> {
    arn.ok_or_else(|| {
        ApiKeySecretProblem::Unavailable(format!("{operation} answered with no secret ARN"))
    })
}

/// A failed Secrets Manager call as [`ApiKeySecretProblem::Unavailable`], with
/// what came back rendered for the trace.
pub(crate) fn unavailable(detail: impl ::std::fmt::Display) -> ApiKeySecretProblem {
    ApiKeySecretProblem::Unavailable(detail.to_string())
}

/// The Secrets Manager client this crate's credential-provider stores store and
/// resolve a secret through: the in-process callback into this same emulator, at
/// the endpoint of the REQUEST's own Region, so the secret lands where the
/// provider's own ARN says the provider is.
///
/// Signed with the emulator's own credentials, which is what a READ of a secret
/// needs. A WRITE of a secret this service manages is made as this service's own
/// principal instead ([`super::service_principal_call`]), through the same client
/// below.
pub(crate) fn secrets_manager_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_secretsmanager::Client {
    secrets_manager_client_signed_by(ctx, region, None)
}

/// [`secrets_manager_client`], signed with `credentials` — an access key id and
/// its secret — when a call is made as something other than this emulator's own
/// identity, and with the emulator's own credentials otherwise.
///
/// One client configuration, so a read and a write of the same secret cannot
/// differ in transport, Region or endpoint; only the identity the call presents
/// differs, which is the whole point of the distinction.
pub(crate) fn secrets_manager_client_signed_by(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    credentials: Option<(&str, &str)>,
) -> ::aws_sdk_secretsmanager::Client {
    let region = if region.is_empty() {
        DEFAULT_REGION.to_string()
    } else {
        region.to_string()
    };
    let builder = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.clone(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch
        // for a stalled stream, and each of those would need a sleep implementation
        // this client is not given. The same goes for caching the identity: the
        // credentials are handed over directly.
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        );
    // Only the IDENTITY the call presents differs: the credential minted for one
    // call this service makes as its own principal, or the emulator's own.
    let config = match credentials {
        Some((access_key_id, secret)) => builder
            .credentials_provider(::aws_sdk_secretsmanager::config::Credentials::new(
                access_key_id,
                secret,
                None,
                None,
                "aws-emulator",
            ))
            .build(),
        None => builder
            .credentials_provider(ctx.callback().aws_credentials_provider())
            .build(),
    };
    ::aws_sdk_secretsmanager::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    //! What the name of a secret this service manages has to be true of, read off the
    //! minting itself rather than off a request.

    use super::*;

    /// Every character `SecretArn`'s pattern admits in a secret's name:
    /// `[a-zA-Z0-9-_/+=.@!]` (`smithy_query shape=Secret`).
    fn is_secret_arn_name_character(character: char) -> bool {
        character.is_ascii_alphanumeric()
            || matches!(character, '-' | '_' | '/' | '+' | '=' | '.' | '@' | '!')
    }

    /// Every secret this service manages is named `<namespace>!<resource path>`: the
    /// namespace, then the separator a service-managed secret's name carries, then the path
    /// of the resource the secret belongs to — and nothing in the name is outside what
    /// `SecretArn` admits.
    ///
    /// The rows span the three families that hold a managed secret (an API key provider's,
    /// an OAuth2 provider's and each of a payment provider's two), the token vault the
    /// provider belongs to, and the character classes a `CredentialProviderName` admits.
    #[test]
    fn every_managed_secret_name_separates_the_namespace_with_the_service_separator() {
        let rows: [(&str, String, &str); 6] = [
            (
                "an API key provider of the default vault",
                managed_api_key_secret_name("default", "my-provider", "0a1b2c3d"),
                "default/apikey/my-provider-0a1b2c3d",
            ),
            (
                "an API key provider of another vault",
                managed_api_key_secret_name("vault_2", "Provider_9", "deadbeef"),
                "vault_2/apikey/Provider_9-deadbeef",
            ),
            (
                "an OAuth2 provider",
                super::super::oauth2_credential_providers::managed_oauth2_secret_name(
                    "default",
                    "idp-provider",
                ),
                "default/oauth2/idp-provider",
            ),
            (
                "an OAuth2 provider of another vault",
                super::super::oauth2_credential_providers::managed_oauth2_secret_name(
                    "vault-3",
                    "IDP_9",
                ),
                "vault-3/oauth2/IDP_9",
            ),
            (
                "one secret of a payment provider",
                super::super::payment_credential_providers::managed_payment_secret_name(
                    "default",
                    "pay-provider",
                    "apiKey",
                ),
                "default/paymentcredentialprovider/pay-provider/apiKey",
            ),
            (
                "the other secret of the same payment provider",
                super::super::payment_credential_providers::managed_payment_secret_name(
                    "default",
                    "pay-provider",
                    "apiSecret",
                ),
                "default/paymentcredentialprovider/pay-provider/apiSecret",
            ),
        ];

        for (case, name, path) in rows {
            let expected = format!("{MANAGED_SECRET_PREFIX}{MANAGED_SECRET_NAMESPACE_SEPARATOR}{path}");
            assert_eq!(
                name, expected,
                "case {case:?}: expected {expected}, got {name}"
            );
            // The separator appears where the namespace ENDS and nowhere else, so a client
            // that splits the name on it recovers the namespace and the resource path.
            assert_eq!(
                name.matches(MANAGED_SECRET_NAMESPACE_SEPARATOR).count(),
                1,
                "case {case:?}: expected one namespace separator, got {name}"
            );
            assert_eq!(
                name.split_once(MANAGED_SECRET_NAMESPACE_SEPARATOR),
                Some((MANAGED_SECRET_PREFIX, path)),
                "case {case:?}: expected the namespace before the separator, got {name}"
            );
            assert!(
                name.chars().all(is_secret_arn_name_character),
                "case {case:?}: every character must be one a secret ARN admits, got {name}"
            );
        }
    }

    /// The secret this service manages for an API key provider is named with a
    /// DISCRIMINATOR of its own after the provider's name: the provider's path, then a
    /// hyphen, then 8 characters of `[0-9a-f]` — which is what Secrets Manager then
    /// appends its own six to.
    ///
    /// The rows span what the minting generalises over: the token vault, the character
    /// classes a `CredentialProviderName` admits, the mint counter and the instant. Two
    /// mints of the SAME provider path differ, which is what keeps one provider's secret
    /// apart from a later provider of the same name.
    #[test]
    fn a_managed_api_key_secret_is_named_with_a_per_provider_discriminator() {
        let instant = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        let rows: [(&str, &str, &str, u64, SystemTime); 4] = [
            ("the default vault", "default", "my-provider", 1, instant),
            ("another vault", "vault_2", "Provider_9", 2, instant),
            (
                "the same provider at another counter",
                "default",
                "my-provider",
                2,
                instant,
            ),
            (
                "the same provider at another instant",
                "default",
                "my-provider",
                1,
                instant + ::std::time::Duration::from_secs(1),
            ),
        ];

        let mut minted = Vec::new();
        for (case, vault, provider, counter, at) in rows {
            let discriminator = managed_secret_discriminator(
                &format!("{vault}/{MANAGED_SECRET_KIND}/{provider}"),
                counter,
                at,
            );
            assert_eq!(
                discriminator.len(),
                MANAGED_SECRET_DISCRIMINATOR_LEN,
                "case {case:?}: expected {MANAGED_SECRET_DISCRIMINATOR_LEN} characters, got \
                 {discriminator:?}"
            );
            assert!(
                discriminator.chars().all(|character| character.is_ascii_digit()
                    || ('a'..='f').contains(&character)),
                "case {case:?}: expected lower-case hex, got {discriminator:?}"
            );
            let name = managed_api_key_secret_name(vault, provider, &discriminator);
            let expected = format!(
                "{MANAGED_SECRET_PREFIX}{MANAGED_SECRET_NAMESPACE_SEPARATOR}{vault}/\
                 {MANAGED_SECRET_KIND}/{provider}-{discriminator}"
            );
            assert_eq!(
                name, expected,
                "case {case:?}: expected {expected}, got {name}"
            );
            assert!(
                name.chars().all(is_secret_arn_name_character),
                "case {case:?}: every character must be one a secret ARN admits, got {name}"
            );
            minted.push((case, discriminator));
        }

        for (index, (case, discriminator)) in minted.iter().enumerate() {
            for (other_case, other) in minted.iter().skip(index + 1) {
                assert_ne!(
                    discriminator, other,
                    "case {case:?} against {other_case:?}: two mints must not collide, got \
                     {discriminator:?}"
                );
            }
        }
    }
}
