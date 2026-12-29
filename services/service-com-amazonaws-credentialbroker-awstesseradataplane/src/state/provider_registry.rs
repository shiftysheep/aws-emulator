// SPDX-License-Identifier: CC0-1.0

//! What a `credentialProviderArn` resolves to, and where the API key a provider holds is
//! read from.
//!
//! This data plane models NO operation that creates a credential provider: a provider is
//! created on the CONTROL plane (`CreateCredentialProvider`), and the data plane is
//! documented to obtain the key or the token of "the credential provider" an ARN the control
//! plane handed back names. So the ARN is resolved against the component that OWNS the
//! provider — the control plane's store in this same engine — rather than against a registry
//! of this crate's own: a provider that plane created resolves here at the moment it reports
//! `READY`, and one it has deleted stops resolving at the moment it is gone.
//!
//! Two things are read off that record, and nothing is recomputed here:
//!
//! * what the provider IS — an OAuth provider vending tokens for the grants its
//!   configuration allows and the session-binding URLs it accepts, or an API key provider —
//!   so a grant the provider does not allow is refused against the provider's OWN list;
//! * WHERE its API key lives: a provider's configuration records the Secrets Manager secret
//!   holding the key and, for a secret the caller owns, the JSON key the value sits under —
//!   "the broker reads the key from the AWS Secrets Manager secret the provider was
//!   configured with and returns it". The key itself is read from the service that holds it
//!   ([`api_key_held_in`], `GetSecretValue` over the in-process callback into this same
//!   emulator), so what `GetApiKey` answers is the value that secret really holds at this
//!   instant.

use std::time::SystemTime;

use ::service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane as control_plane;

use super::{ApiKeySecret, CredentialProvider, ProviderKind, DEFAULT_TOKEN_LIFETIME};

/// The ARN namespace of the service holding the secret a provider's key lives in — the
/// vendor field of the `SecretArn` a provider's configuration records
/// (`arn:…:secretsmanager:…:secret:…`).
const SECRETS_MANAGER_VENDOR: &str = "secretsmanager";

/// The provider `credential_provider_arn` names, as this plane serves it: the record the
/// control plane holds for that ARN, projected onto what an operation of this plane reads.
///
/// `None` is the modelled `ResourceNotFoundException`: the control plane holds no provider
/// under that ARN, or holds one that is not `READY` — "the provider must be an API key
/// provider and must be READY", and the modelled 404 covers "a resource that was deleted, or
/// that is still being created".
///
/// Everything the clock owes the control plane's store by `now` is materialised first, as
/// every operation of that plane does before it reads: the `READY` a create is owed and the
/// removal an accepted delete is owed are due at those instants whether or not anybody calls,
/// so what resolves here is what `GetCredentialProvider` would report at this same instant.
pub fn resolved_provider<Eng: Send + Sync + 'static>(
    engine: &Eng,
    credential_provider_arn: &str,
    now: SystemTime,
) -> Option<CredentialProvider> {
    let owner = control_plane::state::service_state(engine)?;
    let mut owner = owner.lock();
    owner.settle(now);
    let (pool_id, provider_id) =
        control_plane::state::provider_ref_from_identifier(credential_provider_arn)?;
    let provider = owner.pool(&pool_id?)?.providers.get(&provider_id)?;
    // The ARN has to be the provider's OWN: an otherwise well-formed ARN of another account
    // or another Region names no provider this emulator holds, whatever ids it ends in.
    if provider.arn != credential_provider_arn {
        return None;
    }
    if provider.status != control_plane::state::STATUS_READY {
        return None;
    }
    Some(projected(provider))
}

/// One control-plane provider record as this plane reads it.
///
/// A provider is resolved whatever its configuration holds: an `API_KEY` provider whose
/// configuration names no secret resolves and holds no key, so the call that wanted the key
/// is refused as the KEY being absent rather than as the provider being absent — the provider
/// is there, and the plane that owns it reports it `READY`.
fn projected(provider: &control_plane::state::Provider) -> CredentialProvider {
    use control_plane::ops::types::CredentialProviderConfigurationOutput as Configuration;

    match &provider.provider_configuration {
        Configuration::apiKeyConfiguration(api_key) => {
            let held = api_key.api_key_secret_output.as_ref();
            CredentialProvider {
                arn: provider.arn.clone(),
                kind: ProviderKind::ApiKey,
                // A key is not a token: an API key provider allows no OAuth grant, which is
                // what makes `GetOAuthToken` on one the refusal its grant list states.
                allowed_grant_types: std::collections::BTreeSet::new(),
                api_key: held.map(|held| ApiKeySecret {
                    secret_arn: held.api_key_secret_arn.clone(),
                    json_key: held.api_key_secret_json_key.clone(),
                }),
                // A key is vended to nobody's OAuth client: an API key provider has none.
                client_id: None,
                issuer: None,
                token_lifetime: DEFAULT_TOKEN_LIFETIME,
                allowed_session_binding_urls: Vec::new(),
            }
        }
        Configuration::oauthConfiguration(oauth) => CredentialProvider {
            arn: provider.arn.clone(),
            kind: ProviderKind::OAuth2,
            // "The grant type you name must be one the provider allows": the list is the
            // provider's own `allowedGrantTypes`, as its create or update stored it.
            allowed_grant_types: oauth.allowed_grant_types.iter().cloned().collect(),
            api_key: None,
            // The client the provider authenticates as, read off its own vendor configuration
            // by the plane that stored it.
            client_id: control_plane::state::provider_configuration::client_id_of(
                &provider.provider_configuration,
            )
            .map(str::to_string),
            // The authorization server the broker obtains this provider's tokens from, as the
            // plane that created the provider derived it from the vendor configuration.
            issuer: provider.authorization_server_issuer.clone(),
            token_lifetime: DEFAULT_TOKEN_LIFETIME,
            // "`sessionBindingUrl` must match one of the session-binding URLs allowed on the
            // provider." A provider stored with none constrains nothing, which is the one
            // reading an OAuth provider that allows no consent grant admits.
            allowed_session_binding_urls: oauth
                .allowed_session_binding_urls
                .clone()
                .unwrap_or_default(),
        },
    }
}

/// Why the API key a provider holds cannot be answered. Neither is a fact about the REQUEST:
/// the provider the request named was resolved before any of this is reached, so what is left
/// is the secret reference that provider was configured with, or the service holding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiKeyUnreadable {
    /// The reference leads to no readable key: the service holding the secret ANSWERED that it
    /// holds no such secret or would not read this one out, the value it holds carries no
    /// string at all or is no JSON document, or that document states nothing under the JSON
    /// key the reference names. `stated` is which of those it is, in one phrase, for the
    /// caller; `trace` is what came back, for the log alone.
    InvalidReference { stated: String, trace: String },
    /// The service holding the secret did not answer at all, so nothing is known about the
    /// secret and the failure is this emulator's own. `trace` is for the log, never the caller.
    Unavailable { trace: String },
}

impl ApiKeyUnreadable {
    /// The reference leads to no readable key, stating `stated` to the caller and `trace` to
    /// the log alone.
    fn invalid_reference(stated: &str, trace: String) -> Self {
        Self::InvalidReference {
            stated: stated.to_string(),
            trace,
        }
    }
}

/// The condition a reference naming a secret the holding service reports none of is stated as.
const SECRET_ABSENT: &str = "AWS Secrets Manager holds no such secret in this account and Region";

/// The condition a secret the holding service would not read out is stated as.
const SECRET_UNREADABLE: &str = "the secret could not be read";

/// The condition a secret whose value carries no string at all is stated as — a secret holding
/// only binary content carries no document for a key to sit in.
const NO_STRING_VALUE: &str = "the secret holds no string value";

/// The condition a secret whose value is no JSON document is stated as.
const VALUE_NOT_JSON: &str = "the secret's value is not valid JSON";

/// The condition a document stating nothing under the reference's own JSON key is stated as,
/// which names that key.
fn no_value_under(json_key: &str) -> String {
    format!("the secret's value states no value under the JSON key {json_key}")
}

/// The API key held in `secret`, read from the service that holds it.
///
/// `request_region` addresses that service when the secret's own ARN names no Region; the
/// ARN's Region is preferred, because that is the Region holding the secret.
///
/// Call it with NO state guard held: it awaits.
pub async fn api_key_held_in(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    secret: &ApiKeySecret,
) -> Result<String, ApiKeyUnreadable> {
    let region = holding_region(&secret.secret_arn, request_region);
    let answer = secrets_manager_client(ctx.callback(), region)
        .get_secret_value()
        .secret_id(&secret.secret_arn)
        .send()
        .await
        .map_err(|error| {
            // A SERVICE error is that service's answer ABOUT this secret — it holds no such
            // secret, or will not read this one out — so what cannot be resolved is the
            // reference. A failure carrying no service error is no answer at all, so nothing
            // is known about the secret.
            let trace = ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string();
            match error.as_service_error() {
                Some(failure) if failure.is_resource_not_found_exception() => {
                    ApiKeyUnreadable::invalid_reference(SECRET_ABSENT, trace)
                }
                Some(_) => ApiKeyUnreadable::invalid_reference(SECRET_UNREADABLE, trace),
                None => ApiKeyUnreadable::Unavailable { trace },
            }
        })?;
    let Some(held) = answer.secret_string() else {
        return Err(ApiKeyUnreadable::invalid_reference(
            NO_STRING_VALUE,
            "GetSecretValue answered with no secret string".to_string(),
        ));
    };
    api_key_in_document(held, secret.effective_json_key())
}

/// The Region the service holding `secret_arn` is addressed in: the one the secret's own ARN
/// names, because that is the Region holding it, else the Region the request was signed for.
///
/// A Region read for this is not just data — it ends up in the authority of the endpoint the
/// in-process call is addressed to — so an ARN field outside the Region grammar names no
/// Region at all ([`::service_common::arn::region_of`]).
fn holding_region<'value>(secret_arn: &'value str, request_region: &'value str) -> &'value str {
    ::service_common::arn::region_of(secret_arn, SECRETS_MANAGER_VENDOR).unwrap_or(request_region)
}

/// The API key a secret's value carries: a secret's value is a JSON document, and the key
/// sits in it under the JSON key the provider's configuration records.
///
/// A value that is no such document, or a document stating no such key, carries no API key:
/// `apiKey` is `@required`, so there is nothing to answer rather than a key to invent.
fn api_key_in_document(value: &str, json_key: &str) -> Result<String, ApiKeyUnreadable> {
    let document: ::serde_json::Value = ::serde_json::from_str(value).map_err(|defect| {
        ApiKeyUnreadable::invalid_reference(
            VALUE_NOT_JSON,
            format!("the secret holding the API key is not a JSON document: {defect}"),
        )
    })?;
    match document.get(json_key) {
        Some(::serde_json::Value::String(text)) if !text.is_empty() => Ok(text.clone()),
        _ => Err(ApiKeyUnreadable::invalid_reference(
            &no_value_under(json_key),
            format!("the secret holding the API key states no value under its JSON key {json_key}"),
        )),
    }
}

/// A Secrets Manager client over the in-process callback into this same emulator.
///
/// The ONE such client of this crate. The callback is the framework's seam for calling
/// another emulated service: it routes in process, so no socket is opened and no real
/// account is reached, and only secrets this process holds resolve. The configuration is the
/// one every callback client of this workspace uses — nothing to retry, time out or watch
/// for a stalled stream, because the transport is in process, and the identity is handed
/// over directly.
fn secrets_manager_client(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_secretsmanager::Client {
    let config = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_secretsmanager::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the key is the value the secret's document states under the provider's own JSON
    /// key, and a document stating none carries no key.
    #[test]
    fn the_key_is_what_the_secrets_document_states_under_its_json_key() {
        let managed = ApiKeySecret {
            secret_arn: "arn:aws:secretsmanager:us-east-1:000000000000:secret:managed-AbCdEf"
                .to_string(),
            json_key: None,
        };
        let external = ApiKeySecret {
            secret_arn: "arn:aws:secretsmanager:eu-west-1:000000000000:secret:partner-AbCdEf"
                .to_string(),
            json_key: Some("partnerKey".to_string()),
        };
        assert_eq!(
            managed.effective_json_key(),
            control_plane::state::managed_secrets::MANAGED_API_KEY_JSON_KEY,
            "case \"a secret the service manages\": expected the layout that service writes, \
             got {:?}",
            managed.effective_json_key()
        );
        assert_eq!(
            external.effective_json_key(),
            "partnerKey",
            "case \"a secret the caller references\": expected the caller's own JSON key, got \
             {:?}",
            external.effective_json_key()
        );

        // An `Err` row carries the condition the caller is told, which is what makes the
        // refusal the modelled invalid-reference one rather than a failure of this service.
        let cases: Vec<(&str, &str, &str, Result<&str, String>)> = vec![
            (
                "the layout a managed secret is written with",
                r#"{"apiKey":"sk-live-0001"}"#,
                managed.effective_json_key(),
                Ok("sk-live-0001"),
            ),
            (
                "the caller's own key beside other members",
                r#"{"other":"x","partnerKey":"pk-0002"}"#,
                external.effective_json_key(),
                Ok("pk-0002"),
            ),
            (
                "a key of non-ASCII text",
                r#"{"partnerKey":"clé-d'accès-日本語"}"#,
                external.effective_json_key(),
                Ok("clé-d'accès-日本語"),
            ),
            (
                "a document stating no such key",
                r#"{"somethingElse":"x"}"#,
                managed.effective_json_key(),
                Err(no_value_under(managed.effective_json_key())),
            ),
            (
                "an empty value under the key",
                r#"{"apiKey":""}"#,
                managed.effective_json_key(),
                Err(no_value_under(managed.effective_json_key())),
            ),
            (
                "a value under the key that is no string",
                r#"{"partnerKey":{"nested":"x"}}"#,
                external.effective_json_key(),
                Err(no_value_under(external.effective_json_key())),
            ),
            (
                "a value that is no JSON document",
                "not-json",
                managed.effective_json_key(),
                Err(VALUE_NOT_JSON.to_string()),
            ),
            (
                "a JSON value that is not an object",
                "[1,2,3]",
                managed.effective_json_key(),
                Err(no_value_under(managed.effective_json_key())),
            ),
        ];

        for (case, value, json_key, expected) in cases {
            let read = api_key_in_document(value, json_key);
            match expected {
                Ok(key) => assert_eq!(
                    read.as_deref().ok(),
                    Some(key),
                    "case {case:?}: expected {key:?}, got {read:?}"
                ),
                Err(stated) => {
                    let Err(ApiKeyUnreadable::InvalidReference { stated: told, .. }) = &read else {
                        panic!("case {case:?}: expected an invalid reference, got {read:?}");
                    };
                    assert_eq!(
                        told, &stated,
                        "case {case:?}: expected the caller to be told {stated:?}, got {told:?}"
                    );
                }
            }
        }
    }

    /// RULE: the service holding a provider's secret is addressed in the Region that
    /// secret's own ARN names, and in the request's Region when the ARN names none.
    #[test]
    fn the_secrets_own_region_is_where_it_is_read_from() {
        for (case, secret_arn, expected) in [
            (
                "an ARN naming its Region",
                "arn:aws:secretsmanager:eu-west-1:000000000000:secret:partner-AbCdEf",
                "eu-west-1",
            ),
            (
                "an ARN of another partition",
                "arn:aws-us-gov:secretsmanager:us-gov-west-1:000000000000:secret:partner-AbCdEf",
                "us-gov-west-1",
            ),
            (
                "an ARN whose Region field is empty",
                "arn:aws:secretsmanager::000000000000:secret:partner-AbCdEf",
                "us-east-1",
            ),
            (
                "an ARN of another vendor",
                "arn:aws:kms:eu-west-1:000000000000:key/abcd",
                "us-east-1",
            ),
            (
                "a value that is no ARN at all",
                "partner-secret",
                "us-east-1",
            ),
        ] {
            let read = holding_region(secret_arn, "us-east-1");
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
