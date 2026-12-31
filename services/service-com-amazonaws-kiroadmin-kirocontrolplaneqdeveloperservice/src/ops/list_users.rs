// SPDX-License-Identifier: CC0-1.0

//! @op ListUsers
//!
//! Reports the users the identity provider connected to the stored profile has
//! provisioned, read out of that profile's own user set, one page at a time in
//! `userId` order.
//!
//! A `profileArn` naming no stored profile is a `ResourceNotFoundException`, not an
//! empty success: the listing resolves the profile before reporting its users.
//! Nothing provisions a user into a profile yet — the identity provider does that
//! over SCIM — so a freshly created profile reports none, which is the set it holds.
//!
//! Shared types live in `super::types`; the stored record in [`crate::state`].
//!
//! ---
//!
//! # Modeled contract for `ListUsers`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice/smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json")
//! ```
//!
//! Lists the users in the external identity provider connected to your Kiro profile. For
//! profiles that use IAM Identity Center, use the Identity Store ListUsers operation
//! instead.
//!
//! ## Input
//!
//! * `maxResults` (Integer) — The maximum number of results to return in one response. The
//!   response can contain fewer results even when more are available; use `nextToken` to get
//!   them.
//! * `nextToken` (Base64EncodedPaginationToken, len 1..2048, pattern
//!   ^(?:[A-Za-z0-9\+/\-_]{4})*(?:[A-Za-z0-9\+/\-_]{2}\=\=|[A-Za-z0-9\+/\-_]{3}\=)?$) — The
//!   token for the next page of results, from the `nextToken` of a previous response.
//! * `profileArn` (ProfileArn, len 0..950, pattern
//!   ^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):[-.a-z0-9]{1,63}:\d{12}:profile\/([a-zA-Z0-9]{12}|[a-z0-9]{24})$)
//!   **required** — The Amazon Resource Name (ARN) of your Kiro profile.
//!
//! ## Output
//!
//! * `nextToken` (Base64EncodedPaginationToken, len 1..2048, pattern
//!   ^(?:[A-Za-z0-9\+/\-_]{4})*(?:[A-Za-z0-9\+/\-_]{2}\=\=|[A-Za-z0-9\+/\-_]{3}\=)?$) — The
//!   token to use in a later request to get the next page of results. Absent when there are
//!   no more results.
//! * `users` (Users) **required** — The users in the external identity provider that is
//!   connected to the specified Kiro profile.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You don't have sufficient access to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource doesn't exist.
//! * `ThrottlingException` (HTTP 429) — The request was denied because of request throttling.
//! * `ValidationException` (HTTP 400) — The input fails to satisfy the constraints specified
//!   by the service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListUsersError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListUsersError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kiroadmin#ListUsers")]
#[derive(Debug)]
pub enum ListUsersErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_users::ListUsersError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListUsersError = crate::scaffolded::Scaffolded<ListUsersErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListUsersErrorModeled> for ListUsersError {
    fn from(modeled: ListUsersErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListUsers` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListUsers<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListUsers<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListUsers<Eng>
{
    type Input = ListUsersInput;
    type Output = ListUsersOutput;
    type Error = ListUsersError;

    const NAME: &'static str = "ListUsers";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_USERS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_USERS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListUsersErrorModeled::InternalServerException(InternalServerException {
                message: crate::state::STORE_UNAVAILABLE.to_string(),
            })
        })?;
        let now = ::service_common::clock::now(&*self.engine);

        let mut store = state.lock();
        store.settle_due(now);
        // Copied off the store before the record is borrowed: the key is the
        // store's, not the profile's, so both listings issue tokens the other
        // cannot read.
        let token_key = store.page_token_key;

        let Some(record) = store.profiles.get(&input.profile_arn) else {
            return Err(ListUsersErrorModeled::ResourceNotFoundException(
                crate::state::profile_not_found(&input.profile_arn),
            )
            .into());
        };

        let after = match input.next_token.as_deref() {
            Some(token) => match crate::state::decode_page_token(&token_key, token) {
                Some(cursor) => Some(cursor),
                None => {
                    return Err(ListUsersErrorModeled::ValidationException(
                        crate::state::invalid_next_token(),
                    )
                    .into())
                }
            },
            None => None,
        };

        let (users, next_token) = record.page_users(
            &token_key,
            after.as_deref(),
            crate::state::page_size(input.max_results),
        );
        Ok(ListUsersOutput { users, next_token })
    }
}
