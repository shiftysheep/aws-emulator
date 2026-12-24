// SPDX-License-Identifier: CC0-1.0

//! A credential provider's configuration: the type the create's configuration
//! union fixes, the rules that configuration has to satisfy, and the stored form a
//! read reports.
//!
//! One place, reached by the create, so the provider type, the refusals and the
//! stored configuration cannot differ between the operations that write a provider
//! and those that report one:
//!
//! * "The provider type is determined by which member of
//!   `providerConfigurationInput` you set: `oauthConfiguration` creates an `OAUTH`
//!   provider, `apiKeyConfiguration` an `API_KEY` provider";
//! * what a create has to carry, which the model states as prose rather than as
//!   `@required` ("On create, `allowedGrantTypes` and `vendorConfigurationInput`
//!   are required (enforced by the service)", "on create `apiKeySecretInput` is
//!   required", "`allowedSessionBindingUrls` … Required when `allowedGrantTypes`
//!   includes `AUTHORIZATION_CODE`", "`CLIENT_SECRET_BASIC` and
//!   `CLIENT_SECRET_POST` both require a `clientSecret`");
//! * the stored configuration, which is the INPUT with every secret value replaced
//!   by the ARN of the Secrets Manager secret holding it ([`super::managed_secrets`])
//!   — "reads return only the ARN of the secret, never the key".
//!
//! Two members the stored form leaves absent, both because the model's own output
//! shapes leave no honest room for them: `oauthDiscovery` reports the discovery the
//! caller SUPPLIED and nothing resolved, since this emulator calls no authorization
//! server, and `identityCenterApplicationArn` reports no application, since none is
//! created.

use crate::ops::types::{
    AccessDeniedException, ApiKeyCredentialProviderConfigurationOutput, ApiKeySecretInput,
    ApiKeySecretOutput, AtlassianOAuthConfigurationOutput,
    ClientAuthenticationConfigurationInput, ClientAuthenticationConfigurationOutput,
    ClientSecretInput, CognitoOAuthConfigurationOutput, CredentialProviderConfigurationInput,
    CredentialProviderConfigurationOutput, CustomOAuthConfigurationOutput, EncryptionConfiguration,
    GithubOAuthConfigurationOutput, GoogleOAuthConfigurationOutput,
    LinkedinOAuthConfigurationOutput, MicrosoftOAuthConfigurationOutput,
    NoTokenExchangeRequesterClientOutput, OAuthCredentialProviderConfigurationOutput,
    OAuthVendorConfigurationInput, OAuthVendorConfigurationOutput,
    OktaOAuthConfigurationOutput, OnBehalfOfTokenExchangeConfigurationInput,
    OnBehalfOfTokenExchangeConfigurationOutput, ProviderEncryptionConfiguration,
    SalesforceOAuthConfigurationOutput, SlackOAuthConfigurationOutput,
    TokenExchangeActorConfigurationOutput, TokenExchangeRequesterConfigurationInput,
    TokenExchangeRequesterConfigurationOutput, ValidationException,
};

use super::managed_secrets::{
    managed_secret_name, referenced_secret_arn, store_managed_secret, SecretProblem,
    MANAGED_API_KEY_JSON_KEY, MANAGED_CLIENT_SECRET_JSON_KEY, MANAGED_SECRET_API_KEY,
    MANAGED_SECRET_CLIENT_SECRET, MANAGED_SECRET_EXCHANGE_CLIENT_SECRET, SECRET_SOURCE_EXTERNAL,
    SECRET_SOURCE_MANAGED,
};
use super::{
    invalid_field_value, missing_required_field, ENCRYPTION_SOURCE_INHERITED,
    ENCRYPTION_SOURCE_PROVIDER_OVERRIDE, PROVIDER_TYPE_API_KEY, PROVIDER_TYPE_OAUTH,
    REASON_INVALID_FIELD_VALUE, REASON_INVALID_SECRET_REFERENCE,
};

/// `ApiKeySecretInput$apiKey`'s declared `@length` (`smithy_query(query="shape",
/// shape="ApiKey")`). It sits inside a union, so the framework's walk cannot apply it
/// and the code reading that union does ([`super::declared_bounds`]).
const API_KEY_LENGTH: (usize, usize) = (1, 65536);

/// The member path `ApiKeySecretInput$apiKey` sits at in a
/// `CreateCredentialProvider`/`UpdateCredentialProvider` request.
const API_KEY_PATH: &str = "providerConfigurationInput.apiKeyConfiguration.apiKeySecretInput.apiKey";

/// `ClientSecretInput$clientSecret`'s declared `@length` (`smithy_query(query="shape",
/// shape="ClientSecret")`), which sits inside a union for the same reason.
const CLIENT_SECRET_LENGTH: (usize, usize) = (1, 2048);

/// The member the client secret sits at, as every refusal in this module names that
/// member: the vendor branch above it is the caller's choice of vendor, not part of
/// which member was at fault.
const CLIENT_SECRET_PATH: &str = "clientAuthenticationConfiguration.clientSecret";

/// The grant whose consent flow ends at one of the provider's session-binding
/// URLs, which is why that list is required with it (`GrantType`'s own values).
const GRANT_AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// `ClientAuthenticationMethod` for a client that sends no secret.
const CLIENT_AUTHENTICATION_NONE: &str = "NONE";

/// The method a client authentication configuration that named none uses:
/// "Optional: when omitted, the service defaults to CLIENT_SECRET_BASIC."
const DEFAULT_CLIENT_AUTHENTICATION_METHOD: &str = "CLIENT_SECRET_BASIC";

/// Why a configuration cannot be stored, as the modelled failure it is answered
/// with.
#[derive(Debug, Clone)]
pub enum ConfigurationRefusal {
    /// The configuration itself cannot be served: the modelled 400.
    Validation(ValidationException),
    /// A dependency the caller configured refused access: the modelled 403,
    /// whose `reason` says it was the dependency rather than this service.
    AccessDenied(AccessDeniedException),
    /// Secrets Manager did not answer, so the material could not be put where it
    /// belongs: the modelled 500. The detail is for the trace, never the caller.
    Unavailable(String),
}

/// What the pool a provider belongs to, and the emulator serving the call,
/// contribute to that provider's stored configuration: the pool's encryption
/// configuration, which a provider inherits unless it overrides it, the Identity
/// Center instance the pool is associated with, and everything the secrets this
/// service manages for the provider are named and written through.
pub struct PoolContext<'a> {
    /// The shared engine, for the directory the write of a secret this service OWNS
    /// presents its own identity through
    /// ([`super::service_principal_call::ServicePrincipalCall`]).
    pub engine: &'a (dyn ::std::any::Any + Send + Sync),
    pub pool_id: String,
    /// The pool's own ARN: the resource a write made as this service's principal is
    /// made on behalf of.
    pub pool_arn: String,
    pub encryption_configuration: EncryptionConfiguration,
    pub idc_instance_arn: Option<String>,
    /// The discriminator the secrets this service manages for THIS provider are named
    /// with: minted by the create that mints the provider, read off the record by a
    /// later update, so both write the same secret.
    pub secret_discriminator: String,
}

/// The provider type the configuration member a create set fixes: "The provider
/// type is determined by which member of `providerConfigurationInput` you set:
/// `oauthConfiguration` creates an `OAUTH` provider, `apiKeyConfiguration` an
/// `API_KEY` provider."
///
/// Read without resolving anything, so a create that only has to REPLAY an earlier
/// one can compare types without storing secret material again.
pub fn provider_type_of(input: &CredentialProviderConfigurationInput) -> &'static str {
    match input {
        CredentialProviderConfigurationInput::oauthConfiguration(_) => PROVIDER_TYPE_OAUTH,
        CredentialProviderConfigurationInput::apiKeyConfiguration(_) => PROVIDER_TYPE_API_KEY,
    }
}

/// The stored configuration an UPDATE leaves the provider holding: every member the
/// request carried, resolved exactly as a create's is, and every member it omitted as
/// the provider already holds it.
///
/// "The same shape is used for create and update: on create the service requires the
/// type-specific fields; on update every field is optional and an omitted field is
/// left unchanged (partial update)" — so an update carries no required member of its
/// own, and `held` is the configuration the provider holds now, which every omitted
/// member is taken from. Call it with NO state guard held, for the reason
/// [`resolve`] gives.
pub async fn resolve_update(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool: &PoolContext<'_>,
    provider_name: &str,
    input: CredentialProviderConfigurationInput,
    held: &CredentialProviderConfigurationOutput,
) -> Result<CredentialProviderConfigurationOutput, ConfigurationRefusal> {
    match input {
        CredentialProviderConfigurationInput::apiKeyConfiguration(api_key) => {
            let held_secret = match held {
                CredentialProviderConfigurationOutput::apiKeyConfiguration(held) => {
                    held.api_key_secret_output.clone()
                }
                CredentialProviderConfigurationOutput::oauthConfiguration(_) => None,
            };
            // "On update it is optional and omitting it leaves the stored secret
            // unchanged": material the request did carry is put where a create would
            // have put it, so the provider keeps naming one secret of its own.
            let api_key_secret_output = match api_key.api_key_secret_input {
                Some(secret_input) => Some(
                    resolve_api_key_secret(ctx, region, pool, provider_name, secret_input).await?,
                ),
                None => held_secret,
            };
            Ok(CredentialProviderConfigurationOutput::apiKeyConfiguration(
                ApiKeyCredentialProviderConfigurationOutput {
                    api_key_secret_output,
                },
            ))
        }
        CredentialProviderConfigurationInput::oauthConfiguration(oauth) => {
            let held = match held {
                CredentialProviderConfigurationOutput::oauthConfiguration(held) => Some(held),
                CredentialProviderConfigurationOutput::apiKeyConfiguration(_) => None,
            };
            // "Required on create; omit on update to leave unchanged" — so a member the
            // request omits is answered from the record, and is missing only when the
            // record holds none either.
            let Some(allowed_grant_types) = oauth
                .allowed_grant_types
                .or_else(|| held.map(|held| held.allowed_grant_types.clone()))
            else {
                return Err(ConfigurationRefusal::Validation(missing_required_field(
                    "providerConfigurationInput.oauthConfiguration.allowedGrantTypes",
                    "an OAuth provider is created with the grant types it is allowed to use",
                )));
            };
            let allowed_session_binding_urls = oauth
                .allowed_session_binding_urls
                .or_else(|| held.and_then(|held| held.allowed_session_binding_urls.clone()));
            // The rule is about the configuration the provider ENDS UP with, so it is
            // applied to the resulting grants and URLs rather than to the request's.
            if allowed_grant_types
                .iter()
                .any(|grant| grant == GRANT_AUTHORIZATION_CODE)
                && allowed_session_binding_urls.is_none()
            {
                return Err(ConfigurationRefusal::Validation(missing_required_field(
                    "providerConfigurationInput.oauthConfiguration.allowedSessionBindingUrls",
                    "a provider allowing the AUTHORIZATION_CODE grant is created with the return \
                     URLs it accepts at the end of a user consent flow",
                )));
            }
            // "Omit to leave the current encryption configuration unchanged."
            let (encryption_configuration, encryption_source) =
                match oauth.provider_encryption_configuration {
                    Some(override_configuration) => {
                        provider_encryption(pool, Some(override_configuration))
                    }
                    None => (
                        held.and_then(|held| held.encryption_configuration.clone()),
                        held.and_then(|held| held.encryption_source.clone()),
                    ),
                };
            let vendor_configuration_output = match oauth.vendor_configuration_input {
                Some(vendor) => Some(resolve_vendor(ctx, region, pool, provider_name, vendor).await?),
                None => held.and_then(|held| held.vendor_configuration_output.clone()),
            };
            Ok(CredentialProviderConfigurationOutput::oauthConfiguration(
                OAuthCredentialProviderConfigurationOutput {
                    allowed_grant_types,
                    vendor_configuration_output,
                    encryption_configuration,
                    encryption_source,
                    // Reported exactly as a create reports them: no Identity Center
                    // application is created, and the instance is the pool's.
                    identity_center_application_arn: None,
                    idc_instance_arn: pool.idc_instance_arn.clone(),
                    allowed_session_binding_urls,
                    callback_urls: None,
                },
            ))
        }
    }
}

/// The provider type and the stored configuration a create's
/// `providerConfigurationInput` resolves to.
///
/// Call it with NO state guard held: it awaits, because resolving a secret is a
/// call to Secrets Manager.
pub async fn resolve(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool: &PoolContext<'_>,
    provider_name: &str,
    input: CredentialProviderConfigurationInput,
) -> Result<(String, CredentialProviderConfigurationOutput), ConfigurationRefusal> {
    match input {
        CredentialProviderConfigurationInput::apiKeyConfiguration(api_key) => {
            let Some(secret_input) = api_key.api_key_secret_input else {
                return Err(ConfigurationRefusal::Validation(missing_required_field(
                    "providerConfigurationInput.apiKeyConfiguration.apiKeySecretInput",
                    "an API key provider is created with the API key material it holds",
                )));
            };
            let stored = resolve_api_key_secret(ctx, region, pool, provider_name, secret_input)
                .await?;
            Ok((
                PROVIDER_TYPE_API_KEY.to_string(),
                CredentialProviderConfigurationOutput::apiKeyConfiguration(
                    ApiKeyCredentialProviderConfigurationOutput {
                        api_key_secret_output: Some(stored),
                    },
                ),
            ))
        }
        CredentialProviderConfigurationInput::oauthConfiguration(oauth) => {
            let Some(allowed_grant_types) = oauth.allowed_grant_types else {
                return Err(ConfigurationRefusal::Validation(missing_required_field(
                    "providerConfigurationInput.oauthConfiguration.allowedGrantTypes",
                    "an OAuth provider is created with the grant types it is allowed to use",
                )));
            };
            let Some(vendor) = oauth.vendor_configuration_input else {
                return Err(ConfigurationRefusal::Validation(missing_required_field(
                    "providerConfigurationInput.oauthConfiguration.vendorConfigurationInput",
                    "an OAuth provider is created with the configuration of the authorization \
                     server it talks to",
                )));
            };
            if allowed_grant_types
                .iter()
                .any(|grant| grant == GRANT_AUTHORIZATION_CODE)
                && oauth.allowed_session_binding_urls.is_none()
            {
                return Err(ConfigurationRefusal::Validation(missing_required_field(
                    "providerConfigurationInput.oauthConfiguration.allowedSessionBindingUrls",
                    "a provider allowing the AUTHORIZATION_CODE grant is created with the return \
                     URLs it accepts at the end of a user consent flow",
                )));
            }
            let (encryption_configuration, encryption_source) =
                provider_encryption(pool, oauth.provider_encryption_configuration);
            let vendor_configuration_output =
                resolve_vendor(ctx, region, pool, provider_name, vendor).await?;
            Ok((
                PROVIDER_TYPE_OAUTH.to_string(),
                CredentialProviderConfigurationOutput::oauthConfiguration(
                    OAuthCredentialProviderConfigurationOutput {
                        allowed_grant_types,
                        vendor_configuration_output: Some(vendor_configuration_output),
                        encryption_configuration,
                        encryption_source,
                        // No Identity Center application is created for a pool, so
                        // none is reported for a provider of one.
                        identity_center_application_arn: None,
                        idc_instance_arn: pool.idc_instance_arn.clone(),
                        allowed_session_binding_urls: oauth.allowed_session_binding_urls,
                        // "Redirect URIs to register with the authorization server":
                        // nothing registers any, so a read reports none.
                        callback_urls: None,
                    },
                ),
            ))
        }
    }
}

/// The OAuth client a provider authenticates to its authorization server as: the `clientId`
/// its vendor configuration was created with, whichever vendor that is.
///
/// `None` for a provider of another type and for a vendor configuration that names no client
/// at all — there is then no client for anything to report.
pub fn client_id_of(configuration: &CredentialProviderConfigurationOutput) -> Option<&str> {
    let CredentialProviderConfigurationOutput::oauthConfiguration(oauth) = configuration else {
        return None;
    };
    let vendor = oauth.vendor_configuration_output.as_ref()?;
    super::managed_secrets::vendor_client_authentication(vendor)?
        .client_id
        .as_deref()
}

/// The ISSUER IDENTIFIER of the authorization server a provider's vendor configuration names
/// — what a token that server issues names itself as issued by (RFC 9068 §2.2, "iss").
///
/// It is a function of the vendor's own tenant value, which the create carries and no output
/// shape of this API has a member for, so it is read off the INPUT here and kept on the
/// provider's record rather than recomputed anywhere else.
///
/// `None` where the configuration states no issuer and the vendor publishes none for an OAuth
/// app of its own (a plain OAuth 2.0 vendor, which issues opaque tokens): there is then no
/// issuer to name, and nothing invents one.
pub fn authorization_server_issuer(
    input: &CredentialProviderConfigurationInput,
    region: &str,
) -> Option<String> {
    use crate::ops::types::OAuthVendorConfigurationInput as Vendor;

    let CredentialProviderConfigurationInput::oauthConfiguration(oauth) = input else {
        return None;
    };
    match oauth.vendor_configuration_input.as_ref()? {
        // "https://cognito-idp.<Region>.amazonaws.com/<userPoolId>" is the issuer of an Amazon
        // Cognito user pool, and the `iss` of every token that pool issues. The pool's own
        // Region when the configuration names one, else the Region of the request that
        // created the provider.
        Vendor::cognitoConfiguration(cognito) => {
            let pool_region = cognito
                .cognito_region
                .as_deref()
                .filter(|named| !named.is_empty())
                .unwrap_or(region);
            Some(format!(
                "https://cognito-idp.{pool_region}.amazonaws.com/{}",
                cognito.user_pool_id
            ))
        }
        // The Microsoft identity platform issues v2.0 tokens as
        // "https://login.microsoftonline.com/<tenantId>/v2.0"; a configuration naming no
        // tenant names no issuer.
        Vendor::microsoftConfiguration(microsoft) => microsoft
            .tenant_id
            .as_deref()
            .filter(|tenant| !tenant.is_empty())
            .map(|tenant| format!("https://login.microsoftonline.com/{tenant}/v2.0")),
        // An Okta org's authorization server issues tokens as its own domain.
        Vendor::oktaConfiguration(okta) => Some(https_url(&okta.okta_domain)),
        // A Salesforce org issues tokens as the instance (My Domain) URL the provider names.
        Vendor::salesforceConfiguration(salesforce) => Some(https_url(&salesforce.instance_url)),
        // Google's OpenID Provider Issuer, which is fixed for every client.
        Vendor::googleConfiguration(_) => Some("https://accounts.google.com".to_string()),
        // A custom authorization server states its own: the `issuer` of the metadata the
        // caller supplied, or the issuer the discovery document is published under, which
        // OpenID Connect Discovery §4 fixes as the URL without its well-known suffix.
        Vendor::customConfiguration(custom) => issuer_of_discovery(&custom.oauth_discovery),
        // github, slack, atlassian and linkedin publish no issuer identifier for an OAuth app:
        // their tokens are opaque, so there is nothing for this to name.
        _ => None,
    }
}

/// The path a discovery document is published at, under the issuer that publishes it (OpenID
/// Connect Discovery §4, and RFC 8414 §3 for an OAuth 2.0 authorization server).
const DISCOVERY_SUFFIXES: [&str; 2] = [
    "/.well-known/openid-configuration",
    "/.well-known/oauth-authorization-server",
];

/// The issuer `discovery` states: the metadata's own `issuer`, or the issuer the discovery
/// URL is published under.
fn issuer_of_discovery(discovery: &crate::ops::types::OAuthDiscovery) -> Option<String> {
    use crate::ops::types::OAuthDiscovery as Discovery;

    match discovery {
        Discovery::authorizationServerMetadata(metadata) => Some(metadata.issuer.clone()),
        Discovery::discoveryUrl(url) => {
            let trimmed = url.trim_end_matches('/');
            Some(
                DISCOVERY_SUFFIXES
                    .iter()
                    .find_map(|suffix| trimmed.strip_suffix(suffix))
                    .unwrap_or(trimmed)
                    .to_string(),
            )
        }
    }
}

/// `host_or_url` as the https URL an issuer identifier is: a value already naming its scheme
/// is left as it stands, and a bare host is the https origin it names.
fn https_url(host_or_url: &str) -> String {
    let trimmed = host_or_url.trim_end_matches('/');
    if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

/// Which key a provider's cached tokens are encrypted under, and whether that is
/// the pool's or the provider's own.
///
/// "A provider either uses its own customer-managed KMS key or inherits whatever
/// the parent pool uses", and `encryptionSource` says "whether
/// encryptionConfiguration comes from the pool or the provider override".
fn provider_encryption(
    pool: &PoolContext<'_>,
    override_configuration: Option<ProviderEncryptionConfiguration>,
) -> (Option<EncryptionConfiguration>, Option<String>) {
    match override_configuration {
        Some(ProviderEncryptionConfiguration::CustomerManaged(key)) => (
            Some(EncryptionConfiguration::CustomerManaged(key)),
            Some(ENCRYPTION_SOURCE_PROVIDER_OVERRIDE.to_string()),
        ),
        // An omitted override and an explicit `inheritFromPool` are the same
        // provider: one that uses whatever the pool uses. A pool always has an
        // encryption configuration, so such a provider always reports one, and it
        // always comes from the pool.
        Some(ProviderEncryptionConfiguration::InheritFromPool(_)) | None => (
            Some(pool.encryption_configuration.clone()),
            Some(ENCRYPTION_SOURCE_INHERITED.to_string()),
        ),
    }
}

/// Re-point `configuration` at `pool_encryption` where it INHERITS the pool's
/// encryption, and leave it alone where the provider overrode the pool.
///
/// `UpdateCredentialProviderPool$encryptionConfiguration` "changes how cached tokens
/// are encrypted at rest for the providers in this pool … Providers that override the
/// pool with a key of their own are unaffected", so what a provider reports follows
/// the pool it inherits from for the whole life of the provider, rather than being a
/// copy of what the pool happened to use when the provider was created.
///
/// An `API_KEY` provider's stored configuration carries no encryption members at all
/// (`ApiKeyCredentialProviderConfigurationOutput` has only the secret), so there is
/// nothing on it to re-point.
pub fn follow_pool_encryption(
    configuration: &mut CredentialProviderConfigurationOutput,
    pool_encryption: &EncryptionConfiguration,
) {
    let CredentialProviderConfigurationOutput::oauthConfiguration(oauth) = configuration else {
        return;
    };
    if oauth.encryption_source.as_deref() == Some(ENCRYPTION_SOURCE_INHERITED) {
        oauth.encryption_configuration = Some(pool_encryption.clone());
    }
}

/// Where the provider's API key ends up, and how a read reports it.
async fn resolve_api_key_secret(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool: &PoolContext<'_>,
    provider_name: &str,
    secret_input: ApiKeySecretInput,
) -> Result<ApiKeySecretOutput, ConfigurationRefusal> {
    match secret_input {
        ApiKeySecretInput::apiKey(material) => {
            // The bound the model declares for this member, applied here because it
            // sits inside a union and so is one the framework's walk cannot see.
            super::declared_bounds::within_declared_length(
                API_KEY_PATH,
                &material,
                API_KEY_LENGTH.0,
                API_KEY_LENGTH.1,
            )
            .map_err(ConfigurationRefusal::Validation)?;
            let name = managed_secret_name(
                &pool.pool_id,
                provider_name,
                MANAGED_SECRET_API_KEY,
                &pool.secret_discriminator,
            );
            let arn = store_managed_secret(
                pool.engine,
                ctx,
                region,
                &pool.pool_arn,
                &name,
                MANAGED_API_KEY_JSON_KEY,
                &material,
            )
            .await
            .map_err(refused("apiKeyConfiguration.apiKeySecretInput.apiKey"))?;
            Ok(ApiKeySecretOutput {
                api_key_secret_arn: arn,
                api_key_secret_source: SECRET_SOURCE_MANAGED.to_string(),
                // The JSON layout of a secret the service manages is the service's
                // own, so there is no caller-supplied key to report.
                api_key_secret_json_key: None,
            })
        }
        ApiKeySecretInput::apiKeySecretReference(reference) => {
            let arn = referenced_secret_arn(ctx, region, &reference.secret_id)
                .await
                .map_err(refused(
                    "apiKeyConfiguration.apiKeySecretInput.apiKeySecretReference.secretId",
                ))?;
            Ok(ApiKeySecretOutput {
                api_key_secret_arn: arn,
                api_key_secret_source: SECRET_SOURCE_EXTERNAL.to_string(),
                api_key_secret_json_key: Some(reference.json_key),
            })
        }
    }
}

/// The vendor configuration as stored: the same vendor the create named, with the
/// client secrets it carried replaced by the ARNs of the secrets holding them.
async fn resolve_vendor(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool: &PoolContext<'_>,
    provider_name: &str,
    vendor: OAuthVendorConfigurationInput,
) -> Result<OAuthVendorConfigurationOutput, ConfigurationRefusal> {
    // Each arm maps one vendor's input to its output twin. A vendor's own tenant
    // value — a Cognito user pool, an Entra tenant, an Okta domain, a Salesforce
    // host — has no member in that output shape, so it is carried by none.
    Ok(match vendor {
        OAuthVendorConfigurationInput::githubConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::githubConfiguration(GithubOAuthConfigurationOutput {
                oauth_discovery: None,
                client_authentication_configuration: resolve_client_authentication(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    MANAGED_SECRET_CLIENT_SECRET,
                    vendor.client_authentication_configuration,
                )
                .await?,
            })
        }
        OAuthVendorConfigurationInput::googleConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::googleConfiguration(GoogleOAuthConfigurationOutput {
                oauth_discovery: None,
                client_authentication_configuration: resolve_client_authentication(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    MANAGED_SECRET_CLIENT_SECRET,
                    vendor.client_authentication_configuration,
                )
                .await?,
            })
        }
        OAuthVendorConfigurationInput::atlassianConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::atlassianConfiguration(
                AtlassianOAuthConfigurationOutput {
                    oauth_discovery: None,
                    client_authentication_configuration: resolve_client_authentication(
                        ctx,
                        region,
                        pool,
                        provider_name,
                        MANAGED_SECRET_CLIENT_SECRET,
                        vendor.client_authentication_configuration,
                    )
                    .await?,
                },
            )
        }
        OAuthVendorConfigurationInput::slackConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::slackConfiguration(SlackOAuthConfigurationOutput {
                oauth_discovery: None,
                client_authentication_configuration: resolve_client_authentication(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    MANAGED_SECRET_CLIENT_SECRET,
                    vendor.client_authentication_configuration,
                )
                .await?,
            })
        }
        OAuthVendorConfigurationInput::linkedinConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::linkedinConfiguration(
                LinkedinOAuthConfigurationOutput {
                    oauth_discovery: None,
                    client_authentication_configuration: resolve_client_authentication(
                        ctx,
                        region,
                        pool,
                        provider_name,
                        MANAGED_SECRET_CLIENT_SECRET,
                        vendor.client_authentication_configuration,
                    )
                    .await?,
                },
            )
        }
        OAuthVendorConfigurationInput::cognitoConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::cognitoConfiguration(CognitoOAuthConfigurationOutput {
                oauth_discovery: None,
                client_authentication_configuration: resolve_client_authentication(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    MANAGED_SECRET_CLIENT_SECRET,
                    vendor.client_authentication_configuration,
                )
                .await?,
                on_behalf_of_token_exchange_configuration: resolve_token_exchange(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    vendor.on_behalf_of_token_exchange_configuration,
                )
                .await?,
            })
        }
        OAuthVendorConfigurationInput::microsoftConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::microsoftConfiguration(
                MicrosoftOAuthConfigurationOutput {
                    oauth_discovery: None,
                    client_authentication_configuration: resolve_client_authentication(
                        ctx,
                        region,
                        pool,
                        provider_name,
                        MANAGED_SECRET_CLIENT_SECRET,
                        vendor.client_authentication_configuration,
                    )
                    .await?,
                    on_behalf_of_token_exchange_configuration: resolve_token_exchange(
                        ctx,
                        region,
                        pool,
                        provider_name,
                        vendor.on_behalf_of_token_exchange_configuration,
                    )
                    .await?,
                },
            )
        }
        OAuthVendorConfigurationInput::oktaConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::oktaConfiguration(OktaOAuthConfigurationOutput {
                oauth_discovery: None,
                client_authentication_configuration: resolve_client_authentication(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    MANAGED_SECRET_CLIENT_SECRET,
                    vendor.client_authentication_configuration,
                )
                .await?,
                on_behalf_of_token_exchange_configuration: resolve_token_exchange(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    vendor.on_behalf_of_token_exchange_configuration,
                )
                .await?,
            })
        }
        OAuthVendorConfigurationInput::salesforceConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::salesforceConfiguration(
                SalesforceOAuthConfigurationOutput {
                    oauth_discovery: None,
                    client_authentication_configuration: resolve_client_authentication(
                        ctx,
                        region,
                        pool,
                        provider_name,
                        MANAGED_SECRET_CLIENT_SECRET,
                        vendor.client_authentication_configuration,
                    )
                    .await?,
                    on_behalf_of_token_exchange_configuration: resolve_token_exchange(
                        ctx,
                        region,
                        pool,
                        provider_name,
                        vendor.on_behalf_of_token_exchange_configuration,
                    )
                    .await?,
                },
            )
        }
        OAuthVendorConfigurationInput::customConfiguration(vendor) => {
            OAuthVendorConfigurationOutput::customConfiguration(CustomOAuthConfigurationOutput {
                // The one vendor whose endpoints the caller states, so the one
                // whose discovery a read has to report.
                oauth_discovery: Some(vendor.oauth_discovery),
                client_authentication_configuration: resolve_client_authentication(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    MANAGED_SECRET_CLIENT_SECRET,
                    vendor.client_authentication_configuration,
                )
                .await?,
                on_behalf_of_token_exchange_configuration: resolve_token_exchange(
                    ctx,
                    region,
                    pool,
                    provider_name,
                    vendor.on_behalf_of_token_exchange_configuration,
                )
                .await?,
            })
        }
    })
}

/// The client credentials as stored: the method and the client id as supplied, and
/// the secret as the ARN of the secret holding it.
///
/// `purpose` names which of a provider's clients this is, so the provider's own
/// client and the one its token exchange authenticates with keep separate secrets.
async fn resolve_client_authentication(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool: &PoolContext<'_>,
    provider_name: &str,
    purpose: &str,
    input: Option<ClientAuthenticationConfigurationInput>,
) -> Result<Option<ClientAuthenticationConfigurationOutput>, ConfigurationRefusal> {
    let Some(input) = input else {
        return Ok(None);
    };
    let method = input
        .client_authentication_method
        .unwrap_or_else(|| DEFAULT_CLIENT_AUTHENTICATION_METHOD.to_string());
    // "CLIENT_SECRET_BASIC and CLIENT_SECRET_POST both require a clientSecret":
    // a client that authenticates with a secret cannot be stored without one.
    if method != CLIENT_AUTHENTICATION_NONE && input.client_secret.is_none() {
        return Err(ConfigurationRefusal::Validation(missing_required_field(
            "clientAuthenticationConfiguration.clientSecret",
            &format!("a client authenticating with {method} is created with its client secret"),
        )));
    }
    let (client_secret_arn, client_secret_json_key, client_secret_source) = match input
        .client_secret
    {
        None => (None, None, None),
        Some(ClientSecretInput::clientSecret(material)) => {
            // The bound the model declares for this member, applied here for the
            // reason the API key's is.
            super::declared_bounds::within_declared_length(
                CLIENT_SECRET_PATH,
                &material,
                CLIENT_SECRET_LENGTH.0,
                CLIENT_SECRET_LENGTH.1,
            )
            .map_err(ConfigurationRefusal::Validation)?;
            let name = managed_secret_name(
                &pool.pool_id,
                provider_name,
                purpose,
                &pool.secret_discriminator,
            );
            let arn = store_managed_secret(
                pool.engine,
                ctx,
                region,
                &pool.pool_arn,
                &name,
                MANAGED_CLIENT_SECRET_JSON_KEY,
                &material,
            )
            .await
            .map_err(refused("clientAuthenticationConfiguration.clientSecret"))?;
            (Some(arn), None, Some(SECRET_SOURCE_MANAGED.to_string()))
        }
        Some(ClientSecretInput::clientSecretReference(reference)) => {
            let arn = referenced_secret_arn(ctx, region, &reference.secret_id)
                .await
                .map_err(refused(
                    "clientAuthenticationConfiguration.clientSecret.clientSecretReference.secretId",
                ))?;
            (
                Some(arn),
                Some(reference.json_key),
                Some(SECRET_SOURCE_EXTERNAL.to_string()),
            )
        }
    };
    Ok(Some(ClientAuthenticationConfigurationOutput {
        client_authentication_method: Some(method),
        client_id: Some(input.client_id),
        client_secret_arn,
        client_secret_json_key,
        client_secret_source,
    }))
}

/// The on-behalf-of token exchange configuration as stored.
async fn resolve_token_exchange(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    pool: &PoolContext<'_>,
    provider_name: &str,
    input: Option<OnBehalfOfTokenExchangeConfigurationInput>,
) -> Result<Option<OnBehalfOfTokenExchangeConfigurationOutput>, ConfigurationRefusal> {
    let Some(input) = input else {
        return Ok(None);
    };
    let requester = match input.token_exchange_requester_configuration {
        None => None,
        Some(TokenExchangeRequesterConfigurationInput::NoClient(_)) => Some(
            TokenExchangeRequesterConfigurationOutput::NoClient(
                NoTokenExchangeRequesterClientOutput {},
            ),
        ),
        Some(
            TokenExchangeRequesterConfigurationInput::RequesterClientAuthenticationConfiguration(
                client,
            ),
        ) => {
            let stored = resolve_client_authentication(
                ctx,
                region,
                pool,
                provider_name,
                MANAGED_SECRET_EXCHANGE_CLIENT_SECRET,
                Some(client),
            )
            .await?;
            stored.map(
                TokenExchangeRequesterConfigurationOutput::RequesterClientAuthenticationConfiguration,
            )
        }
    };
    Ok(Some(OnBehalfOfTokenExchangeConfigurationOutput {
        // The subject source is one shape for input and output, so it is stored as
        // the create stated it.
        subject_token_source: input.subject_token_source,
        token_exchange_actor_configuration: input.token_exchange_actor_configuration.map(|actor| {
            TokenExchangeActorConfigurationOutput {
                actor_token_content: actor.actor_token_content,
                actor_token_scopes: actor.actor_token_scopes,
            }
        }),
        token_exchange_requester_configuration: requester,
    }))
}

/// How a secret that cannot be stored or read refuses the create, for the member
/// `field` that named it.
fn refused(field: &str) -> impl Fn(SecretProblem) -> ConfigurationRefusal + '_ {
    move |problem| match problem {
        SecretProblem::Absent { secret_id } => {
            ConfigurationRefusal::Validation(invalid_secret_reference(
                field,
                &format!(
                    "{secret_id} names no secret in AWS Secrets Manager in this account and Region"
                ),
            ))
        }
        SecretProblem::Undecryptable { secret_id } => {
            // The secret exists and this service may not read it, which is a denial
            // reported by a dependency the caller configured rather than by this
            // service — exactly what `reason` distinguishes.
            ConfigurationRefusal::AccessDenied(AccessDeniedException {
                message: format!(
                    "The secret {secret_id} could not be decrypted. Check that this service may \
                     use the AWS KMS key the secret is encrypted with."
                ),
                reason: Some(SECRET_ACCESS_DENIED.to_string()),
            })
        }
        SecretProblem::TooLarge => {
            // The value is the caller's and its size is a fact about the request, so
            // this is the modelled 400 and not a failure of the call that would have
            // stored it.
            ConfigurationRefusal::Validation(ValidationException {
                message: "The credential value is too large to store in Secrets Manager. \
                          Provide a shorter value."
                    .to_string(),
                reason: REASON_INVALID_FIELD_VALUE.to_string(),
            })
        }
        SecretProblem::Unavailable { detail } => ConfigurationRefusal::Unavailable(detail),
    }
}

/// `AccessDeniedReason` for a secret the caller configured that this service may
/// not read.
const SECRET_ACCESS_DENIED: &str = "SECRET_ACCESS_DENIED";

/// The `ValidationException` for a secret reference that cannot be resolved.
fn invalid_secret_reference(field: &str, detail: &str) -> ValidationException {
    let mut refusal = invalid_field_value(field, detail);
    refusal.reason = REASON_INVALID_SECRET_REFERENCE.to_string();
    refusal
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        ApiKeyCredentialProviderConfigurationInput, AuthorizationServerMetadata,
        CognitoOAuthConfigurationInput, CustomOAuthConfigurationInput,
        GithubOAuthConfigurationInput, MicrosoftOAuthConfigurationInput, OAuthDiscovery,
        OAuthCredentialProviderConfigurationInput, OktaOAuthConfigurationInput,
    };

    /// One OAuth provider configuration of `vendor`, as a create carries it.
    fn oauth(vendor: OAuthVendorConfigurationInput) -> CredentialProviderConfigurationInput {
        CredentialProviderConfigurationInput::oauthConfiguration(
            OAuthCredentialProviderConfigurationInput {
                allowed_grant_types: Some(vec!["CLIENT_CREDENTIALS".to_string()]),
                vendor_configuration_input: Some(vendor),
                allowed_session_binding_urls: None,
                provider_encryption_configuration: None,
            },
        )
    }

    /// RULE: the issuer a provider's tokens name is the one its vendor configuration states —
    /// the user pool's own issuer for Amazon Cognito, the tenant's for the Microsoft identity
    /// platform, the org's domain for Okta, and what a custom authorization server declares —
    /// and nothing is invented for a vendor that publishes none.
    #[test]
    fn the_issuer_is_the_one_the_vendor_configuration_names() {
        let cases: Vec<(&str, CredentialProviderConfigurationInput, Option<&str>)> = vec![
            (
                "a Cognito user pool in the request's Region",
                oauth(OAuthVendorConfigurationInput::cognitoConfiguration(
                    CognitoOAuthConfigurationInput {
                        client_authentication_configuration: None,
                        user_pool_id: "us-east-1_abc123".to_string(),
                        cognito_region: None,
                        on_behalf_of_token_exchange_configuration: None,
                    },
                )),
                Some("https://cognito-idp.us-east-1.amazonaws.com/us-east-1_abc123"),
            ),
            (
                "a Cognito user pool in another Region",
                oauth(OAuthVendorConfigurationInput::cognitoConfiguration(
                    CognitoOAuthConfigurationInput {
                        client_authentication_configuration: None,
                        user_pool_id: "eu-west-1_xyz789".to_string(),
                        cognito_region: Some("eu-west-1".to_string()),
                        on_behalf_of_token_exchange_configuration: None,
                    },
                )),
                Some("https://cognito-idp.eu-west-1.amazonaws.com/eu-west-1_xyz789"),
            ),
            (
                "an Entra tenant",
                oauth(OAuthVendorConfigurationInput::microsoftConfiguration(
                    MicrosoftOAuthConfigurationInput {
                        tenant_id: Some("00000000-1111-2222-3333-444444444444".to_string()),
                        ..Default::default()
                    },
                )),
                Some(
                    "https://login.microsoftonline.com/00000000-1111-2222-3333-444444444444/v2.0",
                ),
            ),
            (
                "a Microsoft configuration naming no tenant",
                oauth(OAuthVendorConfigurationInput::microsoftConfiguration(
                    MicrosoftOAuthConfigurationInput::default(),
                )),
                None,
            ),
            (
                "an Okta org given as a bare domain",
                oauth(OAuthVendorConfigurationInput::oktaConfiguration(
                    OktaOAuthConfigurationInput {
                        client_authentication_configuration: None,
                        okta_domain: "dev-12345.okta.com".to_string(),
                        on_behalf_of_token_exchange_configuration: None,
                    },
                )),
                Some("https://dev-12345.okta.com"),
            ),
            (
                "an Okta org given as a URL",
                oauth(OAuthVendorConfigurationInput::oktaConfiguration(
                    OktaOAuthConfigurationInput {
                        client_authentication_configuration: None,
                        okta_domain: "https://dev-12345.okta.com/".to_string(),
                        on_behalf_of_token_exchange_configuration: None,
                    },
                )),
                Some("https://dev-12345.okta.com"),
            ),
            (
                "a custom server stating its own metadata",
                oauth(OAuthVendorConfigurationInput::customConfiguration(
                    CustomOAuthConfigurationInput {
                        client_authentication_configuration: None,
                        oauth_discovery: OAuthDiscovery::authorizationServerMetadata(
                            AuthorizationServerMetadata {
                                issuer: "https://auth.partner.example".to_string(),
                                token_endpoint: "https://auth.partner.example/token".to_string(),
                                authorization_endpoint: None,
                            },
                        ),
                        on_behalf_of_token_exchange_configuration: None,
                    },
                )),
                Some("https://auth.partner.example"),
            ),
            (
                "a custom server given by its discovery document",
                oauth(OAuthVendorConfigurationInput::customConfiguration(
                    CustomOAuthConfigurationInput {
                        client_authentication_configuration: None,
                        oauth_discovery: OAuthDiscovery::discoveryUrl(
                            "https://auth.partner.example/.well-known/openid-configuration"
                                .to_string(),
                        ),
                        on_behalf_of_token_exchange_configuration: None,
                    },
                )),
                Some("https://auth.partner.example"),
            ),
            (
                "a vendor that publishes no issuer for an OAuth app",
                oauth(OAuthVendorConfigurationInput::githubConfiguration(
                    GithubOAuthConfigurationInput::default(),
                )),
                None,
            ),
            (
                "an API key provider, which talks to no authorization server",
                CredentialProviderConfigurationInput::apiKeyConfiguration(
                    ApiKeyCredentialProviderConfigurationInput {
                        api_key_secret_input: None,
                    },
                ),
                None,
            ),
        ];

        for (case, input, expected) in cases {
            let issuer = authorization_server_issuer(&input, "us-east-1");
            assert_eq!(
                issuer.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {issuer:?}"
            );
        }
    }
}
