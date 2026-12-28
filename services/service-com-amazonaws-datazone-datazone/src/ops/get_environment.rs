// SPDX-License-Identifier: CC0-1.0

//! @op GetEnvironment
//! The read of ONE environment of a domain: the record `CreateEnvironment` stored, reported
//! through the one view both operations answer with (`crate::state::environments`), so a read
//! cannot describe an environment differently from the call that created it.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetEnvironment::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetEnvironment`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json")
//! ```
//!
//! Gets an Amazon DataZone environment.
//!
//! ## Input
//!
//! * `domainIdentifier` (DomainId, pattern ^dzd[-_][a-zA-Z0-9_-]{1,36}$) **required** — The
//!   ID of the Amazon DataZone domain where the environment exists.
//! * `identifier` (EnvironmentId, pattern ^[a-zA-Z0-9_-]{1,36}$) **required** — The ID of the
//!   Amazon DataZone environment.
//!
//! ## Output
//!
//! * `awsAccountId` (AwsAccountId, pattern ^\d{12}$) — The ID of the Amazon Web Services
//!   account where the environment exists.
//! * `awsAccountRegion` (AwsRegion, pattern ^[a-z]{2}-[a-z]{4,10}-\d$) — The Amazon Web
//!   Services region where the environment exists.
//! * `createdAt` (Timestamp) — The timestamp of when the environment was created.
//! * `createdBy` (String) **required** — The Amazon DataZone user who created the
//!   environment.
//! * `deploymentProperties` (DeploymentProperties) — The deployment properties of the
//!   environment.
//! * `description` (Description, len ..2048) — The description of the environment.
//! * `domainId` (DomainId, pattern ^dzd[-_][a-zA-Z0-9_-]{1,36}$) **required** — The ID of the
//!   Amazon DataZone domain where the environment exists.
//! * `environmentActions` (EnvironmentActionList) — The actions of the environment.
//! * `environmentBlueprintId` (EnvironmentBlueprintId, pattern ^[a-zA-Z0-9_-]{1,36}$) — The
//!   blueprint with which the environment is created.
//! * `environmentConfigurationId` (EnvironmentConfigurationId, pattern ^[a-zA-Z0-9_-]{1,36}$)
//!   — The configuration ID that is used to create the environment.
//! * `environmentConfigurationName` (EnvironmentConfigurationName, len 1..64, pattern ^[\w
//!   -]+$) — The configuration name that is used to create the environment.
//! * `environmentProfileId` (EnvironmentProfileId, pattern ^[a-zA-Z0-9_-]{0,36}$, default "")
//!   — The ID of the environment profile with which the environment is created.
//! * `glossaryTerms` (GlossaryTerms, len 1..20) — The business glossary terms that can be
//!   used in this environment.
//! * `id` (EnvironmentId, pattern ^[a-zA-Z0-9_-]{1,36}$) — The ID of the environment.
//! * `lastDeployment` (Deployment) — The details of the last deployment of the environment.
//! * `name` (EnvironmentName, len 1..64, pattern ^[\w -]+$) **required** — The name of the
//!   environment.
//! * `projectId` (ProjectId, pattern ^[a-zA-Z0-9_-]{1,36}$) **required** — The ID of the
//!   Amazon DataZone project in which this environment is created.
//! * `provider` (String) **required** — The provider of this Amazon DataZone environment.
//! * `provisionedResources` (ResourceList) — The provisioned resources of this Amazon
//!   DataZone environment.
//! * `provisioningProperties` (ProvisioningProperties) — The provisioning properties of this
//!   Amazon DataZone environment.
//! * `status` (EnvironmentStatus, one of: ACTIVE | CREATE_FAILED | CREATING | DELETED |
//!   DELETE_FAILED | DELETING | DISABLED | EXPIRED | INACCESSIBLE | SUSPENDED | UPDATE_FAILED
//!   | UPDATING | VALIDATION_FAILED) — The status of this Amazon DataZone environment.
//! * `updatedAt` (Timestamp) — The timestamp of when this environment was updated.
//! * `userParameters` (CustomParameterList) — The user parameters of this Amazon DataZone
//!   environment.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — The request has failed because of an unknown
//!   error, exception or failure.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource cannot be found.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//! * `ValidationException` (HTTP 400) — The input fails to satisfy the constraints specified
//!   by the Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetEnvironmentError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-datazone-datazone.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetEnvironmentError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.datazone#GetEnvironment")]
#[derive(Debug)]
pub enum GetEnvironmentErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_environment::GetEnvironmentError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetEnvironmentError = crate::scaffolded::Scaffolded<GetEnvironmentErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetEnvironmentErrorModeled> for GetEnvironmentError {
    fn from(modeled: GetEnvironmentErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetEnvironment` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetEnvironment<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetEnvironment<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetEnvironment<Eng>
{
    type Input = GetEnvironmentInput;
    type Output = GetEnvironmentOutput;
    type Error = GetEnvironmentError;

    const NAME: &'static str = "GetEnvironment";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_ENVIRONMENT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_ENVIRONMENT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        use crate::state::{now_ms, ResourceKind};

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            GetEnvironmentErrorModeled::InternalServerException(InternalServerException {
                message: "the DataZone store is unavailable".to_string(),
            })
        })?;
        let mut store = state.lock();
        // The only write a reporting operation makes: materialise the steps the clock already
        // owed at this instant — the provisioning of an environment whose span has elapsed
        // included — so this read reports where the environment already IS.
        store.settle_clock(now_ms());

        // Authorization comes FIRST: a permission is held on a domain, so a caller holds
        // none on an identifier this store serves no domain for, and the request is denied
        // before any resource lookup rather than reported as a miss.
        if !store.authorizes_domain(&input.domain_identifier) {
            return Err(GetEnvironmentErrorModeled::AccessDeniedException(
                AccessDeniedException {
                    message: crate::state::not_permitted_message(Self::NAME),
                },
            )
            .into());
        }

        let environment = store
            .live_domain(&input.domain_identifier)
            .ok_or_else(|| {
                GetEnvironmentErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                    message: ResourceKind::Domain.not_found_message(),
                })
            })?
            .environments
            .get(&input.identifier)
            .ok_or_else(|| {
                GetEnvironmentErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                    message: ResourceKind::Environment.not_found_message(),
                })
            })?;

        Ok(environment.get_output())
    }
}
