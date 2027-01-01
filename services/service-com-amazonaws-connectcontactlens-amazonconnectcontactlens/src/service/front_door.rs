// SPDX-License-Identifier: CC0-1.0

//! The stages every request to this service passes before the operation it names is
//! dispatched, in the order Amazon Connect's front door takes them.
//!
//! A request to Contact Lens is answered by three decisions before any handler reads stored
//! state, and which of them answers decides the code the caller sees:
//!
//! 1. **the address** — the identifiers the request names are resolved to the resource the
//!    call addresses: the `InstanceId` to an Amazon Connect instance ([`super::instance_id`])
//!    and the `ContactId` to a contact under it ([`super::contact_id`]); one that no resource
//!    of its type can be addressed by resolves to nothing and the call is refused
//!    `UnauthorizedException` / "Unauthorized" ([`super::unauthorized`]). This runs AHEAD of
//!    the body's own `@length` / `@pattern` clauses, which is why a whitespace-only
//!    `InstanceId` and a `ContactId` longer than a contact identifier are refusals of this
//!    stage rather than complaints about those members. An identifier the request does NOT
//!    name has nothing to resolve and is left to stage 3, which states the absent `@required`
//!    member;
//! 2. **the caller** — IAM's decision about the action on the contact the request addresses
//!    ([`super::authorization`]); a denied caller is refused `AccessDeniedException` (HTTP
//!    403) and told nothing about the contact, so the ordering AWS guarantees — authorize,
//!    then look up — holds;
//! 3. **the body** — the modelled input constraints, refused as the modelled
//!    `InvalidRequestException` (HTTP 400) with the finding list AWS's body validator states
//!    ([`super::invalid_request`]).
//!
//! Everything a request clears is served by the operation itself, which owns
//! deserialize -> validate -> handle -> serialize, its own telemetry and every modelled
//! error; the session lookup and its `ResourceNotFoundException` are its handler's and stay
//! there. A request this layer refuses never reaches it, so it reads nothing and reports
//! nothing. The ONE requirement Contact Lens does not apply on the wire is answered here as
//! well, by serving the request past that sequence's constraint walk
//! ([`super::unapplied_condition_list_cap`]) — the only layer that can, since the walk runs
//! ahead of every handler.
//!
//! What the answer carries on the way out is this layer's too: every error answer of this
//! service states two members beside the sentence that no shape of the model declares — the
//! status it is carried on and the class it is of ([`super::error_envelope`]) — and a not-found
//! answer names the resource the REQUEST addressed beside them
//! ([`super::not_found_envelope`]), which is readable only where the request is still in hand.
//!
//! The wrapper carries the operation — which names the action, pins the input schema the
//! body is judged against, serves what the stages clear and is what a request served past the
//! walk is handled by — and a handle on the ONE shared engine, which is what the caller's
//! identity and its policies are read through, and which that operation was built from, so
//! there is no second store.
//!
//! ## Why the shared front-door wrapper does not serve this door
//!
//! [`::service_common::front_door::FrontDoor`] wraps an operation for the services whose
//! body rejection is the OTHER dialect — one `BadRequestException` with a fixed sentence, or
//! a `BodyWording` over the violations — and it has no stage ahead of the body at all. Two
//! things this door needs are outside it: the two stages that answer BEFORE the body (an
//! identity-stage refusal on its own status, and a decision that needs the engine the shared
//! wrapper does not hold), and a body finding that depends on which members the request
//! CARRIED, which a `BodyWording` cannot see because it is handed the violations alone. The
//! shared module's own collecting walk IS reused, through [`super::invalid_request`], as are
//! every sentence of its message, the IAM decision behind stage 2, the two steps of serving a
//! request past the walk ([`::service_common::past_the_walk`]) and the write of a member only
//! this service knows ([`::service_common::error_detail_member`]).
//!
//! The MECHANICS below — a wrapper carrying the operation and the engine — are the shape
//! `Gated<Op, Eng>` in
//! `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/service/authorization.rs`
//! already has, and they carry no IAM or STS dependency. The right home for them is
//! `service-common`, as a wrapper taking its stages as a parameter, with that service and
//! this one migrated onto it; that is a change to appsync's crate and its suite as much as to
//! this one, so it is left to the change that owns both rather than widened into this fix.

use std::sync::Arc;
use std::time::Instant;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
};

use super::{
    authorization, contact_id, error_envelope, instance_id, invalid_request, not_found_envelope,
    unauthorized,
};

/// One modelled operation, served behind the three stages above.
///
/// Carries the operation ITSELF rather than its type alone: the body stage may answer that the
/// request is to be served PAST the framework's constraint walk (see
/// [`super::unapplied_condition_list_cap`]), which is the operation's own `handle` called
/// without that walk in front of it. The instance is built from the SAME shared engine as
/// every other reader of this service's state, so what it reads and what the generated
/// routing table's own instance would read is one store.
pub(super) struct FrontDoor<Op, Eng> {
    operation: Op,
    engine: Arc<Eng>,
}

impl<Op, Eng> FrontDoor<Op, Eng> {
    /// Wrap one operation, judged against the identities and policies held in `engine`.
    pub(super) fn new(operation: Op, engine: Arc<Eng>) -> Self {
        Self { operation, engine }
    }
}

/// A refusal one stage answered with, and the wire error code it carries — which is what
/// classifies the row the refusal is recorded under.
struct Refusal {
    response: RtResponse,
    code: &'static str,
}

impl<Op: Operation + ErasedOperation, Eng: Send + Sync + 'static> ErasedOperation
    for FrontDoor<Op, Eng>
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = Instant::now();
            // The ONE reading of the request's body in this layer: the three stages each need
            // a member of it, and so does the envelope this service's not-found answer carries
            // ([`not_found_envelope`]), which is stated over whatever was answered below.
            let members = body_members(req);
            // Scoped so the borrowed `&dyn ErasedServiceDefinition` — which is not `Sync`,
            // while this future is — is dropped before the await below. The protocol itself
            // is.
            let stage = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                self.stage(protocol, req, ctx, members.as_ref())
            };
            let answered = match stage {
                Stage::Refused(refusal) => {
                    // The row the framework sequence would have recorded for this request, so a
                    // refused one is not a hole in the telemetry series.
                    record_refusal::<Op>(ctx, started.elapsed(), &refusal);
                    refusal.response
                }
                // Served by the operation's own deserialize -> validate -> handle -> serialize
                // sequence, which owns its telemetry and every modelled error.
                Stage::TheFrameworksWalk => self.operation.run(svc, req, ctx).await,
                // The same sequence with the walk left out, for the one requirement this
                // service does not apply. A body that does not READ as the input names no
                // value to handle, so such a request is left to the sequence itself.
                Stage::PastTheWalk => {
                    match ::service_common::past_the_walk::served_past_the_walk(
                        &self.operation,
                        svc,
                        req,
                        ctx,
                    )
                    .await
                    {
                        Some(response) => response,
                        None => self.operation.run(svc, req, ctx).await,
                    }
                }
            };
            // What this service's error answers carry beside the sentence, over whatever
            // answered above: the status and the class on every modelled failure, and the
            // addressed resource on a not-found. Every other answer is returned byte for byte.
            let answered = error_envelope::with_error_envelope(answered);
            not_found_envelope::with_not_found_envelope(answered, members.as_ref())
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the MODEL says
        // for the operation it names, so the schemes answered here are the wrapped operation's
        // OWN. Wrapping is what makes this delegation load-bearing — the runtime resolves a
        // request's authentication requirement by asking the value the routing table holds,
        // which is this wrapper, so answering anything of its own would decide authentication
        // for an operation it only stands in front of.
        ErasedOperation::auth_schemes(&self.operation)
    }
}

/// Which of the three ways this layer serves one request.
enum Stage {
    /// Refused by one of the stages, with the row it is recorded under.
    Refused(Refusal),
    /// Served by the framework's own sequence behind this layer.
    TheFrameworksWalk,
    /// Served past that sequence's constraint walk
    /// ([`invalid_request::BodyStage::PastTheWalk`]).
    PastTheWalk,
}

impl<Op: Operation, Eng: Send + Sync + 'static> FrontDoor<Op, Eng> {
    /// How this request leaves the three stages: refused by the first one that refuses it, or
    /// served. The order is the module's: the instance, then the caller, then the body.
    fn stage(
        &self,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
        members: Option<&::serde_json::Map<String, ::serde_json::Value>>,
    ) -> Stage {
        // The stage is about the identifiers the request NAMES: one it does not name at all
        // has nothing to resolve, and the member it left out is the body stage's own refusal
        // (`InstanceId` and `ContactId` are both `@required`), so such a request is passed
        // through rather than answered here.
        let unresolvable = instance_id::named_instance(members)
            .is_some_and(|named| !instance_id::resolves_to_instance(named))
            || contact_id::named_contact(members)
                .is_some_and(|named| !contact_id::resolves_to_contact(named));
        if unresolvable {
            return Stage::Refused(Refusal {
                response: unauthorized::unauthorized_response(),
                code: unauthorized::UNAUTHORIZED_CODE,
            });
        }
        let resource = authorization::judged_resource(ctx, members);
        if let Err(denial) = authorization::authorize(&*self.engine, ctx, Op::NAME, &resource) {
            return Stage::Refused(Refusal {
                response: authorization::refusal_response(protocol, &denial),
                code: authorization::ACCESS_DENIED_CODE,
            });
        }
        match invalid_request::judged::<Op>(protocol, req, members) {
            invalid_request::BodyStage::Refused(response) => Stage::Refused(Refusal {
                response: *response,
                code: invalid_request::INVALID_REQUEST_CODE,
            }),
            invalid_request::BodyStage::TheFrameworksWalk => Stage::TheFrameworksWalk,
            invalid_request::BodyStage::PastTheWalk => Stage::PastTheWalk,
        }
    }
}

/// The members the request's JSON body carries, or `None` for a request with no readable
/// body — one the codec cannot make an object of, which the framework's own walk refuses.
///
/// Read HERE and nowhere else in this layer: each stage is handed what this found, so no two
/// of them can disagree about what the request said and the body is read once per request
/// rather than once per stage.
pub(super) fn body_members(
    req: &RtRequest,
) -> Option<::serde_json::Map<String, ::serde_json::Value>> {
    match ::serde_json::from_slice(req.body().bytes()?) {
        Ok(::serde_json::Value::Object(members)) => Some(members),
        _ => None,
    }
}

/// The string member `member` of the request's body, when it carries one.
pub(super) fn named<'members>(
    members: Option<&'members ::serde_json::Map<String, ::serde_json::Value>>,
    member: &str,
) -> Option<&'members str> {
    members?.get(member)?.as_str()
}

/// Record the refusal answered above as the operation row the framework sequence would have
/// recorded, so a request refused by this layer is not a hole in the telemetry series: the
/// same classification (from the refusal's status and error code), the same folded handle
/// (this service's signing name and the operation's own name), and the same already-sanitized
/// request metadata. Everything is gated on a client collecting, exactly as the framework
/// gates it.
fn record_refusal<Op: Operation>(
    ctx: &OperationContext<'_>,
    latency: ::std::time::Duration,
    refusal: &Refusal,
) {
    if !::emulator_telemetry::recording_active() {
        return;
    }
    let handle =
        ::emulator_telemetry::OperationHandle::folded(ctx.identity().signing_name_static(), Op::NAME);
    ::emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(::emulator_telemetry::OperationFailure::classify(
            refusal.response.status().as_u16(),
            refusal.code,
        )),
        ::smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers)
            .into_metadata(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This layer, built the way [`super::super::EmulatedService::new`] builds it: the one
    /// modelled operation of this service, behind the stages, on one shared engine.
    fn front_door() -> FrontDoor<
        crate::ops::list_realtime_contact_analysis_segments::ListRealtimeContactAnalysisSegments<
            ::engine::InMemoryEngine,
        >,
        ::engine::InMemoryEngine,
    > {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        FrontDoor::new(
            crate::ops::list_realtime_contact_analysis_segments::ListRealtimeContactAnalysisSegments::new(
                Arc::clone(&engine),
            ),
            engine,
        )
    }

    /// RULE: wrapping an operation must not change which schemes sign it — the schemes this
    /// layer answers are the wrapped operation's own, which are the MODEL's.
    ///
    /// The runtime resolves a request's authentication requirement from the value the routing
    /// table holds, which is this wrapper, so a wrapper answering schemes of its own would
    /// decide authentication for an operation it only stands in front of.
    #[test]
    fn the_layer_answers_the_wrapped_operations_own_auth_schemes() {
        let door = front_door();
        let modelled = ErasedOperation::auth_schemes(
            &crate::ops::list_realtime_contact_analysis_segments::ListRealtimeContactAnalysisSegments::new(
                Arc::new(::engine::InMemoryEngine::new()),
            ),
        );
        assert_eq!(
            ErasedOperation::auth_schemes(&door),
            modelled,
            "expected the wrapped operation's own schemes {modelled:?}, got {:?}",
            ErasedOperation::auth_schemes(&door)
        );
        assert!(
            modelled.is_some_and(|schemes| !schemes.is_empty()),
            "case \"the modelled schemes\": this operation is signed, so the layer must answer \
             at least one scheme, got {modelled:?}"
        );
    }
}
