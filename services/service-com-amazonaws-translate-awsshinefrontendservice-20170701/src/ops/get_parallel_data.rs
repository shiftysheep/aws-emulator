// SPDX-License-Identifier: CC0-1.0

//! @op GetParallelData
//!
//! Reports the parallel data resource one name holds — its properties, the
//! presigned location of the input file it was imported from, and the auxiliary
//! report of the rows that import could not use.
//!
//! A read REPORTS: the only thing it settles is the status the clock had
//! already made due
//! ([`crate::state::parallel_data::materialise_due_statuses`]), which was owed
//! at that instant whether or not anybody asked.
//!
//! ---
//!
//! # Modeled contract for `GetParallelData`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json")
//! ```
//!
//! Provides information about a parallel data resource.
//!
//! ## Input
//!
//! * `Name` (ResourceName, len 1..256, pattern ^([A-Za-z0-9-]_?)+$) **required** — The name
//!   of the parallel data resource that is being retrieved.
//!
//! ## Output
//!
//! * `AuxiliaryDataLocation` (ParallelDataDataLocation) — The Amazon S3 location of a file
//!   that provides any errors or warnings that were produced by your input file. This file
//!   was created when Amazon Translate attempted to create a parallel data resource. The
//!   location is returned as a presigned URL to that has a 30-minute expiration.
//! * `DataLocation` (ParallelDataDataLocation) — The Amazon S3 location of the most recent
//!   parallel data input file that was successfully imported into Amazon Translate. The
//!   location is returned as a presigned URL that has a 30-minute expiration. Amazon
//!   Translate doesn't scan all input files for the risk of CSV injection attacks. CSV
//!   injection occurs when a .csv or .tsv file is altered so that a record contains malicious
//!   code. The record begins with a special character, such as =, +, -, or @. When the file
//!   is opened in a spreadsheet program, the program might interpret the record as a formula
//!   and run the code within it. Before you download an input file from Amazon S3, ensure
//!   that you recognize the file and trust its creator.
//! * `LatestUpdateAttemptAuxiliaryDataLocation` (ParallelDataDataLocation) — The Amazon S3
//!   location of a file that provides any errors or warnings that were produced by your input
//!   file. This file was created when Amazon Translate attempted to update a parallel data
//!   resource. The location is returned as a presigned URL to that has a 30-minute
//!   expiration.
//! * `ParallelDataProperties` (ParallelDataProperties) — The properties of the parallel data
//!   resource that is being retrieved.
//!
//! ## Errors
//!
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `InvalidParameterValueException` (HTTP 400) — The value of the parameter is not valid.
//!   Review the value of the parameter you are using to correct it, and then retry your
//!   operation.
//! * `ResourceNotFoundException` (HTTP 404) — The resource you are looking for has not been
//!   found. Review the resource you're looking for and see if a different resource will
//!   accomplish your needs before retrying the revised request.
//! * `TooManyRequestsException` (HTTP 429) — You have made too many requests within a short
//!   period of time. Wait for a short time and then try your request again.

#[allow(unused_imports)]
use super::types::*;

use crate::state::parallel_data::{
    auxiliary_data_location, data_location, materialise_due_statuses, parallel_data_not_found,
    parallel_data_properties,
};
use crate::state::{request_region, service_state, WireRefusal};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetParallelDataError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetParallelDataError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.translate#GetParallelData")]
#[derive(Debug)]
pub enum GetParallelDataErrorModeled {
    InternalServerException(InternalServerException),
    InvalidParameterValueException(InvalidParameterValueException),
    ResourceNotFoundException(ResourceNotFoundException),
    TooManyRequestsException(TooManyRequestsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_parallel_data::GetParallelDataError`): the modelled enum, the scaffold
/// wrapper around it, and this service's own refusal of a resource that is not there
/// ([`crate::state::WireRefusal`]), whose status the model does not state.
pub type GetParallelDataError = crate::state::Refusable<GetParallelDataErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetParallelDataErrorModeled> for GetParallelDataError {
    fn from(modeled: GetParallelDataErrorModeled) -> Self {
        crate::state::Refusable::Channel(crate::scaffolded::Scaffolded::Modeled(modeled))
    }
}

/// The `GetParallelData` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetParallelData<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetParallelData<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetParallelData<Eng>
{
    type Input = GetParallelDataInput;
    type Output = GetParallelDataOutput;
    type Error = GetParallelDataError;

    const NAME: &'static str = "GetParallelData";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_PARALLEL_DATA_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_PARALLEL_DATA_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = service_state(&*self.engine).ok_or_else(|| {
            GetParallelDataErrorModeled::InternalServerException(InternalServerException {
                message: Some("the parallel data store is unavailable".to_string()),
            })
        })?;
        let region = request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        let record = {
            let mut store = state.lock();
            materialise_due_statuses(&mut store, now);
            store.parallel_data.get(&input.name).cloned()
        };
        let Some(record) = record else {
            return Err(WireRefusal::not_found(parallel_data_not_found()).into());
        };

        Ok(GetParallelDataOutput {
            parallel_data_properties: Some(parallel_data_properties(&record)),
            data_location: data_location(ctx, &record),
            auxiliary_data_location: auxiliary_data_location(ctx, &region, &record),
            // This resource has had no update attempted on it: `UpdateParallelData`
            // is the one call that makes one, and it is not implemented yet, so
            // there is no attempt to report a location for.
            latest_update_attempt_auxiliary_data_location: None,
        })
    }
}
