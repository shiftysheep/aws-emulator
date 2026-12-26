// SPDX-License-Identifier: CC0-1.0

//! The customer managed KMS key configuration data is encrypted under, and the
//! cryptographic calls AppConfig makes on that key while serving a caller.
//!
//! # The rule
//!
//! `KmsKeyIdentifier` is "the identifier for an Key Management Service key to encrypt new
//! configuration data versions in the AppConfig hosted configuration store … The identifier
//! can be an KMS key ID, alias, or the Amazon Resource Name (ARN) of the key ID or alias"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="KmsKeyIdentifier")`),
//! and `KmsKeyArn` is "the Amazon Resource Name of the Key Management Service key that was
//! used to encrypt this specific version of the configuration data in the AppConfig hosted
//! configuration store" (`HostedConfigurationVersion$KmsKeyArn`). So naming a key is not
//! metadata: ENCRYPTING under a key is a cryptographic operation on it, and every operation
//! that performs one is decided by the authority in force over that key.
//!
//! Two things follow, and this module holds both:
//!
//! * which key a resource names, as an ARN ([`key_arn`]) — the form every projection of a
//!   resource that named a key reports, which is the identifier itself where the request
//!   already gave one, the alias's own ARN for `alias/<name>`, and the key ARN of the
//!   request's Region and account for a bare key id;
//! * whether the CALLER may have AppConfig perform the operation under that key — a write of
//!   a hosted configuration version and the start of a deployment draw a data key from it
//!   ([`SEAL_OPERATION`]), and serving a version's bytes opens that data key again
//!   ([`OPEN_OPERATION`]) — which is the key service's OWN decision, taken against the key
//!   policy, the caller's identity-based policies and the grants on the key, under the
//!   encryption context the operation is made in.
//!
//! The encryption context is what confines a key to ONE resource: each call carries the ARN
//! of the resource being encrypted ([`HOSTED_CONFIGURATION_VERSION_CONTEXT_NAME`],
//! [`DEPLOYMENT_CONTEXT_NAME`]), so a key policy conditioned on that entry admits the
//! version or deployment it names and refuses the next one.
//!
//! # Whose call it is
//!
//! None of these calls is one the client made itself: each is made BY AppConfig FOR the
//! caller it is serving, so it arrives at the key service in a FORWARD ACCESS SESSION
//! ([`::service_common::forward_access_sessions`]) naming this service's own path to the
//! key — the caller's principal decides it, and `kms:ViaService` answers this service's
//! regional endpoint, so a key confined to AppConfig's use of it serves these calls while
//! refusing the caller's own direct ones.
//!
//! The key service is reached the way the framework documents a handler reaching another
//! emulated service ([`smithy_server_runtime::OperationContext::callback`]): the AWS SDK
//! driven over the emulator's own in-process transport, so no socket is opened and nothing
//! outside this process is reachable from it.
//!
//! # What is kept
//!
//! The data key a write draws is kept only in its WRAPPED form
//! ([`SealedConfigurationKey`]), which only the key that wrapped it opens; the plaintext
//! copy is dropped with the call it was drawn for and is never stored. Serving the version
//! takes opening that wrapped copy again, so a read is served only while the key still
//! decrypts it and the caller's authority still reaches that decrypt. The version's own
//! bytes are held in this emulator's process memory rather than sealed under the data key:
//! what the two calls decide is whether the key, and the caller's authority on it, reach
//! the write and the read.
//!
//! An emulator assembled WITHOUT the key service reached no key at all, so it establishes
//! nothing and refuses nothing: the resource records the key it named and keeps no wrapped
//! copy, and the read that would open one opens nothing.

use std::collections::HashMap;

use ::aws_sdk_kms::error::{ProvideErrorMetadata, SdkError};
use ::aws_smithy_runtime_api::client::orchestrator::HttpResponse;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_common::query_error_envelope::new_request_id;
use ::service_common::relayed_refusal::{answered_request_id, caught_exception_message, CaughtCall};

use super::*;

/// The key service's ARN namespace, which every key ARN this module builds names.
const KMS_NAMESPACE: &str = "kms";

/// What every KMS alias name opens with, which is also the resource type of an alias ARN:
/// an identifier of this form names an ALIAS, so its ARN form is the alias's own.
const ALIAS_PREFIX: &str = "alias/";

/// The resource type of a KMS KEY ARN, which a bare key id is addressed as.
const KEY_PREFIX: &str = "key/";

/// What every ARN opens with, so an identifier that is already one is reported as it was
/// given.
const ARN_PREFIX: &str = "arn:";

/// The KMS operation encrypting configuration data performs on the key: the data key the
/// configuration is encrypted under is one that key generates.
pub const SEAL_OPERATION: &str = "GenerateDataKey";

/// The KMS operation serving encrypted configuration data performs on the key that
/// encrypted it: the wrapped data key is one only that key opens.
pub const OPEN_OPERATION: &str = "Decrypt";

/// The encryption-context entry every call on a HOSTED CONFIGURATION VERSION's key is made
/// under: the version's own ARN, which binds the data key to the one version it was drawn
/// for and is what a key policy conditioned on the context confines the key to.
pub const HOSTED_CONFIGURATION_VERSION_CONTEXT_NAME: &str =
    "aws:appconfig:hostedconfigurationversion:arn";

/// The encryption-context entry every call on a DEPLOYMENT's key is made under: that
/// deployment's own ARN, the same binding one level down from the environment.
pub const DEPLOYMENT_CONTEXT_NAME: &str = "aws:appconfig:deployment:arn";

/// What a deployment of configuration data a customer managed key seals is refused with when
/// the call itself names no key: AppConfig has to draw a data key for the deployment from the
/// key that configuration is encrypted under, and the only thing that names it is the
/// request's own `KmsKeyIdentifier`, so a request that carries none cannot be served.
///
/// Fixed text: it states the member the request must carry and the condition that makes it
/// required, and substitutes nothing from the request or from state.
pub const DEPLOYMENT_KEY_REQUIRED_MESSAGE: &str = "KmsKeyIdentifier required when deploying a \
     hosted configuration version that is encrypted with a customer managed key (CMK)";

/// The customer managed key a request or a record names, or `None` where it names none at
/// all — an absent member, and the blank value a member admits — which is configuration
/// data AppConfig encrypts with an AWS owned key and has no cryptographic call to make for.
#[must_use]
pub fn named_key(identifier: Option<&str>) -> Option<&str> {
    identifier
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Why a configuration profile whose configuration lives at `location_uri` may not name the
/// customer managed key `identifier`, as the sentence the request is refused with; `None`
/// where it may — a profile on the hosted store, and a request naming no key at all.
///
/// A profile's key is the key "to encrypt new configuration data versions in the AppConfig
/// hosted configuration store. This attribute is only used for hosted configuration types"
/// (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="KmsKeyIdentifier")`),
/// so it only means anything where AppConfig itself holds the configuration data — the store
/// `LocationUri` selects with [`HOSTED_LOCATION_URI`]. A profile pointing at Parameter Store,
/// Secrets Manager, CodePipeline, an S3 object or an SSM document keeps its configuration
/// where that service holds it, and AppConfig encrypts nothing of it under the caller's key,
/// so naming one for such a profile is refused rather than recorded as an encryption nothing
/// performs. `KmsKeyIdentifier` is optional in the model, which makes this a server-side
/// cross-field rule rather than one the schema walk can refuse.
///
/// Stated as AppConfig's OWN sentence for this rule: it names the member and the kind of
/// configuration data it applies to, and points the caller at the service that holds the
/// configuration instead — entirely fixed text, with nothing substituted from the request or
/// from state, because the rule is a cross-member semantic one rather than a violation of a
/// constraint the input shape declares (the member's own `@length` is satisfied).
#[must_use]
pub fn non_hosted_key_refusal(location_uri: &str, identifier: Option<&str>) -> Option<String> {
    named_key(identifier)?;
    (location_uri != HOSTED_LOCATION_URI).then(|| NON_HOSTED_KEY_MESSAGE.to_string())
}

/// What naming a customer managed key for a configuration profile whose configuration does
/// not live in AppConfig's hosted store is refused with.
///
/// Fixed text: it states the member, the configuration data the member applies to and where
/// encryption is configured for every other source, and substitutes nothing — not the key the
/// request named, and not the location that forbids it.
pub const NON_HOSTED_KEY_MESSAGE: &str = "KmsKeyIdentifier applies only to AppConfig hosted \
     configuration data. For non-hosted configuration sources, configure encryption in the \
     corresponding service.";

/// The ARN of the key `identifier` names, which is what every projection of a resource that
/// named a key reports as `KmsKeyArn`.
///
/// Each of the forms the member admits is reported as the ARN OF THE THING IT NAMES: an
/// identifier that is already an ARN is reported as given, `alias/<name>` as that ALIAS's own
/// ARN, and a bare key id as the key ARN of the Region the request was signed for and the
/// account this emulator presents.
///
/// RECORDED BEHAVIOUR, which is why the alias is reported as an alias rather than resolved to
/// the key behind it, and why no lookup decides the value:
///
/// * a profile that named `alias/<name>` reads back with that ALIAS's ARN — the recording
///   this is grounded in asserts the pair `(KmsKeyIdentifier, KmsKeyArn)` equals
///   `(alias, <the alias's ARN>)`
///   (`issues/things-that-now-work/20261216T193947Z-appconfig-kms-appconfig-never-calls-kms-no-key.md`,
///   check `appconfig__kms.hosted-versions-keep-the-key-their-profile-named-when-written`);
/// * a profile naming an alias the key service holds NONE of is created all the same, and
///   reports that alias's ARN, which is only reportable from the identifier itself
///   (`issues/things-that-do-not-work/20261216T193947Z-appconfig-customer-managed-kms-keys-are-neither-reported.md`,
///   check `appconfig.hosted-version-under-a-missing-kms-alias-rejected-until-the-alias-exists`:
///   the created profile reads back `(pending_alias, pending_arn)`, and it is the hosted-version
///   WRITE under it that is refused until the alias exists).
///
/// What the key an operation actually encrypts under is cannot be read off this: that is the
/// key the cryptographic call resolved ([`seal`]), and a write under an identifier the key
/// service resolves to nothing is refused there rather than stored.
///
/// `region` is that signing Region, already read as a Region label
/// ([`super::request_region`]).
#[must_use]
pub fn key_arn(region: &str, identifier: &str) -> String {
    let identifier = identifier.trim();
    if identifier.starts_with(ARN_PREFIX) {
        return identifier.to_string();
    }
    let resource = if identifier.starts_with(ALIAS_PREFIX) {
        identifier.to_string()
    } else {
        format!("{KEY_PREFIX}{identifier}")
    };
    ::engine::emulator_arn(KMS_NAMESPACE, region, &resource)
}

/// The ARN of one hosted configuration version:
/// `application/<id>/configurationprofile/<id>/hostedconfigurationversion/<number>`, the
/// resource portion AppConfig addresses a version by — and the value the encryption context
/// of every call on that version's key carries.
#[must_use]
pub fn hosted_configuration_version_arn(
    region: &str,
    application_id: &str,
    configuration_profile_id: &str,
    version_number: i32,
) -> String {
    ::engine::emulator_arn(
        SERVICE_NAMESPACE,
        region,
        &format!(
            "application/{application_id}/configurationprofile/{configuration_profile_id}\
             /hostedconfigurationversion/{version_number}"
        ),
    )
}

/// The ARN of one deployment:
/// `application/<id>/environment/<id>/deployment/<number>`, the resource portion this
/// service's own tag operations read back ([`super::parse_resource_arn`]) — and the value
/// the encryption context of every call on that deployment's key carries.
#[must_use]
pub fn deployment_arn(
    region: &str,
    application_id: &str,
    environment_id: &str,
    deployment_number: i32,
) -> String {
    ::engine::emulator_arn(
        SERVICE_NAMESPACE,
        region,
        &format!(
            "application/{application_id}/environment/{environment_id}\
             /deployment/{deployment_number}"
        ),
    )
}

/// The data key one resource's configuration data is encrypted under, as the record of that
/// resource keeps it: the key it was drawn from, the resource it was drawn for, and the
/// WRAPPED copy only that key opens.
#[derive(Clone)]
pub struct SealedConfigurationKey {
    /// The ARN of the key the resource named ([`key_arn`]), which is the `KmsKeyArn` every
    /// projection of that resource reports.
    pub key_arn: String,
    /// The identifier the resource named the key by, kept as given so the open resolves the
    /// same key the seal did.
    identifier: String,
    /// The ARN of the resource the data key was drawn for, which the encryption context of
    /// both legs carries.
    resource_arn: String,
    /// Which encryption-context entry carries [`Self::resource_arn`].
    context_name: &'static str,
    /// The Region the key lives in, which is where both legs are made.
    region: String,
    /// The data key as only its own key can open it; empty where no key service answered
    /// the write at all, which leaves nothing for a read to open.
    wrapped_data_key: Vec<u8>,
}

/// Names the key and the resource it was drawn for, never the wrapped copy: a record that
/// is printed must not print key material, however sealed.
impl std::fmt::Debug for SealedConfigurationKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SealedConfigurationKey")
            .field("key_arn", &self.key_arn)
            .field("resource_arn", &self.resource_arn)
            .finish_non_exhaustive()
    }
}

/// Why the key could not perform the operation the call needed, as the sentence the
/// operation refuses the caller with.
///
/// The sentence is the key service's OWN, and it is relayed the way this workspace relays the
/// answer of a service one of its services called for its caller
/// ([`::service_common::relayed_refusal::caught_exception_message`]): what that service said
/// about the key, then the clause naming which service answered, under which class and
/// status, and the identifier of that answer. What refused the call is the key service's
/// judgement of the key — the authority in force over it, the state it is in, the kind of key
/// it is — so what the caller is told about it is what that service answered.
///
/// Which error CLASS carries it is the asking operation's own, which is why this carries the
/// sentence and never the class.
#[derive(Debug, Clone)]
pub struct KeyRefusal {
    message: String,
}

impl KeyRefusal {
    /// The refusal of a call the key service answered: `sentence` as it worded it, relayed
    /// with the facts of that answer.
    fn relayed(sentence: &str, code: &str, status: u16, request_id: &str) -> Self {
        Self {
            message: caught_exception_message(
                "",
                "",
                sentence,
                CaughtCall {
                    service: KMS_SERVICE_NAME,
                    status,
                    code,
                    request_id,
                },
            ),
        }
    }

    /// What the caller is told: the key service's own answer about the key, and the facts of
    /// that answer.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// The name the key service is relayed under, which is its own name in a wrapped failure.
const KMS_SERVICE_NAME: &str = "AWSKMS";

/// The status a relayed refusal reports: the key service answers a client-side refusal of a
/// cryptographic operation with 400 and a fault of its own with 500, whichever exception
/// shape carries it, so what the relay states is the status of the refusal's CLASS rather
/// than the status line of one answer.
const KMS_CLIENT_STATUS: u16 = 400;
const KMS_FAULT_STATUS: u16 = 500;

/// The error code the key service answers a cryptographic operation no authority in force
/// reaches for, which is the class a refusal read off the key's own authorities belongs to.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// How the relay states a field the relayed answer did not carry.
const ABSENT_FIELD: &str = "null";

/// Draw the data key the resource `resource_arn` has its configuration data encrypted under
/// from the key `identifier` names, as the record of that resource keeps it.
///
/// `request_region` is the Region the caller's own request was signed for; a key named by an
/// ARN lives in the Region THAT ARN names, which is where both legs are made.
///
/// `Err` where the key service says the operation cannot be performed — the caller's
/// authority does not reach it, the key is in a state that performs no cryptographic
/// operation, the identifier resolves to no key — so nothing is stored for a resource whose
/// configuration data could not be encrypted.
pub async fn seal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    identifier: &str,
    resource_arn: &str,
    context_name: &'static str,
) -> Result<SealedConfigurationKey, KeyRefusal> {
    let identifier = identifier.trim();
    let key_arn = key_arn(request_region, identifier);
    let region = key_region(request_region, identifier).to_string();
    let context = encryption_context(context_name, resource_arn);
    let drawn_for = SealedConfigurationKey {
        key_arn: key_arn.clone(),
        identifier: identifier.to_string(),
        resource_arn: resource_arn.to_string(),
        context_name,
        region: region.clone(),
        wrapped_data_key: Vec::new(),
    };

    // The data key is one the caller's own authority on the key has to reach, so the key is
    // asked about THIS caller before anything is drawn under it.
    if let Some(refusal) = use_refusal(engine, ctx, &region, identifier, SEAL_OPERATION, &context) {
        return Err(refusal);
    }

    // Made FOR the caller, so it arrives through this service's own path to the key rather
    // than as a call of the caller's own.
    let session = forward_access_session(engine, ctx, &region);
    let Some(client) = kms_client(ctx, &region, session.as_ref()) else {
        // The key lives in no Region this emulator can address, so no call was made and
        // nothing was said about the key.
        return Ok(drawn_for);
    };
    let answer = client
        .generate_data_key()
        .key_id(identifier)
        .key_spec(::aws_sdk_kms::types::DataKeySpec::Aes256)
        .set_encryption_context(Some(context))
        .send()
        .await;
    let drawn = match answer {
        Ok(drawn) => drawn,
        Err(error) => {
            return match call_failure(&error) {
                // No key service answered, so nothing was said about the key: the resource
                // records the key it named and keeps no wrapped copy (see the module docs).
                CallFailure::NoKms => Ok(drawn_for),
                CallFailure::Failed(refusal) => Err(refusal),
            };
        }
    };
    // Only the wrapped copy is kept; the plaintext data key is dropped with this call.
    let Some(wrapped) = drawn.ciphertext_blob() else {
        return Err(KeyRefusal::relayed(
            UNSTATED_ANSWER,
            ABSENT_FIELD,
            KMS_FAULT_STATUS,
            &new_request_id(),
        ));
    };
    Ok(SealedConfigurationKey {
        wrapped_data_key: wrapped.as_ref().to_vec(),
        ..drawn_for
    })
}

/// Open the data key `sealed` keeps, which is what serving the resource's configuration
/// data takes.
///
/// `Err` where the key service says that decrypt cannot be performed, so the bytes are not
/// served: the caller's authority does not reach it, the key no longer performs a
/// cryptographic operation, or the wrapped copy is not one this key opens. A record holding
/// no wrapped copy has nothing to open (see the module docs).
///
/// A READ: it asks the key to open key material and changes nothing either service holds.
pub async fn open<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    sealed: &SealedConfigurationKey,
) -> Result<(), KeyRefusal> {
    if sealed.wrapped_data_key.is_empty() {
        return Ok(());
    }
    let context = encryption_context(sealed.context_name, &sealed.resource_arn);
    if let Some(refusal) = use_refusal(
        engine,
        ctx,
        &sealed.region,
        &sealed.identifier,
        OPEN_OPERATION,
        &context,
    ) {
        return Err(refusal);
    }
    let session = forward_access_session(engine, ctx, &sealed.region);
    let Some(client) = kms_client(ctx, &sealed.region, session.as_ref()) else {
        // No call was made, which says nothing about the key (see [`seal`]).
        return Ok(());
    };
    let answer = client
        .decrypt()
        .ciphertext_blob(::aws_smithy_types::Blob::new(
            sealed.wrapped_data_key.clone(),
        ))
        .set_encryption_context(Some(context))
        .send()
        .await;
    match answer {
        Ok(_) => Ok(()),
        Err(error) => match call_failure(&error) {
            // The call reached no key service, which says nothing about the key.
            CallFailure::NoKms => Ok(()),
            CallFailure::Failed(refusal) => Err(refusal),
        },
    }
}

/// The encryption context one call on a resource's key is made under: the one entry naming
/// the resource the data key belongs to.
fn encryption_context(context_name: &str, resource_arn: &str) -> HashMap<String, String> {
    HashMap::from([(context_name.to_string(), resource_arn.to_string())])
}

/// The Region the key `identifier` names lives in: the Region its own ARN names, because
/// that is the endpoint holding it, and the Region the request was signed for for an
/// identifier that carries none — a key id, an alias name.
fn key_region<'value>(request_region: &'value str, identifier: &'value str) -> &'value str {
    match ::service_common::arn::parse(identifier) {
        Some(arn) if !arn.region.is_empty() => arn.region,
        _ => request_region,
    }
}

/// Why the key `identifier` names does not let THIS caller have AppConfig perform
/// `operation` on it under `context`, as the key service's own sentence; `None` when it
/// does.
///
/// The judgement is the key service's own
/// ([`kms_store::authorization::authorize_use`]), made against the key policy, the caller's
/// identity-based policies and the grants on the key, with `kms:ViaService` naming this
/// service's path to it — so a policy that grants one cryptographic action and not another
/// decides a write of a configuration version and a read of it on its own.
///
/// `None`, so nothing is refused on evidence that is not there, for: an engine carrying no
/// key service; an identifier that endpoint holds no key for, which the call itself then
/// answers for; and a key AWS MANAGES, whose policy AWS manages for the service that owns
/// it.
///
/// Taken BESIDE the call itself, which the key service authorizes again for the caller whose
/// forward access session it arrives in: this is the decision that is always made for the
/// CALLER, because a call for which no session could be opened is decided by the key service
/// as a direct call of the emulator's own credentials — the one case where the call's own
/// answer would be wider than the caller's authority.
fn use_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
    operation: &str,
    context: &HashMap<String, String>,
) -> Option<KeyRefusal> {
    let keys = kms_store::service_state(engine)?;
    // The caller is resolved before the key store is locked, because resolving it reads the
    // STS and IAM stores.
    let caller = kms_store::authorization::caller(engine, ctx);
    let store = keys.lock();
    let key = match store.resolve(region, identifier) {
        kms_store::KeyRef::Found(key) => key,
        // An identifier whose account segment names no account is refused for want of
        // permission before any key is looked up, with the key service's own sentence.
        kms_store::KeyRef::UnauthorizedAccount => {
            return Some(denied(&kms_store::unauthorized_account_message(operation)))
        }
        kms_store::KeyRef::NotFound | kms_store::KeyRef::MalformedArn => return None,
    };
    if key.key_manager != kms_store::KEY_MANAGER_CUSTOMER {
        return None;
    }
    kms_store::authorization::authorize_use(
        &caller,
        &store,
        region,
        key,
        kms_store::authorization::RequestedUse::through_service(operation, &via_service(region)),
        Some(context),
        None,
    )
    .err()
    .map(|sentence| denied(&sentence))
}

/// The refusal of a cryptographic operation no authority in force reached, as the key service
/// states that class: its own sentence, relayed under the code and status it answers such a
/// refusal with.
///
/// The decision was read off the key's own authorities rather than taken from an answer of
/// its own, so the relay states an identifier of the form such an answer carries
/// ([`::service_common::relayed_refusal::answered_request_id`] does the same for an answer
/// that carried none).
fn denied(sentence: &str) -> KeyRefusal {
    KeyRefusal::relayed(
        sentence,
        ACCESS_DENIED_CODE,
        KMS_CLIENT_STATUS,
        &new_request_id(),
    )
}

/// The value of the `kms:ViaService` condition key for a cryptographic operation AppConfig
/// performs on a caller's behalf: this service's regional endpoint name, which is what a key
/// policy confining a key to AppConfig's use of it names.
fn via_service(region: &str) -> String {
    format!("{SERVICE_NAMESPACE}.{region}.amazonaws.com")
}

/// Open the FORWARD ACCESS SESSION one cryptographic call AppConfig makes on the caller's
/// behalf arrives in, naming this service's own path to the key ([`via_service`]).
///
/// `None` where no session could be opened (see that module), in which case the call is made
/// with the callback's own credentials and the key service decides it as a direct one — the
/// narrower answer, and the one every key that is not confined to a service's path already
/// gives.
fn forward_access_session<'ctx, Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::service_common::forward_access_sessions::InFlightSession<'ctx>> {
    ::service_common::forward_access_sessions::open(engine, ctx, &via_service(region))
}

/// A key-service client over the in-process callback into this same emulator, for a call made
/// in the forward access session `session` ([`::service_common::kms_key::kms_client_in_session`],
/// the workspace's one builder of that client).
///
/// `None` where the Region the key lives in is not a Region label at all, in which case no
/// call is made: the same reading of a Region that module makes for every question put to the
/// key service.
fn kms_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: Option<&::service_common::forward_access_sessions::InFlightSession<'_>>,
) -> Option<::aws_sdk_kms::Client> {
    ::service_common::kms_key::kms_client_in_session(ctx, region, session)
}

/// What a refusal the key service stated no sentence for is reported as: there is nothing of
/// its own to carry, so the call is reported as the one thing that is known about it.
const UNSTATED_ANSWER: &str = "the Key Management Service key did not answer the call";

/// Why a call on the key did not produce a result.
enum CallFailure {
    /// The request reached no key service at all: this emulator was assembled without one,
    /// so the in-process TRANSPORT refused it and nothing was said about the key.
    NoKms,
    /// The call did not do its work: a refusal the key service stated, carried as that
    /// service worded it, or a fault that reached no answer, which has nothing to carry.
    Failed(KeyRefusal),
}

/// Which of the two [`CallFailure`]s an SDK error is, with the key service's own sentence
/// for the one that is an answer about the key.
fn call_failure<E: ProvideErrorMetadata + ::std::error::Error + 'static>(
    error: &SdkError<E, HttpResponse>,
) -> CallFailure {
    let SdkError::ServiceError(context) = error else {
        ::tracing::debug!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "the Key Management Service did not answer the call on a configuration key"
        );
        return CallFailure::Failed(KeyRefusal::relayed(
            UNSTATED_ANSWER,
            ABSENT_FIELD,
            KMS_FAULT_STATUS,
            &new_request_id(),
        ));
    };
    let refused = context.err();
    let code = refused.code();
    if code.is_some_and(|code| {
        code == ::service_common::in_process_refusal::UNKNOWN_SERVICE
            || code == ::service_common::in_process_refusal::AMBIGUOUS_SERVICE
    }) {
        ::tracing::debug!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "no Key Management Service answered the call on a configuration key"
        );
        return CallFailure::NoKms;
    }
    let answered = context.raw();
    let status = if answered.status().as_u16() >= KMS_FAULT_STATUS {
        KMS_FAULT_STATUS
    } else {
        KMS_CLIENT_STATUS
    };
    CallFailure::Failed(KeyRefusal::relayed(
        refused.message().unwrap_or(UNSTATED_ANSWER),
        code.unwrap_or(ABSENT_FIELD),
        status,
        &answered_request_id(answered.headers()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the key a resource names is reported as the ARN of the thing the identifier
    /// names — the identifier itself where it already is one, the ALIAS's own ARN for an
    /// alias name, and the key ARN of the request's Region and account for a bare key id.
    ///
    /// The rows differ along which of the four forms the member admits the identifier is
    /// (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="KmsKeyIdentifier")`:
    /// "an KMS key ID, alias, or the Amazon Resource Name (ARN) of the key ID or alias").
    #[test]
    fn the_key_a_resource_names_is_reported_as_an_arn() {
        let account = ::engine::emulator_account_id();
        let region = "eu-west-2";
        let key_id = "3f2b8c1d-1111-2222-3333-444455556666";
        let multi_region_key_id = "mrk-1234abcd12ab34cd56ef1234567890ab";
        let key_arn_of = |resource: &str| format!("arn:aws:kms:{region}:{account}:{resource}");
        let rows: Vec<(&str, String, String)> = vec![
            (
                "a bare key id",
                key_id.to_string(),
                key_arn_of(&format!("key/{key_id}")),
            ),
            (
                "a multi-Region key id",
                multi_region_key_id.to_string(),
                key_arn_of(&format!("key/{multi_region_key_id}")),
            ),
            (
                "an alias name",
                "alias/configuration".to_string(),
                key_arn_of("alias/configuration"),
            ),
            (
                "a key ARN",
                key_arn_of(&format!("key/{key_id}")),
                key_arn_of(&format!("key/{key_id}")),
            ),
            (
                "an alias ARN",
                key_arn_of("alias/configuration"),
                key_arn_of("alias/configuration"),
            ),
            (
                "a key ARN of another Region",
                format!("arn:aws:kms:us-east-1:{account}:key/{key_id}"),
                format!("arn:aws:kms:us-east-1:{account}:key/{key_id}"),
            ),
        ];
        for (case, identifier, expected) in rows {
            let reported = key_arn(region, &identifier);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: a configuration profile may name a customer managed key only where AppConfig
    /// itself holds the configuration data, which is the store `LocationUri` selects with
    /// [`HOSTED_LOCATION_URI`]; every other location is refused, and a request naming no key
    /// is admitted wherever its configuration lives.
    ///
    /// The rows span the location kinds the model's `LocationUri` documentation lists,
    /// crossed with naming a key and naming none.
    #[test]
    fn a_key_belongs_only_to_the_hosted_store() {
        let locations = [
            ("the hosted store", HOSTED_LOCATION_URI),
            ("an ssm parameter name", "ssm-parameter://my-parameter"),
            (
                "an ssm parameter arn",
                "arn:aws:ssm:us-east-1:000000000000:parameter/my-parameter",
            ),
            ("a codepipeline pipeline", "codepipeline://my-pipeline"),
            ("a secrets manager secret", "secretsmanager://my-secret"),
            ("an s3 object", "s3://amzn-s3-demo-bucket/my-config.json"),
            ("an ssm document", "ssm-document://my-document"),
        ];
        let identifiers = [
            ("a bare key id", Some("3f2b8c1d-1111-2222-3333-444455556666")),
            ("an alias name", Some("alias/configuration")),
            (
                "a key arn",
                Some("arn:aws:kms:eu-west-2:000000000000:key/3f2b8c1d-1111-2222-3333-444455556666"),
            ),
            ("no member at all", None),
            ("the blank value", Some("")),
        ];
        for (location_case, location_uri) in locations {
            for (identifier_case, identifier) in identifiers {
                let refusal = non_hosted_key_refusal(location_uri, identifier);
                let named = named_key(identifier);
                let refused = location_uri != HOSTED_LOCATION_URI && named.is_some();
                let case = format!("{location_case}, {identifier_case}");
                assert_eq!(
                    refusal.is_some(),
                    refused,
                    "case {case:?}: expected refused={refused}, got {refusal:?}"
                );
                if let (Some(message), Some(named)) = (refusal.as_deref(), named) {
                    // The refusal is AppConfig's own fixed sentence for the rule: it carries
                    // nothing of the request — neither the key the caller named nor the uri
                    // that forbids it.
                    assert_eq!(
                        message, NON_HOSTED_KEY_MESSAGE,
                        "case {case:?}: expected {NON_HOSTED_KEY_MESSAGE:?}, got {message:?}"
                    );
                    for withheld in [named, location_uri] {
                        assert!(
                            !message.contains(withheld),
                            "case {case:?}: the sentence withholds {withheld:?}, got {message:?}"
                        );
                    }
                }
            }
        }
    }

    /// RULE: a request that names no customer managed key has no key to call — an absent
    /// member and the blank value a member admits alike.
    #[test]
    fn a_resource_naming_no_key_names_nothing_to_call() {
        for (case, value, expected) in [
            ("an absent member", None, None),
            ("the empty value", Some(""), None),
            ("a value of blanks", Some("   "), None),
            ("a named key", Some(" alias/one "), Some("alias/one")),
        ] {
            let named = named_key(value);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the key lives in the Region its own ARN names, and in the Region the request
    /// was signed for when the identifier carries none. The rows differ along which form
    /// the identifier takes and which Region it carries.
    #[test]
    fn a_key_is_used_in_the_region_its_own_arn_names() {
        let account = ::engine::emulator_account_id();
        let id = "3f2b8c1d-1111-2222-3333-444455556666";
        let rows: Vec<(&str, String, &str)> = vec![
            ("a bare key id", id.to_string(), "eu-west-2"),
            ("an alias name", "alias/one".to_string(), "eu-west-2"),
            (
                "a key ARN of another Region",
                format!("arn:aws:kms:ap-south-1:{account}:key/{id}"),
                "ap-south-1",
            ),
            (
                "an alias ARN of another Region",
                format!("arn:aws:kms:us-east-1:{account}:alias/one"),
                "us-east-1",
            ),
        ];
        for (case, identifier, expected) in rows {
            let region = key_region("eu-west-2", &identifier);
            assert_eq!(
                region, expected,
                "case {case:?}: expected {expected:?}, got {region:?}"
            );
        }
    }

    /// RULE: each call on a resource's key is made under the one encryption-context entry
    /// naming that resource, which is what a key policy conditioned on the context confines
    /// the key to.
    #[test]
    fn each_call_names_the_resource_it_encrypts() {
        let region = "eu-west-2";
        let version = hosted_configuration_version_arn(region, "abcd123", "efgh456", 2);
        let deployment = deployment_arn(region, "abcd123", "ijkl789", 3);
        for (case, context_name, resource_arn) in [
            (
                "a hosted configuration version",
                HOSTED_CONFIGURATION_VERSION_CONTEXT_NAME,
                &version,
            ),
            ("a deployment", DEPLOYMENT_CONTEXT_NAME, &deployment),
        ] {
            let context = encryption_context(context_name, resource_arn);
            let carried = context.get(context_name).map(String::as_str);
            assert_eq!(
                carried,
                Some(resource_arn.as_str()),
                "case {case:?}: expected the context entry {context_name:?} to carry \
                 {resource_arn:?}, got {carried:?}"
            );
            assert_eq!(
                context.len(),
                1,
                "case {case:?}: expected exactly one context entry, got {context:?}"
            );
        }
        assert!(
            version.ends_with(":application/abcd123/configurationprofile/efgh456\
                               /hostedconfigurationversion/2"),
            "case a hosted configuration version: expected the version's own resource \
             portion, got {version:?}"
        );
        assert!(
            deployment.ends_with(":application/abcd123/environment/ijkl789/deployment/3"),
            "case a deployment: expected the deployment's own resource portion, got \
             {deployment:?}"
        );
    }
}
