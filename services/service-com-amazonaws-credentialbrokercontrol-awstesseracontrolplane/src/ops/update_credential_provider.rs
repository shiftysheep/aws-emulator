// SPDX-License-Identifier: CC0-1.0

//! @op UpdateCredentialProvider
//!
//! Hand-authored: the stub generator declined this operation because its
//! configuration tree reaches unions with `Unit`-valued members it cannot type
//! (`src/ops/SKIPPED_STUBS.md`). The rules the configuration has to satisfy, and the
//! stored form a read reports, live in `crate::state::provider_configuration` — the
//! same resolution the create runs, so a provider's stored configuration does not
//! depend on which operation last wrote it.
//!
//! # Modeled contract for `UpdateCredentialProvider`
//!
//! "Updates a CredentialProvider asynchronously. Supply only the fields to change;
//! omitted fields are left unchanged (partial update). The configuration member you
//! set must match the provider's existing type — an update cannot change the provider
//! type." "The operation is idempotent. It returns the provider with a transitional
//! `status`; poll `GetCredentialProvider` to observe the transition."
//!
//! ## Input
//!
//! * `credentialProviderPoolIdentifier` (CredentialProviderPoolIdentifier)
//!   **required** — the parent pool, by ARN or by id.
//! * `credentialProviderIdentifier` (CredentialProviderIdentifier) **required** — the
//!   provider, by ARN or by id.
//! * `name` (ProviderName, len 1..128, pattern `^[a-zA-Z0-9_.-]{1,128}$`) — the
//!   provider's new name, which "must be unique among the providers that currently
//!   exist in the same pool".
//! * `providerConfigurationInput` (CredentialProviderConfigurationInput) — the
//!   configuration to hold from now on. It carries the provider's own type, and every
//!   member it supplies is resolved exactly as a create's is: the secret value goes
//!   where the create would have put it and is recorded as that secret's ARN. "On
//!   update every field is optional and an omitted field is left unchanged (partial
//!   update)."
//!
//! ## Output
//!
//! `credentialProviderArn`, `credentialProviderId`, `credentialProviderPoolId`,
//! `name`, `providerType` and `status` are **required**; `providerConfiguration`,
//! `statusReason`, `createdAt` and `updatedAt` are reported as the provider holds
//! them.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403), `ConflictException` (HTTP 409),
//!   `InternalServerException` (HTTP 500), `ResourceNotFoundException` (HTTP 404),
//!   `ThrottlingException` (HTTP 429), `ValidationException` (HTTP 400) — whose
//!   `UNSUPPORTED_CONFIGURATION` reason is declared for "every field is individually
//!   valid, but the service does not support this combination", which is what a
//!   configuration of another provider type is: `providerType` is not an input member
//!   of this operation at all.
//!
//! ```text
//! smithy_query(query="operation",operation="UpdateCredentialProvider",model_path="services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json")
//! ```

#[allow(unused_imports)]
use super::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json");

#[smithy_macros::operation_error("com.amazonaws.credentialbrokercontrol#UpdateCredentialProvider")]
#[derive(Debug)]
pub enum UpdateCredentialProviderErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it.
pub type UpdateCredentialProviderError =
    crate::scaffolded::Scaffolded<UpdateCredentialProviderErrorModeled>;

impl From<UpdateCredentialProviderErrorModeled> for UpdateCredentialProviderError {
    fn from(modeled: UpdateCredentialProviderErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateCredentialProvider` operation.
pub struct UpdateCredentialProvider<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateCredentialProvider<Eng> {
    /// Construct the operation from the shared engine (the constructor seam).
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// What the store holds about the provider an update names, read under the guard and
/// carried out of it so the configuration can be resolved without one held.
struct Addressed<'a> {
    pool: crate::state::provider_configuration::PoolContext<'a>,
    provider_id: String,
    /// The name the provider carries once this update is applied: the new one when
    /// the request carried one, otherwise the one it already holds. The secret a
    /// supplied credential value is put into is named after the provider, so the
    /// resolution has to know it.
    resulting_name: String,
    provider_type: String,
    /// The configuration the provider holds now, which every member an update omits is
    /// left at ("on update every field is optional and an omitted field is left
    /// unchanged").
    held_configuration: CredentialProviderConfigurationOutput,
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateCredentialProvider<Eng>
{
    type Input = UpdateCredentialProviderInput;
    type Output = UpdateCredentialProviderOutput;
    type Error = UpdateCredentialProviderError;

    const NAME: &'static str = "UpdateCredentialProvider";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_CREDENTIAL_PROVIDER_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_CREDENTIAL_PROVIDER_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 202u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(internal_server_error(
                "the credential broker store is unavailable on this engine",
            ));
        };
        let region = crate::state::request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();
        let pool_identifier = input.credential_provider_pool_identifier;
        let provider_identifier = input.credential_provider_identifier;

        let addressed = {
            let mut store = state.lock();
            store.settle(now);
            let Some(pool) = store.pool_for_identifier(&pool_identifier) else {
                return Err(UpdateCredentialProviderErrorModeled::ResourceNotFoundException(
                    crate::state::pool_not_found(&pool_identifier),
                )
                .into());
            };
            let pool_id = pool.id.clone();
            let pool_arn = pool.arn.clone();
            let encryption_configuration = pool.encryption_configuration.clone();
            let idc_instance_arn = pool
                .identity_center_configuration
                .as_ref()
                .map(|configuration| configuration.idc_instance_arn.clone());
            let Some(provider) =
                store.provider_for_identifiers(&pool_identifier, &provider_identifier)
            else {
                return Err(UpdateCredentialProviderErrorModeled::ResourceNotFoundException(
                    crate::state::provider_not_found(&pool_identifier, &provider_identifier),
                )
                .into());
            };
            Addressed {
                pool: crate::state::provider_configuration::PoolContext {
                    engine: &*self.engine,
                    pool_id,
                    pool_arn,
                    encryption_configuration,
                    idc_instance_arn,
                    // The discriminator the provider's secrets were named with when
                    // it was created: an update writes the material into the SAME
                    // secrets rather than leaving a second set behind it.
                    secret_discriminator: provider.managed_secret_discriminator.clone(),
                },
                provider_id: provider.id.clone(),
                resulting_name: input
                    .name
                    .clone()
                    .unwrap_or_else(|| provider.name.clone()),
                provider_type: provider.provider_type.clone(),
                held_configuration: provider.provider_configuration.clone(),
            }
        };

        // "The configuration member you set must match the provider's existing type":
        // the type the member carries is read WITHOUT resolving anything, so an update
        // whose configuration does not match the stored provider writes no secret
        // material before it is refused.
        let provider_configuration = match input.provider_configuration_input {
            None => (None, None),
            Some(configuration) => {
                let requested_type =
                    crate::state::provider_configuration::provider_type_of(&configuration);
                if requested_type != addressed.provider_type {
                    return Err(UpdateCredentialProviderErrorModeled::ValidationException(
                        crate::state::configuration_member_required(&addressed.provider_type),
                    )
                    .into());
                }
                // Derived from the request before the configuration is resolved, the way a
                // create derives it: the vendor's tenant value is on the INPUT alone.
                let issuer = crate::state::provider_configuration::authorization_server_issuer(
                    &configuration,
                    &region,
                );
                (
                    Some((
                        addressed.provider_type.clone(),
                        crate::state::provider_configuration::resolve_update(
                            ctx,
                            &region,
                            &addressed.pool,
                            &addressed.resulting_name,
                            configuration,
                            &addressed.held_configuration,
                        )
                        .await
                        .map_err(refused_configuration)?,
                    )),
                    issuer,
                )
            }
        };

        let mut store = state.lock();
        let updated = store.update_provider(
            &addressed.pool.pool_id,
            &addressed.provider_id,
            now,
            crate::state::ProviderUpdate {
                name: input.name,
                provider_configuration: provider_configuration.0,
                authorization_server_issuer: provider_configuration.1,
            },
        );
        drop(store);

        match updated {
            Ok(provider) => Ok(provider.update_output()),
            Err(refusal) => Err(refused(
                &pool_identifier,
                &provider_identifier,
                &addressed.pool.pool_id,
                refusal,
            )),
        }
    }
}

/// The modelled failure an update refusal is answered with, worded by the service's
/// one refusal module so the create, the read and the update state one rule alike.
fn refused(
    pool_identifier: &str,
    provider_identifier: &str,
    pool_id: &str,
    refusal: crate::state::UpdateRefusal,
) -> UpdateCredentialProviderError {
    match refusal {
        crate::state::UpdateRefusal::Missing => {
            UpdateCredentialProviderErrorModeled::ResourceNotFoundException(
                crate::state::provider_not_found(pool_identifier, provider_identifier),
            )
            .into()
        }
        crate::state::UpdateRefusal::NameTaken { name, resource_id } => {
            UpdateCredentialProviderErrorModeled::ConflictException(
                crate::state::provider_name_taken(&name, pool_id, &resource_id),
            )
            .into()
        }
        crate::state::UpdateRefusal::StateConflict {
            resource_type,
            resource_id,
            status,
        } => UpdateCredentialProviderErrorModeled::ConflictException(
            crate::state::state_conflict(&resource_type, &resource_id, &status),
        )
        .into(),
    }
}

/// How a configuration that cannot be stored refuses the update.
fn refused_configuration(
    refusal: crate::state::provider_configuration::ConfigurationRefusal,
) -> UpdateCredentialProviderError {
    use crate::state::provider_configuration::ConfigurationRefusal;
    match refusal {
        ConfigurationRefusal::Validation(validation) => {
            UpdateCredentialProviderErrorModeled::ValidationException(validation).into()
        }
        ConfigurationRefusal::AccessDenied(denied) => {
            UpdateCredentialProviderErrorModeled::AccessDeniedException(denied).into()
        }
        ConfigurationRefusal::Unavailable(detail) => internal_server_error(&detail),
    }
}

/// A server-side failure this operation cannot serve through: the modelled 500.
fn internal_server_error(detail: &str) -> UpdateCredentialProviderError {
    ::tracing::error!(
        operation = "UpdateCredentialProvider",
        detail = %detail,
        "failed to serve a credential provider update"
    );
    UpdateCredentialProviderErrorModeled::InternalServerException(InternalServerException {
        message: "An internal server error occurred. Retry the request.".to_string(),
        retry_after_seconds: None,
    })
    .into()
}
