// SPDX-License-Identifier: CC0-1.0

//! @op UpdateCredentialProviderPool
//!
//! Hand-authored: the stub generator declined this operation because its
//! `encryptionConfiguration` and `identityCenterUpdate` are unions with
//! `Unit`-valued members it cannot type (`src/ops/SKIPPED_STUBS.md`). Those unions
//! live in `super::types::wire_unions`; the rest of the shapes in
//! `super::types::pool_types`.
//!
//! # Modeled contract for `UpdateCredentialProviderPool`
//!
//! "Updates a CredentialProviderPool. Partial update, only provided fields are
//! modified; omitted fields are left unchanged." "The update is applied
//! asynchronously and the operation is idempotent. The operation returns the pool
//! with a transitional `status`; poll `GetCredentialProviderPool` to observe the
//! transition."
//!
//! ## Input
//!
//! * `credentialProviderPoolIdentifier` (CredentialProviderPoolIdentifier)
//!   **required** — the pool, by ARN or by id.
//! * `name` (PoolName, len 1..128, pattern `^[a-zA-Z0-9_.-]{1,128}$`) — the pool's
//!   new name, which "must be unique among the pools that currently exist in your
//!   account".
//! * `encryptionConfiguration` (EncryptionConfiguration) — the key the pool's cached
//!   tokens are encrypted under from now on.
//! * `identityCenterUpdate` (IdentityCenterUpdate) — associate or disassociate an
//!   IAM Identity Center instance; "omit the field entirely to preserve the existing
//!   binding (no-op)".
//!
//! ## Output
//!
//! `credentialProviderPoolArn`, `credentialProviderPoolId`, `name` and `status` are
//! **required**; the configurations, `identityCenterApplicationArn`, `createdAt` and
//! `updatedAt` are reported as the pool holds them.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403), `ConflictException` (HTTP 409),
//!   `InternalServerException` (HTTP 500), `ResourceNotFoundException` (HTTP 404),
//!   `ServiceQuotaExceededException` (HTTP 402), `ThrottlingException` (HTTP 429),
//!   `ValidationException` (HTTP 400).
//!
//! ```text
//! smithy_query(query="operation",operation="UpdateCredentialProviderPool",model_path="services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json")
//! ```

#[allow(unused_imports)]
use super::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json");

#[smithy_macros::operation_error("com.amazonaws.credentialbrokercontrol#UpdateCredentialProviderPool")]
#[derive(Debug)]
pub enum UpdateCredentialProviderPoolErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it.
pub type UpdateCredentialProviderPoolError =
    crate::scaffolded::Scaffolded<UpdateCredentialProviderPoolErrorModeled>;

impl From<UpdateCredentialProviderPoolErrorModeled> for UpdateCredentialProviderPoolError {
    fn from(modeled: UpdateCredentialProviderPoolErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateCredentialProviderPool` operation.
pub struct UpdateCredentialProviderPool<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateCredentialProviderPool<Eng> {
    /// Construct the operation from the shared engine (the constructor seam).
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateCredentialProviderPool<Eng>
{
    type Input = UpdateCredentialProviderPoolInput;
    type Output = UpdateCredentialProviderPoolOutput;
    type Error = UpdateCredentialProviderPoolError;

    const NAME: &'static str = "UpdateCredentialProviderPool";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_CREDENTIAL_PROVIDER_POOL_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_CREDENTIAL_PROVIDER_POOL_OUTPUT_SCHEMA;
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
        let identifier = input.credential_provider_pool_identifier;

        // The pool is resolved before anything is resolved against KMS, so an
        // identifier naming no pool is the modelled 404 rather than a key lookup.
        let pool_id = {
            let mut store = state.lock();
            store.settle(now);
            store
                .pool_for_identifier(&identifier)
                .map(|pool| pool.id.clone())
                .ok_or_else(|| not_found(&identifier))?
        };

        // Only the resolved key ARN is persisted, and resolving it awaits, so no
        // guard is held across it.
        let encryption_configuration =
            crate::state::pool_encryption::resolved(ctx, &region, input.encryption_configuration)
                .await
                .map_err(|validation| {
                    UpdateCredentialProviderPoolError::from(
                        UpdateCredentialProviderPoolErrorModeled::ValidationException(validation),
                    )
                })?;
        let identity_center = input.identity_center_update.map(|update| match update {
            IdentityCenterUpdate::Associate(configuration) => Some(configuration),
            IdentityCenterUpdate::Disassociate(_) => None,
        });

        let mut store = state.lock();
        let updated = store.update_pool(
            &pool_id,
            now,
            crate::state::PoolUpdate {
                name: input.name,
                encryption_configuration,
                identity_center,
            },
        );
        drop(store);

        match updated {
            Ok(pool) => Ok(pool.update_output()),
            Err(refusal) => Err(refused(&identifier, refusal)),
        }
    }
}

/// The modelled failure an update refusal is answered with, worded by the service's
/// one refusal module so the create, the read and the update state one rule alike.
fn refused(
    identifier: &str,
    refusal: crate::state::UpdateRefusal,
) -> UpdateCredentialProviderPoolError {
    match refusal {
        crate::state::UpdateRefusal::Missing => not_found(identifier),
        crate::state::UpdateRefusal::NameTaken { name } => {
            UpdateCredentialProviderPoolErrorModeled::ConflictException(
                crate::state::pool_name_taken(&name),
            )
            .into()
        }
        crate::state::UpdateRefusal::StateConflict {
            resource_type,
            resource_id,
            status,
        } => UpdateCredentialProviderPoolErrorModeled::ConflictException(
            crate::state::state_conflict(&resource_type, &resource_id, &status),
        )
        .into(),
    }
}

/// The modelled 404 for an identifier that names no pool of this account.
fn not_found(identifier: &str) -> UpdateCredentialProviderPoolError {
    UpdateCredentialProviderPoolErrorModeled::ResourceNotFoundException(
        crate::state::pool_not_found(identifier),
    )
    .into()
}

/// A server-side failure this operation cannot serve through: the modelled 500.
fn internal_server_error(detail: &str) -> UpdateCredentialProviderPoolError {
    ::tracing::error!(
        operation = "UpdateCredentialProviderPool",
        detail = %detail,
        "failed to serve a credential provider pool update"
    );
    UpdateCredentialProviderPoolErrorModeled::InternalServerException(InternalServerException {
        message: "An internal server error occurred. Retry the request.".to_string(),
        retry_after_seconds: None,
    })
    .into()
}
