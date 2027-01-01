// SPDX-License-Identifier: CC0-1.0

//! @op DeleteParallelData
//!
//! Takes the parallel data resource one name holds away, and withdraws the
//! auxiliary report its location named, so nothing is served where it pointed.
//!
//! The call answers the resource
//! [`STATUS_DELETING`](crate::state::parallel_data::STATUS_DELETING) — which is
//! the status of "the parallel data deletion"
//! (`DeleteParallelDataResponse$Status`) — and the resource is gone from the
//! store as the call answers, so a read that follows reports it as absent.
//!
//! ---
//!
//! # Modeled contract for `DeleteParallelData`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json")
//! ```
//!
//! Deletes a parallel data resource in Amazon Translate.
//!
//! ## Input
//!
//! * `Name` (ResourceName, len 1..256, pattern ^([A-Za-z0-9-]_?)+$) **required** — The name
//!   of the parallel data resource that is being deleted.
//!
//! ## Output
//!
//! * `Name` (ResourceName, len 1..256, pattern ^([A-Za-z0-9-]_?)+$) — The name of the
//!   parallel data resource that is being deleted.
//! * `Status` (ParallelDataStatus, one of: ACTIVE | CREATING | DELETING | FAILED | UPDATING)
//!   — The status of the parallel data deletion.
//!
//! ## Errors
//!
//! * `ConcurrentModificationException` (HTTP 409) — Another modification is being made. That
//!   modification must complete before you can make your change.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The resource you are looking for has not been
//!   found. Review the resource you're looking for and see if a different resource will
//!   accomplish your needs before retrying the revised request.
//! * `TooManyRequestsException` (HTTP 429) — You have made too many requests within a short
//!   period of time. Wait for a short time and then try your request again.

#[allow(unused_imports)]
use super::types::*;

use crate::state::parallel_data::{
    parallel_data_not_found, withdraw_auxiliary_report, STATUS_DELETING,
};
use crate::state::{request_region, retire_key_grant, service_state, WireRefusal};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteParallelDataError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteParallelDataError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.translate#DeleteParallelData")]
#[derive(Debug)]
pub enum DeleteParallelDataErrorModeled {
    ConcurrentModificationException(ConcurrentModificationException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    TooManyRequestsException(TooManyRequestsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_parallel_data::DeleteParallelDataError`): the modelled enum, the
/// scaffold wrapper around it, and this service's own refusal of a resource that is not there
/// ([`crate::state::WireRefusal`]), whose status the model does not state.
pub type DeleteParallelDataError = crate::state::Refusable<DeleteParallelDataErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteParallelDataErrorModeled> for DeleteParallelDataError {
    fn from(modeled: DeleteParallelDataErrorModeled) -> Self {
        crate::state::Refusable::Channel(crate::scaffolded::Scaffolded::Modeled(modeled))
    }
}

/// The `DeleteParallelData` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteParallelData<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteParallelData<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteParallelData<Eng>
{
    type Input = DeleteParallelDataInput;
    type Output = DeleteParallelDataOutput;
    type Error = DeleteParallelDataError;

    const NAME: &'static str = "DeleteParallelData";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_PARALLEL_DATA_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_PARALLEL_DATA_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = service_state(&*self.engine).ok_or_else(|| {
            DeleteParallelDataErrorModeled::InternalServerException(InternalServerException {
                message: Some("the parallel data store is unavailable".to_string()),
            })
        })?;
        let region = request_region(ctx.parts());

        // The guard lives in THIS block alone: the auxiliary report behind the
        // resource's announced location is withdrawn below, over the in-process
        // callback into another service, and no lock of this one is held across
        // that await.
        let removed = state.lock().parallel_data.remove(&input.name);
        let Some(record) = removed else {
            return Err(WireRefusal::not_found(parallel_data_not_found()).into());
        };

        withdraw_auxiliary_report(ctx, &region, &record.name).await;
        // Nothing is left holding this service's authorization on the customer
        // managed key the removed resource was sealed under.
        if let Some(grant) = &record.key_grant {
            retire_key_grant(ctx, &region, grant).await;
        }

        Ok(DeleteParallelDataOutput {
            name: Some(record.name),
            status: Some(STATUS_DELETING.to_string()),
        })
    }
}
