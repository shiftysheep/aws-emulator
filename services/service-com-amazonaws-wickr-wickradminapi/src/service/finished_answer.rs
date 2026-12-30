// SPDX-License-Identifier: CC0-1.0

//! Serving one modelled operation and FINISHING what it answered.
//!
//! Several of this service's wire facts are about the ANSWER rather than about the walk that
//! produced it: a refusal that names its error shape nowhere
//! ([`crate::service::untyped_refusal`]), one whose whole body is the sentence it states
//! ([`crate::service::sentence_body`]), and the response envelope every answer of this
//! service carries ([`crate::service::response_envelope`]). Each is a function from a
//! rendered response to the response this API serves, and each applies to ONE operation's
//! answers.
//!
//! [`FinishedOperation`] is the one seam that applies such a function. It owns no operation
//! and no routing: the operation it delegates to is the one the generated routing table
//! names for the request, resolved from the `svc` the framework passes into
//! [`ErasedOperation::run`], so the whole walk — deserialize, validate, handle, serialize —
//! and every status, code, message and body byte it answers with stay the framework's and the
//! handler's. This wrapper owns only the finishing step, which the service states per
//! operation ([`crate::service`]).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// How this service finishes one response: the rendered answer in, the answer the client
/// receives out.
///
/// A function POINTER rather than a boxed closure, so a service holds one of these per
/// operation with no allocation and no type parameter, and so the step is written at the one
/// place the service states its wire facts.
pub type Finish = fn(RtResponse) -> RtResponse;

/// Serves the modelled operation this service's routing table names for the request exactly
/// as the framework would, and finishes what it answered.
#[derive(Debug, Clone, Copy)]
pub struct FinishedOperation {
    /// The step applied to every response the fronted operation answers.
    finish: Finish,
}

impl FinishedOperation {
    /// The value a service holds for one operation, carrying that operation's finishing
    /// step. A service builds it in its constructor, because `Service::override_operation`
    /// hands back a borrow of it.
    #[must_use]
    pub const fn new(finish: Finish) -> Self {
        Self { finish }
    }
}

impl ErasedOperation for FinishedOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            let modeled = definition
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key));
            let answered = match modeled {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable through a `Service::override_operation` that claims a request
                // only when the routing table holds its key; answered as the framework
                // answers an unroutable request rather than guessed at.
                None => definition.routing_error_response(req),
            };
            (self.finish)(answered)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // This wrapper HOLDS no operation to delegate to: the one it serves is the entry the
        // generated routing table names for the request, resolved inside `run` from arguments
        // this method is not given. `None` is therefore the only transparent answer, and it is
        // the right one: the framework reads the MODELLED operation's own schemes first
        // (`vendor/smithy-server-runtime`'s router resolves them from the routing key and
        // falls back to the registered operation's only where the model names none), so the
        // operation this wrapper fronts decides, and nothing here can weaken it.
        None
    }
}
