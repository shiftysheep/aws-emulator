// SPDX-License-Identifier: CC0-1.0

//! Whether AppConfig can REACH the secret a `secretsmanager://` `LocationUri` names, through the
//! configuration profile's own `RetrievalRoleArn`.
//!
//! # The rule
//!
//! The reading [`super`] states for an `s3://` location holds for every store AppConfig reads a
//! configuration out of: `RetrievalRoleArn` is "the ARN of an IAM role with permission to access
//! the configuration at the specified LocationUri"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="RetrievalRoleArn")`),
//! so AppConfig TAKES THAT ROLE ON and reads the configuration through it when the profile is
//! created, which is what settles that the profile is wired up at all. For a secret that read is
//! Secrets Manager's own retrieval of the secret's value, and three things decide whether it is
//! answered:
//!
//! * whether AppConfig can take the role on at all — the trust policy the role carries, read for
//!   the principal AppConfig acts as ([`crate::state::alarm_monitors::SERVICE_PRINCIPAL`], the
//!   same principal its monitoring role is taken on as);
//! * whether the permissions in force on the role carry the read of the secret's value;
//! * whether there is a secret to read at all.
//!
//! The last two are ONE question and it is not this service's to decide: it turns on facts about
//! Secrets Manager's own resource — the documents in force on the role weighed with the secret's
//! own resource-based policy, and whether this Region holds that secret and holds it readable —
//! so the service that HOLDS the secret answers it, through the retrieval it already serves for
//! every other service that exposes a secret to work it runs
//! ([`::service_com_amazonaws_secretsmanager_secretsmanager::state::secret_retrieval::serve_secret_retrieval`]).
//! Nothing of the policy grammar or of the secret store's addressing is read again here.
//!
//! # What grounds a refusal
//!
//! Only what was ANSWERED, exactly as [`super`] grounds its own refusals: an emulator with no
//! Secrets Manager mounted beside AppConfig, an emulator with no IAM mounted, a role this
//! account's IAM holds nothing under and a role carrying a document this account cannot read
//! each establish nothing, so nothing is refused for them — a retrieval role is routinely
//! provisioned out of band. What IS an answer is Secrets Manager reporting that it holds no such
//! secret, or that no policy in force lets that role read it, and IAM reporting that the trust
//! policy of a role it HOLDS withholds the assume.
//!
//! # Locking
//!
//! The trust reading awaits and holds no lock; the retrieval takes the IAM store's lock and the
//! secret store's, one at a time, and holds no other while it does. Both are called with no guard
//! of AppConfig's own store held.

use ::service_com_amazonaws_secretsmanager_secretsmanager::state::secret_retrieval::{
    serve_secret_retrieval, RetrievalPrincipal, RetrievalRefusal,
};

use crate::state::configuration_sources::{source_of, ConfigurationSource};

/// Why the read AppConfig makes at a `secretsmanager://` configuration source refuses a profile
/// that points there, and in which CLASS — the class of the answer AppConfig relayed.
#[derive(Debug, Clone)]
pub enum SecretSourceRefusal {
    /// There is no configuration to read: Secrets Manager holds no such secret, holds one that is
    /// scheduled for deletion (whose "details, including the encrypted secret value, is not
    /// accessible"), or holds no value under the version a deployment named. Reported as the
    /// resource that was not found.
    NotFound(String),
    /// The READ itself was refused — AppConfig could not take the retrieval role on, or no policy
    /// in force on it permits the read — which says nothing about whether the secret is there.
    /// Reported as the failure of that call.
    ReadRefused(String),
}

impl SecretSourceRefusal {
    /// The sentence this refusal states.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(message) | Self::ReadRefused(message) => message,
        }
    }
}

/// What AppConfig states for a configuration it could not resolve at a `secretsmanager://`
/// location: the secret the location names, and that it was not found.
///
/// One sentence for the whole resolution, because one read resolves it: AppConfig reads the
/// secret's value at the version the configuration names, and a Region holding no such secret, a
/// secret holding no such version and a secret whose value is not accessible are all that read
/// answering that there is no such secret value. The location is stated as the request spelled it
/// — the prefix and the name or ARN that follows it — and nothing of the secret's internals.
#[must_use]
pub fn secret_not_found_message(location_uri: &str) -> String {
    format!("Secret {location_uri} not found")
}

/// What AppConfig states for a retrieval role it cannot take on: the role the REQUEST named,
/// which is the one thing the caller has to change.
///
/// The sentence states what failed — AppConfig's own attempt to take the role on — and names the
/// role it tried to take on, taken from the request. The same sentence answers a trust policy
/// that admits another principal and one that admits none: AppConfig cannot take the role on
/// either way, and the caller's fix is the same.
#[must_use]
pub fn cannot_assume_role_message(role_arn: &str) -> String {
    format!("Error trying to assume role {role_arn}")
}

/// The name the SDK layer that relays a call to Secrets Manager reports that service under, as
/// the envelope of a caught service exception states it.
const SECRETS_MANAGER_SDK_NAME: &str = "AWSSecretsManager";

/// The HTTP status Secrets Manager answers a read no policy in force permits with: the status its
/// own `AccessDeniedException` carries.
const SECRETS_MANAGER_REFUSAL_STATUS: u16 = 400;

/// The error code such a refusal is answered under, which is the AWS common `AccessDeniedException`
/// — and also the simple name of the exception class the SDK caught.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// Why the read AppConfig makes at a `secretsmanager://` configuration source, through the
/// retrieval role `retrieval_role_arn`, refuses a profile that points there — and `None` when
/// nothing about that read refuses it, which is every profile that is accepted.
///
/// The whole pre-flight a create (and an update that would leave a different role behind)
/// performs. The service that HOLDS the secret is asked first, because nothing about this source
/// is established at all unless it answers; then the role is taken on, and the permissions in
/// force on it are weighed against the read.
///
/// A location naming no secret is nothing this read is made for, and a profile naming no
/// retrieval role at all is refused for that
/// ([`crate::state::retrieval_role_required_message`]) rather than for what a role it does not
/// have does not carry.
///
/// Call it with NO state guard held: it awaits.
pub async fn profile_secret_refusal<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    region: &str,
    location_uri: &str,
    retrieval_role_arn: Option<&str>,
) -> Option<SecretSourceRefusal> {
    let ConfigurationSource::SecretsManagerSecret(secret_id) = source_of(location_uri) else {
        return None;
    };
    let role_arn = retrieval_role_arn?;
    // WHETHER THERE IS A SECRET VALUE TO READ, put to the service that holds the secret over the
    // in-process callback: an emulator assembled without a Secrets Manager answers nothing about
    // this source, so nothing of it is refused.
    match secret_answer(ctx, region, secret_id).await {
        SecretAnswer::Unanswered => return None,
        SecretAnswer::NoSecretValue => {
            return Some(SecretSourceRefusal::NotFound(secret_not_found_message(
                location_uri,
            )))
        }
        SecretAnswer::Readable => {}
    }
    // A role AppConfig cannot take on makes no call at all, so it is asked before the permissions
    // in force on it: those decide nothing once the trust policy withholds the assume. A role this
    // account's IAM holds nothing under establishes nothing, which is the reading
    // `held_role_is_unassumable` takes of it.
    if ::service_common::iam_role::held_role_is_unassumable(
        ctx,
        region,
        role_arn,
        crate::state::alarm_monitors::SERVICE_PRINCIPAL,
    )
    .await
    {
        return Some(SecretSourceRefusal::ReadRefused(cannot_assume_role_message(
            role_arn,
        )));
    }
    secret_read_refusal(engine, region, location_uri, secret_id, role_arn)
}

/// What the service that HOLDS the secret answered about there being a value to read.
enum SecretAnswer {
    /// It holds the secret and holds it readable.
    Readable,
    /// It answered that there is no secret value to read: it holds no such secret, or holds one
    /// that is scheduled for deletion, whose "details, including the encrypted secret value, is
    /// not accessible".
    NoSecretValue,
    /// NOTHING answered the call, so nothing is established about the secret: the in-process
    /// transport refused the request because this emulator was assembled with no Secrets Manager
    /// beside AppConfig, or the call reached no answer at all. The same reading
    /// [`crate::state::configuration_key`] takes of a call that reaches no key service.
    Unanswered,
}

/// What Secrets Manager answers about the secret `secret_id` names in `region`.
///
/// The read is `DescribeSecret` — "retrieves the details of a secret", which reports whether this
/// Region holds one under that identifier and, for one whose deletion is scheduled, the instant it
/// was scheduled at — made over the in-process callback into this same emulator, as every other
/// cross-service call this crate makes is. Nothing of the secret's VALUE is read: what the
/// pre-flight settles is whether the configuration could be retrieved at all.
async fn secret_answer(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    secret_id: &str,
) -> SecretAnswer {
    let answered = secrets_manager_client(ctx, region)
        .describe_secret()
        .secret_id(secret_id)
        .send()
        .await;
    let error = match answered {
        // "If a secret is scheduled for deletion, then its details, including the encrypted secret
        // value, is not accessible" — and `DeletedDate` is "the date the secret is scheduled to be
        // deleted", which only such a secret carries.
        Ok(details) => {
            return if details.deleted_date().is_some() {
                SecretAnswer::NoSecretValue
            } else {
                SecretAnswer::Readable
            }
        }
        Err(error) => error,
    };
    let Some(refusal) = error.as_service_error() else {
        // No service answered: the in-process transport refused the request, which is what an
        // emulator assembled without a Secrets Manager does.
        ::tracing::debug!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "no Secrets Manager answered the read of a configuration source"
        );
        return SecretAnswer::Unanswered;
    };
    if refusal.is_resource_not_found_exception() {
        return SecretAnswer::NoSecretValue;
    }
    // Any other answer says nothing about whether there is a value to read, so nothing is refused
    // for it.
    SecretAnswer::Unanswered
}

/// A Secrets Manager client over the in-process callback into this same emulator, at the endpoint
/// of the REQUEST's own Region — a secret is identified within one Region, and a configuration
/// profile and the source it points at live at the same endpoint.
///
/// The transport is in-process: there is nothing to retry, time out or watch for a stalled stream,
/// and the call is signed with the emulator's own credentials, exactly as this crate's other
/// cross-service clients are built.
fn secrets_manager_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_secretsmanager::Client {
    let region = region.to_string();
    let config = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.clone(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        )
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .build();
    ::aws_sdk_secretsmanager::Client::from_conf(config)
}

/// Why Secrets Manager would not serve the read of the secret `secret_id` names made under the
/// role `role_arn`, worded as AppConfig reports it — and `None` when it would serve it, or when
/// nothing of the kind was answered.
///
/// The decision is the owning service's ([`serve_secret_retrieval`]); what this adds is AppConfig's
/// own vocabulary for it, which for a secret that is not there names the location the profile
/// points at rather than Secrets Manager's own sentence about a secret id it was asked for.
fn secret_read_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    location_uri: &str,
    secret_id: &str,
    role_arn: &str,
) -> Option<SecretSourceRefusal> {
    // Every call AppConfig makes under the retrieval role is made as a session of it, so the
    // principal a refusal names is that session ([`super`]'s own shaping of it).
    let session_arn = super::retrieval_session_arn(role_arn);
    match serve_secret_retrieval(
        engine,
        region,
        secret_id,
        Some(RetrievalPrincipal {
            role_arn,
            session_arn: Some(&session_arn),
        }),
    ) {
        Ok(()) => None,
        Err(RetrievalRefusal::NotFound { .. }) => Some(SecretSourceRefusal::NotFound(
            secret_not_found_message(location_uri),
        )),
        // A call the owning service REFUSED is reported as a relayed refusal: that service's own
        // sentence — the principal, the action it withheld and the secret it withheld it on —
        // inside the envelope the SDK layer states around a caught service exception, which is
        // this tree's one rendering of it
        // ([`::service_common::relayed_refusal::caught_exception_message`]) and the same one this
        // service's other relayed source read states (`super`'s `s3_call_access_denied`). AppConfig
        // words no opening of its own and the answer names no exception class, so the sentence is
        // the called service's followed by the clause naming the call. Secrets Manager answers a
        // read no policy in force permits `400 AccessDeniedException`, and a refusal of the
        // caller's own input is not retried.
        Err(RetrievalRefusal::NotAuthorized { message, .. }) => {
            Some(SecretSourceRefusal::ReadRefused(
                ::service_common::relayed_refusal::caught_exception_message(
                    "",
                    "",
                    &message,
                    ::service_common::relayed_refusal::CaughtCall {
                        service: SECRETS_MANAGER_SDK_NAME,
                        status: SECRETS_MANAGER_REFUSAL_STATUS,
                        code: ACCESS_DENIED_CODE,
                        request_id: &::service_common::query_error_envelope::new_request_id(),
                    },
                ),
            ))
        }
    }
}

/// Why a deployment of the configuration version `configuration_version` of the profile at
/// `location_uri` is refused by the read AppConfig makes at a `secretsmanager://` source before it
/// records one — and `None` when nothing about that read refuses it.
///
/// A deployment of a secret-backed profile names the secret's own version — "for all other
/// configurations, you must specify the version number"
/// (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`), and
/// the version number of a secret is its `VersionId` — so the read is made AT that version, and a
/// version the secret never minted is one the read answers with no secret value, exactly as a
/// Region holding no such secret is.
///
/// Confined to what the secret store ANSWERS: an emulator with no Secrets Manager mounted, and a
/// Region holding no such secret at all, establish nothing here — the create is what resolves the
/// secret itself, and a reader of the configuration reports what it could not retrieve.
pub fn deployed_version_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    location_uri: &str,
    configuration_version: &str,
) -> Option<SecretSourceRefusal> {
    use ::service_com_amazonaws_secretsmanager_secretsmanager::state as secret_store;

    let ConfigurationSource::SecretsManagerSecret(secret_id) = source_of(location_uri) else {
        return None;
    };
    // The existence of the version, and nothing else: no value is read out of the secret store to
    // decide a refusal.
    let state = secret_store::service_state(engine)?;
    let store = state.lock();
    let view = store.view(region, secret_id)?;
    view.content
        .version(configuration_version)
        .is_none()
        .then(|| SecretSourceRefusal::NotFound(secret_not_found_message(location_uri)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: what AppConfig states for a configuration it could not resolve at a
    /// `secretsmanager://` location names the location the REQUEST spelled, whichever of the
    /// spellings Secrets Manager resolves a secret by it carries.
    ///
    /// The rows differ along the shape of what the location names: a plain secret name, a
    /// hierarchical one, and the secret's full ARN.
    #[test]
    fn an_unresolved_secret_is_named_by_the_location_the_request_spelled() {
        let rows: &[(&str, &str)] = &[
            ("a plain secret name", "secretsmanager://fleet-config"),
            ("a hierarchical secret name", "secretsmanager://fleet/eu/limits"),
            (
                "the secret's own ARN",
                "secretsmanager://arn:aws:secretsmanager:eu-west-2:123456789012:secret:fleet-AbCdEf",
            ),
        ];
        for (case, location_uri) in rows {
            let actual = secret_not_found_message(location_uri);
            let expected = format!("Secret {location_uri} not found");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each refusal states its own sentence and carries the class of the answer AppConfig
    /// relayed, so a caller is told the secret is not there only where the store said so.
    #[test]
    fn each_refusal_carries_its_own_sentence() {
        let role = "arn:aws:iam::000000000000:role/retrieval";
        let rows: &[(&str, SecretSourceRefusal, String)] = &[
            (
                "a secret the store holds nothing for",
                SecretSourceRefusal::NotFound(secret_not_found_message(
                    "secretsmanager://fleet-config",
                )),
                "Secret secretsmanager://fleet-config not found".to_string(),
            ),
            (
                "a role AppConfig cannot take on",
                SecretSourceRefusal::ReadRefused(cannot_assume_role_message(role)),
                format!("Error trying to assume role {role}"),
            ),
        ];
        for (case, refusal, expected) in rows {
            let actual = refusal.message();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
