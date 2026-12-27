// SPDX-License-Identifier: CC0-1.0

//! Where a credential provider's secret material lives: the Secrets Manager
//! secrets this service puts a supplied value into, and the secrets a caller owns
//! that it resolves a reference against.
//!
//! No secret VALUE is ever held in this service's own store. A provider's
//! configuration records a `MANAGED` or an `EXTERNAL` secret:
//!
//! * `MANAGED` — the caller gave the value, and "the service stores it in an AWS
//!   Secrets Manager secret that the service owns", so the create itself puts the
//!   value into a secret named after the provider ([`managed_secret_name`]), as the
//!   JSON document a secret's value is, and records the ARN Secrets Manager
//!   answered with. A client that reads the provider and then reads that secret
//!   finds the material there;
//! * `EXTERNAL` — the caller named a secret of their own, so the create READS it
//!   and records the ARN Secrets Manager answered with, together with the `jsonKey`
//!   the value is read out of. Nothing is written into it: the secret is the
//!   caller's. The read is `GetSecretValue`, which decrypts, because material the
//!   provider cannot read is of no use to it.
//!
//! What this service created it also disposes of: deleting a provider deletes the
//! `MANAGED` secrets of that provider ([`delete_managed_secret`], over the ARNs
//! [`managed_secret_arns`] reads out of the provider's stored configuration), while
//! an `EXTERNAL` secret is left exactly as it stands, because it was never this
//! service's.
//!
//! Secrets Manager is reached the way an emulated service reaches another — through
//! the in-process callback ([`smithy_server_runtime::OperationContext::callback`]) —
//! so this crate names no other service crate. A secret this service OWNS is written
//! as this service's own principal ([`super::service_principal_call`]), since its name
//! is in the namespace Secrets Manager reserves for such a secret; a secret the caller
//! owns is read as the emulator's own identity.

/// The prefix of every secret this service creates for a provider: its own
/// namespace, so a secret it owns is recognisable among the account's secrets.
///
/// It is this service's own id (its `arnNamespace`, [`super::ARN_SERVICE`]), which is
/// the id such a secret reports as the service that owns it and the first label of
/// the principal the write is made as
/// ([`super::service_principal_call::SERVICE_PRINCIPAL`]).
pub const MANAGED_SECRET_PREFIX: &str = super::ARN_SERVICE;

/// The character AWS joins a service's id to the rest of a secret that service owns
/// (`rds!db-…`, `events!connection/…`).
///
/// `SecretArn`'s own pattern admits it in a secret's name
/// (`^arn:…:secret:[a-zA-Z0-9-_/+=.@!]+$`, `smithy_query(query="shape",
/// shape="SecretArn")`) for exactly that reason, while no name a caller chooses for
/// itself may carry it: the separator is what tells a secret of this service's own
/// namespace from a path segment inside it, so a client that reads the name back
/// recovers the namespace from it.
const MANAGED_SECRET_NAMESPACE_SEPARATOR: char = '!';

/// The purpose segment of the secret holding an API key provider's key.
pub const MANAGED_SECRET_API_KEY: &str = "apikey";

/// The purpose segment of the secret holding an OAuth provider's client secret.
pub const MANAGED_SECRET_CLIENT_SECRET: &str = "clientsecret";

/// The purpose segment of the secret holding the client secret an on-behalf-of
/// token exchange authenticates its own requests with, which is a different client
/// from the provider's own.
pub const MANAGED_SECRET_EXCHANGE_CLIENT_SECRET: &str = "exchangeclientsecret";

/// The JSON key a managed secret holds an API key under.
pub const MANAGED_API_KEY_JSON_KEY: &str = "apiKey";

/// The JSON key a managed secret holds a client secret under.
pub const MANAGED_CLIENT_SECRET_JSON_KEY: &str = "clientSecret";

/// `SecretSource`/`ClientSecretSource` for a secret the service created and owns.
pub const SECRET_SOURCE_MANAGED: &str = "MANAGED";

/// `SecretSource`/`ClientSecretSource` for a secret the caller owns.
pub const SECRET_SOURCE_EXTERNAL: &str = "EXTERNAL";

/// The largest secret value AWS Secrets Manager stores, as its own model declares it
/// (`SecretStringType`, `@length` max 65536). The material a provider supplies goes
/// into a secret as one member of a JSON document, so the DOCUMENT is what has to fit
/// inside this bound, not the material alone.
pub const SECRET_VALUE_MAX: usize = 65536;

/// Why the secret material a create named cannot be put where it belongs, or read
/// from where the caller keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretProblem {
    /// Secrets Manager holds no secret the caller's reference names.
    Absent { secret_id: String },
    /// The secret exists but will not decrypt, so its value cannot be read.
    Undecryptable { secret_id: String },
    /// The document holding the caller's material is larger than a secret value may
    /// be, so Secrets Manager has nowhere to put it.
    TooLarge,
    /// Secrets Manager did not answer. `detail` is for the trace, never the caller.
    Unavailable { detail: String },
}

/// The name of the secret this service creates for one provider's material: this
/// service's own namespace, then the path of the resource the secret belongs to — the
/// pool holding the provider, what the secret holds, and the provider's name. A
/// function of the RESOURCE alone, so the name a client derives from the pool id, the
/// purpose and the provider's name is the name the secret really carries, and the only
/// per-secret token in it is the one Secrets Manager appends itself.
///
/// Nothing of this service's own is appended after the provider's name: a provider's
/// name is unique within its pool for as long as the provider lives, so the path
/// already names one provider's secret, and a second secret standing under the same
/// name is this provider's own.
///
/// Every character of it is one Secrets Manager admits in a secret name (ASCII
/// letters, digits and `/_+=.@-!`): a `ProviderName` is `^[a-zA-Z0-9_.-]{1,128}$`
/// (`smithy_query(query="shape", shape="ProviderName")`) and a pool id is
/// `^[a-z0-9]{1,64}$`, so the whole name stays well inside `CreateSecret`'s own
/// 1..512 length.
pub fn managed_secret_name(pool_id: &str, provider_name: &str, purpose: &str) -> String {
    format!(
        "{MANAGED_SECRET_PREFIX}{MANAGED_SECRET_NAMESPACE_SEPARATOR}{pool_id}/{purpose}/\
         {provider_name}"
    )
}

/// The value a managed secret is stored with: the JSON document carrying the
/// caller's material under `json_key`.
///
/// A secret's value is a JSON document, so the material sits in it under a key.
/// That key is the layout of a secret this SERVICE manages rather than a reference
/// the caller supplied, which is why a `MANAGED` secret reports no `jsonKey`.
fn managed_secret_value(json_key: &str, material: &str) -> String {
    ::serde_json::json!({ json_key: material }).to_string()
}

/// Put `material` into the secret named `name` and report that secret's ARN.
///
/// A secret already standing under that name is this provider's own — the name is
/// derived from the provider — so the value goes into it as a new version rather
/// than being refused.
///
/// The write is made as this service's OWN principal
/// ([`super::service_principal_call`]), on behalf of the pool `pool_arn` names: the
/// name is in the namespace Secrets Manager reserves for this service's own managed
/// secrets, which only this service may write in. A call that cannot be made that way
/// falls back to this emulator's own identity, which is the narrower of the two.
///
/// Call it with NO state guard held: it awaits.
pub async fn store_managed_secret(
    engine: &(dyn ::std::any::Any + Send + Sync),
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool_arn: &str,
    name: &str,
    json_key: &str,
    material: &str,
) -> Result<String, SecretProblem> {
    let own_call = super::service_principal_call::ServicePrincipalCall::begin(engine, ctx, pool_arn);
    let client = secrets_manager_client_signed_by(
        ctx,
        region,
        own_call
            .as_ref()
            .map(super::service_principal_call::ServicePrincipalCall::credentials),
    );
    let value = managed_secret_value(json_key, material);
    // A document larger than a secret value may be has nowhere to go: asking Secrets
    // Manager to store it would be refused at ITS boundary, which is a fact about the
    // caller's value rather than about this service, so it is answered as the refusal
    // it is instead of as a failure of the call.
    if value.chars().count() > SECRET_VALUE_MAX {
        return Err(SecretProblem::TooLarge);
    }
    let created = client.create_secret().name(name).secret_string(&value).send().await;
    match created {
        Ok(answer) => reported_arn(answer.arn, "CreateSecret"),
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|failure| failure.is_resource_exists_exception()) =>
        {
            put_managed_secret_value(&client, name, &value).await
        }
        // The one state of a secret of this service's OWN that `CreateSecret` will not
        // take the name back in: the pending deletion left behind by the provider the
        // name was derived from. The name belongs to the RESOURCE rather than to that
        // secret ([`managed_secret_name`]), so a resource of that name existing again is
        // that secret existing again — its owner cancels the deletion it scheduled and
        // the material goes into it. Whether that IS the state is read from the secret
        // itself rather than assumed from the refusal, since Secrets Manager answers the
        // same refusal for conditions of its own; every other one is reported as the
        // failure it is.
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|failure| failure.is_invalid_request_exception())
                && deletion_pending(&client, name).await =>
        {
            client
                .restore_secret()
                .secret_id(name)
                .send()
                .await
                .map_err(|error| unavailable(&error))?;
            put_managed_secret_value(&client, name, &value).await
        }
        Err(error) => Err(unavailable(&error)),
    }
}

/// Whether Secrets Manager holds a secret named `name` whose deletion is already
/// scheduled: `DescribeSecret` reports `DeletedDate`, "the date the secret was deleted"
/// — stamped only while a deletion is pending — so a secret carrying it is one whose
/// name is taken by nothing but that pending deletion.
///
/// Answered `false` for a secret this service cannot describe at all, so a name it
/// cannot account for is never taken over.
async fn deletion_pending(client: &::aws_sdk_secretsmanager::Client, name: &str) -> bool {
    client
        .describe_secret()
        .secret_id(name)
        .send()
        .await
        .is_ok_and(|described| described.deleted_date.is_some())
}

/// Put `value` into the secret named `name` as a new version, reporting that secret's
/// ARN: the write that takes over a secret of this service's own that already stands
/// under the name the provider derives.
async fn put_managed_secret_value(
    client: &::aws_sdk_secretsmanager::Client,
    name: &str,
    value: &str,
) -> Result<String, SecretProblem> {
    let put = client
        .put_secret_value()
        .secret_id(name)
        .secret_string(value)
        .send()
        .await
        .map_err(|error| unavailable(&error))?;
    reported_arn(put.arn, "PutSecretValue")
}

/// Delete the secret `secret_arn` names, which is one this service created for a
/// provider and owns.
///
/// Made as this service's OWN principal, for the same reason the write is: the
/// secret stands in the namespace Secrets Manager reserves for this service, and
/// only its owner may change what becomes of it.
///
/// A secret Secrets Manager no longer holds is already gone, so that answer is a
/// success here: there is nothing left to delete, which is what lets a repeated
/// delete of the provider be served the same way as the first.
///
/// Call it with NO state guard held: it awaits.
pub async fn delete_managed_secret(
    engine: &(dyn ::std::any::Any + Send + Sync),
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool_arn: &str,
    secret_arn: &str,
) -> Result<(), SecretProblem> {
    let own_call = super::service_principal_call::ServicePrincipalCall::begin(engine, ctx, pool_arn);
    let client = secrets_manager_client_signed_by(
        ctx,
        region,
        own_call
            .as_ref()
            .map(super::service_principal_call::ServicePrincipalCall::credentials),
    );
    // No recovery window is stated and the deletion is not forced: the secret is
    // deleted the way `secretsmanager:DeleteSecret` deletes one, so Secrets
    // Manager's own recovery window applies to it as it does to any other secret.
    match client.delete_secret().secret_id(secret_arn).send().await {
        Ok(_) => Ok(()),
        Err(error)
            if error.as_service_error().is_some_and(
                ::aws_sdk_secretsmanager::operation::delete_secret::DeleteSecretError::is_resource_not_found_exception,
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(unavailable(&error)),
    }
}

/// The ARNs of the secrets THIS SERVICE created for a provider, read out of the
/// configuration the provider is stored with: every secret whose source is
/// [`SECRET_SOURCE_MANAGED`], and no secret the caller owns.
///
/// The configuration records, per secret, both the ARN of the secret holding the
/// material and whether this service or the caller owns it, so which secrets are
/// this service's to dispose of is answered from the provider's own record rather
/// than from the request that is disposing of it.
pub fn managed_secret_arns(
    configuration: &crate::ops::types::CredentialProviderConfigurationOutput,
) -> Vec<String> {
    use crate::ops::types::CredentialProviderConfigurationOutput as Configuration;

    let mut arns: Vec<String> = Vec::new();
    match configuration {
        Configuration::apiKeyConfiguration(api_key) => {
            if let Some(secret) = api_key.api_key_secret_output.as_ref() {
                if secret.api_key_secret_source == SECRET_SOURCE_MANAGED {
                    arns.push(secret.api_key_secret_arn.clone());
                }
            }
        }
        Configuration::oauthConfiguration(oauth) => {
            let Some(vendor) = oauth.vendor_configuration_output.as_ref() else {
                return arns;
            };
            let (client, exchange) = vendor_secret_holders(vendor);
            // The provider's own client secret, and the one the on-behalf-of
            // exchange authenticates its own requests with: a different client of
            // the same provider, held in a secret of its own.
            arns.extend(client.and_then(managed_client_secret_arn).map(str::to_string));
            arns.extend(
                exchange
                    .and_then(exchange_client_authentication)
                    .and_then(managed_client_secret_arn)
                    .map(str::to_string),
            );
        }
    }
    arns
}

/// The client a provider authenticates to its vendor's authorization server AS, as that
/// vendor's own configuration records it: every vendor models one
/// `clientAuthenticationConfiguration`, and that is where the provider's `clientId` is.
///
/// Read out of the stored configuration, so whatever names the provider's client — this
/// service's own reads, or the data plane obtaining a token from it — names the one the
/// create or the update stored.
pub fn vendor_client_authentication(
    vendor: &crate::ops::types::OAuthVendorConfigurationOutput,
) -> Option<&crate::ops::types::ClientAuthenticationConfigurationOutput> {
    vendor_secret_holders(vendor).0
}

/// Where one OAuth vendor's configuration keeps its client secrets: the client the
/// provider authenticates as, and the on-behalf-of exchange, which a vendor has
/// only when its own configuration models one.
fn vendor_secret_holders(
    vendor: &crate::ops::types::OAuthVendorConfigurationOutput,
) -> (
    Option<&crate::ops::types::ClientAuthenticationConfigurationOutput>,
    Option<&crate::ops::types::OnBehalfOfTokenExchangeConfigurationOutput>,
) {
    use crate::ops::types::OAuthVendorConfigurationOutput as Vendor;

    match vendor {
        Vendor::githubConfiguration(vendor) => {
            (vendor.client_authentication_configuration.as_ref(), None)
        }
        Vendor::googleConfiguration(vendor) => {
            (vendor.client_authentication_configuration.as_ref(), None)
        }
        Vendor::atlassianConfiguration(vendor) => {
            (vendor.client_authentication_configuration.as_ref(), None)
        }
        Vendor::slackConfiguration(vendor) => {
            (vendor.client_authentication_configuration.as_ref(), None)
        }
        Vendor::linkedinConfiguration(vendor) => {
            (vendor.client_authentication_configuration.as_ref(), None)
        }
        Vendor::cognitoConfiguration(vendor) => (
            vendor.client_authentication_configuration.as_ref(),
            vendor.on_behalf_of_token_exchange_configuration.as_ref(),
        ),
        Vendor::microsoftConfiguration(vendor) => (
            vendor.client_authentication_configuration.as_ref(),
            vendor.on_behalf_of_token_exchange_configuration.as_ref(),
        ),
        Vendor::oktaConfiguration(vendor) => (
            vendor.client_authentication_configuration.as_ref(),
            vendor.on_behalf_of_token_exchange_configuration.as_ref(),
        ),
        Vendor::salesforceConfiguration(vendor) => (
            vendor.client_authentication_configuration.as_ref(),
            vendor.on_behalf_of_token_exchange_configuration.as_ref(),
        ),
        Vendor::customConfiguration(vendor) => (
            vendor.client_authentication_configuration.as_ref(),
            vendor.on_behalf_of_token_exchange_configuration.as_ref(),
        ),
    }
}

/// The client an on-behalf-of exchange authenticates its own requests as, when it
/// sends client credentials at all: an exchange configured to send none holds no
/// secret.
fn exchange_client_authentication(
    exchange: &crate::ops::types::OnBehalfOfTokenExchangeConfigurationOutput,
) -> Option<&crate::ops::types::ClientAuthenticationConfigurationOutput> {
    use crate::ops::types::TokenExchangeRequesterConfigurationOutput as Requester;

    match exchange.token_exchange_requester_configuration.as_ref()? {
        Requester::RequesterClientAuthenticationConfiguration(client) => Some(client),
        Requester::NoClient(_) => None,
    }
}

/// The ARN of the secret holding `client`'s secret, when that secret is one this
/// service created; `None` for a secret the caller owns and for a client that
/// authenticates with no secret at all.
fn managed_client_secret_arn(
    client: &crate::ops::types::ClientAuthenticationConfigurationOutput,
) -> Option<&str> {
    if client.client_secret_source.as_deref() != Some(SECRET_SOURCE_MANAGED) {
        return None;
    }
    client.client_secret_arn.as_deref()
}

/// The ARN of the secret the caller's reference names, as Secrets Manager reports
/// it for a `secretId` that may be the secret's name or its whole ARN.
///
/// Nothing is written: the secret is the caller's. The ARN reported is the one
/// Secrets Manager answered with, never the string the request carried, so a
/// provider is never recorded against a secret nothing holds.
///
/// Call it with NO state guard held: it awaits.
pub async fn referenced_secret_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    secret_id: &str,
) -> Result<String, SecretProblem> {
    match secrets_manager_client(ctx, region)
        .get_secret_value()
        .secret_id(secret_id)
        .send()
        .await
    {
        Ok(answer) => reported_arn(answer.arn, "GetSecretValue"),
        Err(error) => {
            let failure = error.as_service_error();
            if failure.is_some_and(::aws_sdk_secretsmanager::operation::get_secret_value::GetSecretValueError::is_decryption_failure)
            {
                return Err(SecretProblem::Undecryptable {
                    secret_id: secret_id.to_string(),
                });
            }
            if failure.is_some_and(::aws_sdk_secretsmanager::operation::get_secret_value::GetSecretValueError::is_resource_not_found_exception)
            {
                return Err(SecretProblem::Absent {
                    secret_id: secret_id.to_string(),
                });
            }
            Err(unavailable(&error))
        }
    }
}

/// The ARN a Secrets Manager answer reported, or [`SecretProblem::Unavailable`]
/// when it reported none: the provider's configuration names that secret, so there
/// is nothing to record without it.
fn reported_arn(arn: Option<String>, operation: &str) -> Result<String, SecretProblem> {
    arn.ok_or_else(|| SecretProblem::Unavailable {
        detail: format!("{operation} answered with no secret ARN"),
    })
}

/// A failed Secrets Manager call, with what came back rendered for the trace.
fn unavailable<E: ::std::error::Error>(error: &E) -> SecretProblem {
    SecretProblem::Unavailable {
        detail: ::aws_smithy_types::error::display::DisplayErrorContext(error).to_string(),
    }
}

/// The Secrets Manager client a provider's secrets are stored and resolved
/// through: the in-process callback into this same emulator, at the endpoint of
/// the REQUEST's own Region, so the secret lands where the provider's own ARN says
/// the provider is.
fn secrets_manager_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_secretsmanager::Client {
    secrets_manager_client_signed_by(ctx, region, None)
}

/// [`secrets_manager_client`], signed with `credentials` — an access key id and its
/// secret — when the call is made as something other than this emulator's own
/// identity, and with the emulator's own credentials otherwise.
///
/// One client configuration, so a read and a write of the same secret cannot differ in
/// transport, Region or endpoint; only the identity the call presents differs, which
/// is the whole point of the distinction.
fn secrets_manager_client_signed_by(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    credentials: Option<(&str, &str)>,
) -> ::aws_sdk_secretsmanager::Client {
    let region = if region.is_empty() {
        super::DEFAULT_REGION.to_string()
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
    // Only the IDENTITY the call presents differs: the credential minted for one call
    // this service makes as its own principal, or the emulator's own.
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
