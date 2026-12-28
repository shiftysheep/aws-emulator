// SPDX-License-Identifier: CC0-1.0

//! @op ListParallelData
//!
//! Reports this account's parallel data resources, one page at a time, in the
//! one stable order the store holds them: the page resumes strictly after the
//! name the previous page ended on.
//!
//! A read REPORTS: the only thing it settles is the status the clock had
//! already made due
//! ([`crate::state::parallel_data::materialise_due_statuses`]).
//!
//! ---
//!
//! # Modeled contract for `ListParallelData`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json")
//! ```
//!
//! Provides a list of your parallel data resources in Amazon Translate.
//!
//! ## Input
//!
//! * `MaxResults` (MaxResultsInteger, range 1..500) — The maximum number of parallel data
//!   resources returned for each request.
//! * `NextToken` (NextToken, len 0..8192, pattern ^\p{ASCII}{0,8192}$) — A string that
//!   specifies the next page of results to return in a paginated response.
//!
//! ## Output
//!
//! * `NextToken` (NextToken, len 0..8192, pattern ^\p{ASCII}{0,8192}$) — The string to use in
//!   a subsequent request to get the next page of results in a paginated response. This value
//!   is null if there are no additional pages.
//! * `ParallelDataPropertiesList` (ParallelDataPropertiesList) — The properties of the
//!   parallel data resources returned by this request.
//!
//! ## Errors
//!
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `InvalidParameterValueException` (HTTP 400) — The value of the parameter is not valid.
//!   Review the value of the parameter you are using to correct it, and then retry your
//!   operation.
//! * `TooManyRequestsException` (HTTP 429) — You have made too many requests within a short
//!   period of time. Wait for a short time and then try your request again.

#[allow(unused_imports)]
use super::types::*;

use crate::state::parallel_data::{
    materialise_due_statuses, page, PARALLEL_DATA_PAGE_TOKEN,
};
use crate::state::{decode_page_token, invalid_parameter_value, page_size, service_state};

/// The member a refusal about the cursor names, as the caller addresses it.
const NEXT_TOKEN_MEMBER: &str = "NextToken";

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListParallelDataError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListParallelDataError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.translate#ListParallelData")]
#[derive(Debug)]
pub enum ListParallelDataErrorModeled {
    InternalServerException(InternalServerException),
    InvalidParameterValueException(InvalidParameterValueException),
    TooManyRequestsException(TooManyRequestsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_parallel_data::ListParallelDataError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListParallelDataError = crate::scaffolded::Scaffolded<ListParallelDataErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListParallelDataErrorModeled> for ListParallelDataError {
    fn from(modeled: ListParallelDataErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListParallelData` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListParallelData<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListParallelData<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListParallelData<Eng>
{
    type Input = ListParallelDataInput;
    type Output = ListParallelDataOutput;
    type Error = ListParallelDataError;

    const NAME: &'static str = "ListParallelData";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_PARALLEL_DATA_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_PARALLEL_DATA_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = service_state(&*self.engine).ok_or_else(|| {
            ListParallelDataErrorModeled::InternalServerException(InternalServerException {
                message: Some("the parallel data store is unavailable".to_string()),
            })
        })?;

        // A cursor this listing never issued is refused rather than read as a
        // name: the token is opaque to the caller, so the only tokens that can
        // resume a page are the ones a previous page handed back.
        let resume_after = match input.next_token.as_deref().filter(|token| !token.is_empty()) {
            None => None,
            Some(token) => match decode_page_token(PARALLEL_DATA_PAGE_TOKEN, token) {
                Some(name) => Some(name),
                None => {
                    return Err(
                        ListParallelDataErrorModeled::InvalidParameterValueException(
                            invalid_parameter_value(
                                NEXT_TOKEN_MEMBER,
                                "it was not issued by a ListParallelData page",
                            ),
                        )
                        .into(),
                    )
                }
            },
        };

        // The page size the caller asked for bounds the work this request does,
        // whatever the store holds.
        let page_size = page_size(input.max_results);

        let mut store = state.lock();
        materialise_due_statuses(&mut store, ::std::time::SystemTime::now());
        let (listed, next_token) = page(&store, resume_after.as_deref(), page_size);

        Ok(ListParallelDataOutput {
            parallel_data_properties_list: Some(listed),
            next_token,
        })
    }
}
