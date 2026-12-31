// SPDX-License-Identifier: CC0-1.0

//! How this API turns down a request BODY it will not read.
//!
//! # What the wire shows
//!
//! This API validates a request's JSON body against the operation's modelled input at a
//! layer AHEAD of the code that owns its modelled errors, and turns it down there: HTTP 400
//! with the error code [`::service_common::front_door::BAD_REQUEST_EXCEPTION`] — a shape this
//! service's model does not declare, which is what tells a client that the layer in front of
//! the service answered — and the one fixed sentence
//! [`::service_common::front_door::INVALID_REQUEST_BODY`], which names neither the member
//! that failed nor the value it carried. The recorded wire shows it for a body member outside
//! its declared `@length` and for one outside the value set of the enum it targets, so what
//! the layer judges is the body against the model, not any one member.
//!
//! A value bound to the request URI — a `@httpLabel`, a `@httpQuery` — is NOT a body
//! rejection: those this service refuses itself, as the modelled validation error naming what
//! failed ([`crate::service::EmulatedService::override_refusal`]) or, for a path label that is
//! a resource id, as that label's own refusal ([`crate::service::resolved_id_label`]).
//!
//! # What this seam decides, and what it does not
//!
//! The split between the two halves is read off each operation's own input schema, which is
//! why it cannot live in a service-level refusal seam: that seam is handed the violations
//! alone, with no operation to place them against. The rule, the walk that finds the
//! violations and the response the layer answers are all
//! [`::service_common::front_door`]'s — the one place in this workspace that states this
//! layer — so this file holds only the wiring: which operation is behind the door and how this
//! service finishes what the door answers (every response of this service carries the envelope
//! [`crate::service::response_envelope`] states).
//!
//! A request whose body the model accepts is delegated to the operation behind the door
//! untouched, so the whole framework sequence — deserialize, validate, handle, serialize —
//! and every byte it answers stay the framework's and the handler's.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service, Violation,
};

use crate::service::finished_answer::Finish;
use crate::service::resolved_id_label::record_refusal;

/// The status the body layer turns a request down with: the status every protocol renders a
/// constraint failure at.
const INVALID_BODY_STATUS: u16 = 400;

/// The violations of ONE operation's request body, as a function pointer.
///
/// The walk itself is generic in the operation (it needs that operation's input schema and the
/// read that builds its input), but nothing else about this door is, so the generic half
/// travels as a pointer: the door's own body is ONE copy rather than one per operation it
/// fronts.
type BodyViolations = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// One modelled operation, served behind this API's request-body layer.
///
/// Holds the operation it delegates to erased, because what it does with it is `run` it, and
/// the per-operation half of the body walk as a pointer; so one value of this type serves any
/// operation and the type names none.
pub struct RequestBodyDoor {
    /// What serves a request the door admits — for every operation of this service the
    /// wrapper its answers are served through, which runs the entry the generated routing
    /// table built from the shared engine. There is therefore no second instance of any
    /// operation and no second store.
    inner: Box<dyn ErasedOperation>,
    /// The body half of the modelled violations of this operation's request.
    body_violations: BodyViolations,
    /// The operation's modelled name, for the telemetry row a refusal answered outside the
    /// framework sequence would otherwise be a hole in.
    operation: &'static str,
    /// How the fronted operation's answers are finished — the same step its own answers get,
    /// so a refusal taken here is indistinguishable in form from one its handler takes.
    finish: Finish,
}

impl RequestBodyDoor {
    /// The door in front of `Op`, delegating to `inner`.
    pub fn serving<Op: Operation>(inner: Box<dyn ErasedOperation>, finish: Finish) -> Self {
        Self {
            inner,
            body_violations: ::service_common::front_door::body_violations::<Op>,
            operation: Op::NAME,
            finish,
        }
    }

    /// This door's answer to `req`, or `None` when its body breaks nothing the model
    /// declares — in which case the operation behind it is served.
    ///
    /// Computed outside the future the door hands back, because the service definition the
    /// answer is rendered through is not `Sync`: holding it across an await would make that
    /// future non-`Send`.
    fn refusal(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        let started = ::std::time::Instant::now();
        let protocol = svc.definition().wire_protocol(req).protocol();
        let refused = (self.body_violations)(protocol, req);
        if refused.is_empty() {
            return None;
        }
        let response = ::service_common::front_door::rejection(svc, req, refused);
        record_refusal(
            ctx,
            self.operation,
            started.elapsed(),
            INVALID_BODY_STATUS,
            ::service_common::front_door::BAD_REQUEST_EXCEPTION,
        );
        Some((self.finish)(response))
    }
}

impl ErasedOperation for RequestBodyDoor {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        match self.refusal(svc, req, ctx) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.inner.run(svc, req, ctx),
        }
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // Transparent, exactly as `run` is: wrapping an operation must not change which
        // schemes sign it.
        self.inner.auth_schemes()
    }
}
