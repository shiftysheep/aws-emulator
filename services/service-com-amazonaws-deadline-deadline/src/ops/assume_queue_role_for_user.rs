// SPDX-License-Identifier: CC0-1.0

//! @op AssumeQueueRoleForUser
//!
//! "Allows a user to assume a role for a queue" — the credentials a client works a queue with
//! on behalf of the person calling. Three facts decide the answer, all read from stored state:
//!
//! * what the credentials ARE is a session of the queue's own `roleArn`, minted through the
//!   token service's role-session mint ([`crate::state::vend_role_session`]), so a request
//!   signed with them is resolved as that role everywhere. The session carries the role's own
//!   permissions UNCAPPED — this operation documents no narrower credential, unlike the
//!   read-role sibling whose permissions are "scoped down to have read-only access" — so what
//!   the holder may do is exactly what the queue role allows;
//! * WHO holds it is not the caller: the session is recorded under the QUEUE's own id, so two
//!   users vending the same queue's role hold two credentials of one principal, and the
//!   holder's `sts:GetCallerIdentity` reports `assumed-role/<queue role>/<queue id>` — the same
//!   session name the read-role sibling records, because the request names no holder of its
//!   own;
//! * a queue created without a role has none to vend, and this response's `credentials` member
//!   is `@required` — unlike the worker variant's, which is optional for exactly that case — so
//!   such a queue is refused the modelled 400 ([`crate::state::queue_has_no_role`]) rather than
//!   answered 200 carrying nothing.
//!
//! Vending a session of the queue's role means ASSUMING that role, so a role whose own trust
//! policy does not let this service assume it for the queue's FARM is refused the modelled 403
//! instead ([`crate::state::assume_role_refusal`]), and nothing is minted.
//!
//! The queue is reached only through its farm, exactly as the model's path nests it, so each
//! level the request names and this service does not hold is a 404 naming that level.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `AssumeQueueRoleForUser`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json")
//! ```
//!
//! Allows a user to assume a role for a queue.
//!
//! ## Input
//!
//! * `farmId` (FarmId, pattern ^farm-[0-9a-f]{32}$) **required** — The farm ID of the queue
//!   that the user assumes the role for.
//! * `queueId` (QueueId, pattern ^queue-[0-9a-f]{32}$) **required** — The queue ID of the
//!   queue that the user assumes the role for.
//!
//! ## Output
//!
//! * `credentials` (AwsCredentials) **required** — The credentials for the queue role that a
//!   user has access to.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You don't have permission to perform the action.
//! * `InternalServerErrorException` (HTTP 500) — Deadline Cloud can't process your request
//!   right now. Try again later.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource can't be found.
//! * `ThrottlingException` (HTTP 429) — Your request exceeded a request rate quota.
//! * `ValidationException` (HTTP 400) — The request isn't valid. This can occur if your
//!   request contains malformed JSON or unsupported characters.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `AssumeQueueRoleForUserError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-deadline-deadline.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `AssumeQueueRoleForUserError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.deadline#AssumeQueueRoleForUser")]
#[derive(Debug)]
pub enum AssumeQueueRoleForUserErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerErrorException(InternalServerErrorException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::assume_queue_role_for_user::AssumeQueueRoleForUserError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type AssumeQueueRoleForUserError = crate::scaffolded::Scaffolded<AssumeQueueRoleForUserErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<AssumeQueueRoleForUserErrorModeled> for AssumeQueueRoleForUserError {
    fn from(modeled: AssumeQueueRoleForUserErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `AssumeQueueRoleForUser` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct AssumeQueueRoleForUser<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> AssumeQueueRoleForUser<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for AssumeQueueRoleForUser<Eng>
{
    type Input = AssumeQueueRoleForUserInput;
    type Output = AssumeQueueRoleForUserOutput;
    type Error = AssumeQueueRoleForUserError;

    const NAME: &'static str = "AssumeQueueRoleForUser";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::ASSUME_QUEUE_ROLE_FOR_USER_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::ASSUME_QUEUE_ROLE_FOR_USER_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                AssumeQueueRoleForUserErrorModeled::InternalServerErrorException(
                    crate::state::state_unavailable(),
                )
                .into(),
            );
        };

        // Which role is to be vended is the whole of what this call reads: the store guard is
        // given up before the token service's own stores are reached (see
        // [`crate::state::vend_role_session`]).
        let role_arn = {
            let store = state.lock();
            // The queue is reached only through its farm, so both levels the path names are
            // reported as themselves.
            if store.farm(&input.farm_id).is_none() {
                return Err(AssumeQueueRoleForUserErrorModeled::ResourceNotFoundException(
                    crate::state::not_found(crate::state::RESOURCE_TYPE_FARM, &input.farm_id),
                )
                .into());
            }
            let Some(queue) = store.queue(&input.farm_id, &input.queue_id) else {
                return Err(AssumeQueueRoleForUserErrorModeled::ResourceNotFoundException(
                    crate::state::not_found(crate::state::RESOURCE_TYPE_QUEUE, &input.queue_id),
                )
                .into());
            };
            queue.role_arn.clone()
        };

        // A queue with no role has no credentials to vend, and `credentials` is a `@required`
        // member of this response: there is no answer this operation can give carrying none.
        let Some(role_arn) = role_arn else {
            return Err(AssumeQueueRoleForUserErrorModeled::ValidationException(
                crate::state::queue_has_no_role(),
            )
            .into());
        };

        // Vending a session of that role means ASSUMING it, so the role's own trust policy
        // decides whether this service may: the assume is made for the farm the queue belongs
        // to ([`crate::state::assume_role_refusal`]), which is the resource a trust policy
        // scopes its grant to. Read with this service's store guard given up, because it
        // reaches IAM's store.
        let farm_arn = crate::state::farm_arn(
            &crate::state::request_region(ctx.parts()),
            &input.farm_id,
        );
        if let Some(refusal) =
            crate::state::assume_role_refusal(&*self.engine, &role_arn, &farm_arn)
        {
            return Err(AssumeQueueRoleForUserErrorModeled::AccessDeniedException(refusal).into());
        }

        // The session is named after the queue whose role it is — the request names no other
        // holder — and nothing narrows it: this operation documents no scope-down, so the
        // session keeps the queue role's own permissions and a call signed with it is decided
        // by that role's policies alone.
        let credentials = crate::state::vend_role_session(
            &*self.engine,
            ctx.credential_store(),
            ::std::time::SystemTime::now(),
            &role_arn,
            &input.queue_id,
        )
        .ok_or_else(|| {
            AssumeQueueRoleForUserError::from(
                AssumeQueueRoleForUserErrorModeled::InternalServerErrorException(
                    crate::state::state_unavailable(),
                ),
            )
        })?;

        Ok(AssumeQueueRoleForUserOutput { credentials })
    }
}
