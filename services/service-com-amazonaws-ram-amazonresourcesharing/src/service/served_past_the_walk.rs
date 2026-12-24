// SPDX-License-Identifier: CC0-1.0

//! Serving one operation of this service in FRONT of the framework's constraint walk.
//!
//! The walk that holds a request to the model's declared constraints is model-driven and
//! runs inside the framework's own deserialize -> validate -> handle -> serialize sequence,
//! before any handler is reached. Two things this service has to do therefore cannot be done
//! by a handler alone:
//!
//! * ADMIT a value the model declares out of bounds but the service serves — a documentation
//!   bound ([`super::unapplied_page_size_bound`]);
//! * STATE a refusal in words only the whole request can carry — a declaration named by its
//!   own `name` rather than by a member path ([`super::declared_parameter_type`]).
//!
//! Both are the same shape of answer: a request the walk refuses, and refuses for NOTHING
//! BUT a requirement that operation answers for itself, is read, handled and serialized by
//! the same three steps the framework's sequence runs, with the walk between the read and the
//! handler left out ([`service_common::past_the_walk`], the workspace's one way of doing it).
//! Every other request — including one that breaks any other modelled requirement — is handed
//! to the generated [`ErasedOperation::run`], which owns the full sequence and every modelled
//! error.
//!
//! Nothing is relaxed by standing here: which requirements an operation answers for itself is
//! the predicate each registration supplies, and a requirement not named there keeps the
//! refusal the walk raises for it.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::Violation;
use smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// One modelled operation served in front of the framework's constraint walk.
///
/// `answered_here` is asked of each violation the walk found; when it holds for every one of
/// them, the request is served past the walk, and otherwise the walk's own refusal stands.
pub(super) struct ServedPastTheWalk<O> {
    /// The operation this front stands in front of, already built from the shared engine.
    operation: O,
    /// Whether one violation is a requirement this operation answers for itself.
    answered_here: fn(&Violation) -> bool,
}

impl<O> ServedPastTheWalk<O> {
    /// Wrap one operation, already constructed from the shared engine, together with the
    /// requirements it answers for itself.
    pub(super) fn new(operation: O, answered_here: fn(&Violation) -> bool) -> Self {
        Self {
            operation,
            answered_here,
        }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for ServedPastTheWalk<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Judged in one call that reads, uses and drops the protocol: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await below
            // would make this future non-`Send`.
            if self.serves_past_the_walk(svc, req) {
                // `None` is a body that does not read as this operation's input at all,
                // which the framework's own sequence answers in this service's envelope.
                if let Some(served) = ::service_common::past_the_walk::served_past_the_walk(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    return served;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

impl<O: Operation> ServedPastTheWalk<O> {
    /// Whether the walk refuses `req` and everything it found is a requirement this operation
    /// answers for itself — the request the three steps above serve.
    ///
    /// The violations come from the framework's OWN deserializer and constraint walk, through
    /// the one shared judgement (`service_common::past_the_walk`), so this and the walk behind
    /// it cannot find a different set.
    fn serves_past_the_walk(&self, svc: &dyn Service, req: &RtRequest) -> bool {
        let protocol = svc.definition().protocol();
        ::service_common::past_the_walk::only_unapplied_requirements::<O>(
            protocol,
            req,
            self.answered_here,
        )
    }
}
