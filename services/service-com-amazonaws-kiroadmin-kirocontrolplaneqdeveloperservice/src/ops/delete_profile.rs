// SPDX-License-Identifier: CC0-1.0

//! @op DeleteProfile
//!
//! Starts the removal of the stored profile named by `profileArn`.
//!
//! "Deletion is asynchronous: the profile status is `DELETING` until the profile is
//! removed", so the call moves the record into `DELETING` and the clock removes it;
//! a second delete while that is outstanding is a `ConflictException`, and one
//! after the record is gone is a `ResourceNotFoundException`.
//!
//! Shared types live in `super::types`; the stored record in [`crate::state`].
//!
//! ---
//!
//! # Modeled contract for `DeleteProfile`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice/smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json")
//! ```
//!
//! Deletes a Kiro profile, its subscriptions and credit pool, and, for a profile that uses
//! IAM Identity Center, the application that Kiro created for it. Deletion is asynchronous:
//! the profile status is `DELETING` until the profile is removed or `DELETE_FAILED`.
//!
//! ## Input
//!
//! * `profileArn` (ProfileArn, len 0..950, pattern
//!   ^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):[-.a-z0-9]{1,63}:\d{12}:profile\/([a-zA-Z0-9]{12}|[a-z0-9]{24})$)
//!   **required** — The Amazon Resource Name (ARN) of the profile to delete.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You don't have sufficient access to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the
//!   resource.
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
// `DeleteProfileError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteProfileError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kiroadmin#DeleteProfile")]
#[derive(Debug)]
pub enum DeleteProfileErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_profile::DeleteProfileError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteProfileError = crate::scaffolded::Scaffolded<DeleteProfileErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteProfileErrorModeled> for DeleteProfileError {
    fn from(modeled: DeleteProfileErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteProfile` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteProfile<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteProfile<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteProfile<Eng>
{
    type Input = DeleteProfileInput;
    type Output = DeleteProfileOutput;
    type Error = DeleteProfileError;

    const NAME: &'static str = "DeleteProfile";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_PROFILE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_PROFILE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            DeleteProfileErrorModeled::InternalServerException(InternalServerException {
                message: crate::state::STORE_UNAVAILABLE.to_string(),
            })
        })?;
        let now = ::service_common::clock::now(&*self.engine);

        let mut store = state.lock();
        store.settle_due(now);

        let Some(record) = store.profiles.get_mut(&input.profile_arn) else {
            return Err(DeleteProfileErrorModeled::ResourceNotFoundException(
                crate::state::profile_not_found(&input.profile_arn),
            )
            .into());
        };
        if !record.is_settled() {
            return Err(DeleteProfileErrorModeled::ConflictException(
                crate::state::profile_not_settled(&input.profile_arn, &record.status),
            )
            .into());
        }

        record.start_transition(crate::state::PROFILE_STATUS_DELETING, now);

        Ok(DeleteProfileOutput {})
    }
}
