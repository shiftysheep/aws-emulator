// SPDX-License-Identifier: CC0-1.0

//! @op GetInventoryConfiguration
//! IMPLEMENTED: reports the organization's Certificate inventory configuration exactly as
//! `PutInventoryConfiguration` saved it ([`crate::state::InventoryConfigurationRecord`]),
//! and `ResourceNotFoundException` while the organization has none — "Before the first
//! PutInventoryConfiguration call, the operation returns ResourceNotFoundException".
//!
//! An ORGANIZATION-scoped read: "The caller must be the organization's management account
//! or its delegated administrator. If the caller's account is not in an organization, or
//! the caller is neither of these accounts, the operation returns AccessDeniedException.
//! The message names the unmet condition." That precondition is decided — from AWS
//! Organizations' own record of where this account stands
//! ([`crate::service::inventory_scope`]) — BEFORE anything about the configuration is
//! answered, so a caller outside the inventory's management scope is refused
//! `AccessDeniedException` naming the condition it does not meet and the
//! `ResourceNotFoundException` above is left to a caller INSIDE that scope whose
//! organization has not been configured yet.
//!
//! A REPORTING operation: it writes nothing of its own. The one write on this path is the
//! pass that materialises what the CLOCK already owed — setup reaching its settled status,
//! the topic verification outcome, a plan taking effect or a scheduled plan change falling
//! due — each of which was due at the same instant whether or not anybody read.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetInventoryConfiguration`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json")
//! ```
//!
//! Returns the organization's configuration for Certificate inventory for organizations.
//! The certificate inventory is the set of certificates observed in the organization's
//! accounts. The configuration says which Regions and accounts are collected, how long data
//! is kept, and whether collection is on. It also shows how far setup has progressed, the
//! organization's AWS Certificate Manager (ACM) plan (Essentials or Pro), and whether
//! Certificate actions for organizations are on. Certificate actions are the operations
//! that act on certificates and certificate authorities in the organization's member
//! accounts. The caller must be the organization's management account or its delegated
//! administrator. If the caller's account is not in an organization, or the caller is
//! neither of these accounts, the operation returns AccessDeniedException. The message
//! names the unmet condition. Before the first PutInventoryConfiguration call, the
//! operation returns ResourceNotFoundException.
//!
//! ## Output
//!
//! * `Configuration` (InventoryConfiguration) **required** — The organization's inventory
//!   configuration.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have access required to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception, or failure.
//! * `ResourceNotFoundException` (HTTP 400) — The specified certificate cannot be found in
//!   the caller's account or the caller's account cannot be found.
//! * `ThrottlingException` (HTTP 400) — The request was denied because it exceeded a quota.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetInventoryConfigurationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-acm-certificatemanager.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetInventoryConfigurationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.acm#GetInventoryConfiguration")]
#[derive(Debug)]
pub enum GetInventoryConfigurationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_inventory_configuration::GetInventoryConfigurationError`). It is the
/// wrapped modeled enum widened by the organization-scope refusal
/// ([`crate::service::inventory_scope::Refusable`]): that refusal is answered under the
/// modelled `AccessDeniedException` shape but at the status this service answers the
/// condition with, which a plain variant of the modeled enum cannot express. Every
/// modelled error is rendered exactly as it is without the wrapper.
pub type GetInventoryConfigurationError =
    crate::service::inventory_scope::Refusable<GetInventoryConfigurationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetInventoryConfigurationErrorModeled> for GetInventoryConfigurationError {
    fn from(modeled: GetInventoryConfigurationErrorModeled) -> Self {
        Self::Channel(crate::scaffolded::Scaffolded::Modeled(modeled))
    }
}

/// The `GetInventoryConfiguration` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetInventoryConfiguration<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetInventoryConfiguration<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetInventoryConfiguration<Eng>
{
    type Input = GetInventoryConfigurationInput;
    type Output = GetInventoryConfigurationOutput;
    type Error = GetInventoryConfigurationError;

    const NAME: &'static str = "GetInventoryConfiguration";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_INVENTORY_CONFIGURATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_INVENTORY_CONFIGURATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // This operation takes no member, so there is nothing of the request to read
        // beyond the credential the authorization gate judges.
        let _ = &input;

        // Authorization comes FIRST: AWS decides it at the IAM layer, ahead of the
        // service reading anything, so a refused caller is told nothing about the
        // organization's configuration — not even whether it has one. The configuration
        // names no resource of its own, so it is judged against the resource IAM writes
        // for such a request.
        crate::service::authorization::authorize(
            &*self.engine,
            ctx,
            Self::NAME,
            crate::service::authorization::ANY_RESOURCE,
        )
        .map_err(GetInventoryConfigurationErrorModeled::AccessDeniedException)?;

        // Where this account stands for the organization's inventory, read from AWS
        // Organizations' own store under that store's lock alone — before this service's
        // store is locked, so the two are never held at once.
        let scope = crate::service::inventory_scope::caller_scope(&*self.engine);

        // Unreachable in the assembled emulator (the engine is the shared store).
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(GetInventoryConfigurationErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(
                        "The Certificate inventory configuration store is unavailable.".to_string(),
                    ),
                },
            )
            .into());
        };

        let mut store = state.lock();

        // The crate-wide convention: apply whatever the clock already owes before this
        // call reads the store, so the progress a read reports is the progress setup has
        // actually made by now.
        store.materialize_due(::std::time::SystemTime::now());

        // The organization-role precondition, answered BEFORE any refusal about whether
        // the organization has a configuration: the two mean different things, and a
        // caller that may not read the organization's inventory is told that rather than
        // told to go and configure one.
        if let Some(refused) = scope.refusal(
            crate::service::inventory_scope::InventorySurface::Configuration,
            store.inventory_configuration.is_some(),
        ) {
            return Err(crate::service::inventory_scope::Refusable::OutsideTheScope(
                refused,
            ));
        }

        let Some(record) = store.inventory_configuration.as_ref() else {
            return Err(
                GetInventoryConfigurationErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(
                            crate::state::INVENTORY_CONFIGURATION_NOT_FOUND_MESSAGE.to_string(),
                        ),
                    },
                )
                .into(),
            );
        };

        Ok(GetInventoryConfigurationOutput {
            configuration: record.configuration(),
        })
    }
}
