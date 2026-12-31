// SPDX-License-Identifier: CC0-1.0

//! @op UpdateProfile
//!
//! Writes the members the request carries into the stored profile, leaving every
//! member it omits as it was stored, and answers with the ARN of the profile it
//! wrote.
//!
//! "The update is asynchronous: the profile status is `UPDATING` until the update
//! finishes, and then `ACTIVE`", so the write puts the profile into `UPDATING` and
//! the clock settles it; a profile whose previous transition has not finished is a
//! `ConflictException` rather than a second overlapping update.
//!
//! Shared types live in `super::types`; the stored record in [`crate::state`].
//!
//! ---
//!
//! # Modeled contract for `UpdateProfile`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice/smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json")
//! ```
//!
//! Updates the name, description, code reference configuration, or encryption key of a Kiro
//! profile. The update is asynchronous: the profile status is `UPDATING` until the update
//! finishes, and then `ACTIVE`.
//!
//! ## Input
//!
//! * `description` (ProfileDescription, len 1..256, pattern ^[\sa-zA-Z0-9_-]*$) — The new
//!   description of the profile. If you don't specify a description, the profile keeps its
//!   current description.
//! * `kmsKeyArn` (ResourceArn, len 0..1224, pattern
//!   ^arn:([-.a-z0-9]{1,63}:){2}([-.a-z0-9]{0,63}:){2}([a-zA-Z0-9-_:/]){1,1023}$) — The
//!   Amazon Resource Name (ARN) of a customer managed AWS KMS key that Kiro uses to encrypt
//!   the profile's data. Specify a key ARN, not a key ID, alias name, or alias ARN. If you
//!   don't specify a key, Kiro uses an AWS owned key, even if the profile currently uses a
//!   customer managed key. To keep using a customer managed key, specify its ARN in every
//!   UpdateProfile request.
//! * `profileArn` (ProfileArn, len 0..950, pattern
//!   ^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):[-.a-z0-9]{1,63}:\d{12}:profile\/([a-zA-Z0-9]{12}|[a-z0-9]{24})$)
//!   **required** — The Amazon Resource Name (ARN) of the profile to update.
//! * `profileName` (ProfileName, len 1..100, pattern ^[a-zA-Z][a-zA-Z0-9_-]*$) — The new name
//!   of the profile. If you don't specify a name, the profile keeps its current name.
//! * `referenceTrackerConfiguration` (ReferenceTrackerConfiguration) — The new configuration
//!   for code suggestions that match publicly available code. If you don't specify it, the
//!   profile keeps its current configuration.
//!
//! ## Output
//!
//! * `profileArn` (ProfileArn, len 0..950, pattern
//!   ^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):[-.a-z0-9]{1,63}:\d{12}:profile\/([a-zA-Z0-9]{12}|[a-z0-9]{24})$)
//!   **required** — The Amazon Resource Name (ARN) of the profile.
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
// `UpdateProfileError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateProfileError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kiroadmin#UpdateProfile")]
#[derive(Debug)]
pub enum UpdateProfileErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_profile::UpdateProfileError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateProfileError = crate::scaffolded::Scaffolded<UpdateProfileErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateProfileErrorModeled> for UpdateProfileError {
    fn from(modeled: UpdateProfileErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateProfile` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateProfile<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateProfile<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateProfile<Eng>
{
    type Input = UpdateProfileInput;
    type Output = UpdateProfileOutput;
    type Error = UpdateProfileError;

    const NAME: &'static str = "UpdateProfile";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_PROFILE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_PROFILE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            UpdateProfileErrorModeled::InternalServerException(InternalServerException {
                message: crate::state::STORE_UNAVAILABLE.to_string(),
            })
        })?;
        let now = ::service_common::clock::now(&*self.engine);

        let UpdateProfileInput {
            profile_arn,
            profile_name,
            description,
            reference_tracker_configuration,
            kms_key_arn,
        } = input;

        let mut store = state.lock();
        store.settle_due(now);

        let Some(record) = store.profiles.get_mut(&profile_arn) else {
            return Err(UpdateProfileErrorModeled::ResourceNotFoundException(
                crate::state::profile_not_found(&profile_arn),
            )
            .into());
        };
        if !record.is_settled() {
            return Err(UpdateProfileErrorModeled::ConflictException(
                crate::state::profile_not_settled(&profile_arn, &record.status),
            )
            .into());
        }

        record.apply_update(
            profile_name,
            description,
            reference_tracker_configuration,
            kms_key_arn,
        );
        record.start_transition(crate::state::PROFILE_STATUS_UPDATING, now);

        Ok(UpdateProfileOutput {
            profile_arn: record.arn.clone(),
        })
    }
}
