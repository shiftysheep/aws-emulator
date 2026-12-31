// SPDX-License-Identifier: CC0-1.0

//! @op ListProfiles
//!
//! Reports the profiles the account holds, read out of the store every profile
//! operation writes, one page at a time in `profileArn` order.
//!
//! A reporting operation (`@readonly`), with one write: the status transitions the
//! clock has already made due are materialised first, so a listing reports the
//! status the clock settled rather than the one the last write left. That write was
//! owed at the same instant even if nobody had called.
//!
//! Shared types live in `super::types`; the stored record in [`crate::state`].
//!
//! ---
//!
//! # Modeled contract for `ListProfiles`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice/smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json")
//! ```
//!
//! Lists one or more Kiro profiles that you have created.
//!
//! ## Input
//!
//! * `maxResults` (Integer) — The maximum number of results to return in one response.
//! * `nextToken` (Base64EncodedPaginationToken, len 1..2048, pattern
//!   ^(?:[A-Za-z0-9\+/\-_]{4})*(?:[A-Za-z0-9\+/\-_]{2}\=\=|[A-Za-z0-9\+/\-_]{3}\=)?$) — The
//!   token for the next page of results, from the previous response.
//!
//! ## Output
//!
//! * `nextToken` (Base64EncodedPaginationToken, len 1..2048, pattern
//!   ^(?:[A-Za-z0-9\+/\-_]{4})*(?:[A-Za-z0-9\+/\-_]{2}\=\=|[A-Za-z0-9\+/\-_]{3}\=)?$) — The
//!   token for the next page of results. Absent when there are no more results.
//! * `profiles` (ProfileList) **required** — The Kiro profiles in your AWS account.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You don't have sufficient access to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ThrottlingException` (HTTP 429) — The request was denied because of request throttling.
//! * `ValidationException` (HTTP 400) — The input fails to satisfy the constraints specified
//!   by the service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListProfilesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListProfilesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kiroadmin#ListProfiles")]
#[derive(Debug)]
pub enum ListProfilesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_profiles::ListProfilesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListProfilesError = crate::scaffolded::Scaffolded<ListProfilesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListProfilesErrorModeled> for ListProfilesError {
    fn from(modeled: ListProfilesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListProfiles` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListProfiles<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListProfiles<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListProfiles<Eng>
{
    type Input = ListProfilesInput;
    type Output = ListProfilesOutput;
    type Error = ListProfilesError;

    const NAME: &'static str = "ListProfiles";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_PROFILES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_PROFILES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListProfilesErrorModeled::InternalServerException(InternalServerException {
                message: crate::state::STORE_UNAVAILABLE.to_string(),
            })
        })?;
        let now = ::service_common::clock::now(&*self.engine);

        let mut store = state.lock();
        store.settle_due(now);

        let after = match input.next_token.as_deref() {
            Some(token) => match crate::state::decode_page_token(&store.page_token_key, token) {
                Some(cursor) => Some(cursor),
                None => {
                    return Err(ListProfilesErrorModeled::ValidationException(
                        crate::state::invalid_next_token(),
                    )
                    .into())
                }
            },
            None => None,
        };

        let (profiles, next_token) = store.page_profiles(
            after.as_deref(),
            crate::state::page_size(input.max_results),
        );
        Ok(ListProfilesOutput {
            profiles,
            next_token,
        })
    }
}
