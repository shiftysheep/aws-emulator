// SPDX-License-Identifier: CC0-1.0

//! Every rule of this route's published contract that ONE request broke, stated together.
//!
//! RULE: a request is judged against the whole published contract of the route it
//! addresses — every `@required` member it supplied nothing for AND the modelled
//! constraints of the values it DID supply — and refused for all of them in one envelope,
//! whichever of the two classes it broke first.
//!
//! Why the framework's own sequence cannot state that: absence is raised while a request is
//! READ and a value outside a declared bound while the BUILT input is walked, and the
//! generated deserializer returns at the FIRST `@required` member it cannot fill. So a
//! request that left two members out, or that left one out beside a value outside its
//! bound, reaches the refusal seam describing ONE of them — and that seam
//! ([`smithy_server_runtime::Service::override_refusal`]) is handed the violations alone,
//! with the request out of reach, so the rest cannot be found there. A caller told about
//! one of two broken rules fixes it, re-sends and is refused again for the other.
//!
//! This is the gate that closes it, in front of this service's one operation: it asks the
//! tree's own re-reading walk ([`service_common::unstated_members`]) for every member the
//! request left unstated and for every value the request DID send that is outside its
//! member's constraints, and hands a request hiding nothing behind the first absence
//! straight to the layers behind it. Nothing of the model is restated here: which members
//! the input requires, which values a constraint admits, how a position is spelled and what
//! a clause says are the generated deserializer's, the framework's constraint walk's and
//! this service's own refusal wording throughout.
//!
//! It sits INSIDE the reading of a query-bound timestamp
//! (`service_common::query_timestamps`), so the instant the client named is the one these
//! walks read, and OUTSIDE the layer that quotes a refused value
//! (`service_common::quoted_refusals`), so a request this gate does not refuse keeps that
//! layer's clause exactly as it is today. The values these clauses quote are the bytes the
//! caller sent, restored by the same shared walk that layer restores them with
//! (`service_common::validation`'s submitted echoes), so a clause stated here and one
//! stated there cannot differ.

use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, ServerHttpProtocol, Service,
    Violation,
};

/// One modelled operation, served so a request that broke SEVERAL of its input's rules is
/// refused with a clause for each of them.
///
/// Holds the layer behind it erased, and the operation whose input the request is judged
/// against as a TYPE — its `Input` and `INPUT_SCHEMA` are all the two walks need — so no
/// second instance of the operation and no second store exists. A request this gate does
/// not refuse is handed to that layer untouched.
pub(crate) struct StatingEveryBrokenRule<S> {
    /// The layer this gate stands in front of, which owns deserialize -> validate ->
    /// handle -> serialize and every modelled error.
    operation: Box<dyn ErasedOperation>,
    /// The operation whose input shape the request is read into and validated against.
    input: PhantomData<fn() -> S>,
}

impl<S: Operation> StatingEveryBrokenRule<S> {
    /// Stand in front of an operation that is already wrapped in another layer — so it is
    /// an [`ErasedOperation`] but no longer an [`Operation`] — naming the operation `S`
    /// whose input the request is judged against.
    pub(crate) fn over(operation: Box<dyn ErasedOperation>) -> Self {
        Self {
            operation,
            input: PhantomData,
        }
    }

    /// Every rule `req` broke, when the layers behind this gate could state only one of
    /// them; `None` for every request their own sequence already states in full —
    /// including every request this service serves.
    ///
    /// The collecting walk is the framework's own
    /// ([`service_common::validation::refusing_violations`]), so this gate cannot find a
    /// different set from the walk that follows it, and the re-reading walk is asked only
    /// where a read that stopped at the first absent member may be hiding the rest
    /// ([`service_common::unstated_members::worth_walking`]).
    async fn every_broken_rule(
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> Option<Vec<Violation>> {
        let violations = ::service_common::validation::refusing_violations::<S>(protocol, req);
        if !::service_common::unstated_members::worth_walking(&violations) {
            return None;
        }
        let unstated = ::service_common::unstated_members::unstated_members::<S>(protocol, req).await;
        let stated = ::service_common::unstated_members::stating_every_violation::<S>(
            protocol,
            req,
            violations,
            &unstated.omitted,
        );
        // One clause is what the layers behind this gate state for themselves, in the same
        // words; more than one is what only the walk above can state.
        (stated.len() > 1).then_some(stated)
    }
}

impl<S: Operation> ErasedOperation for StatingEveryBrokenRule<S> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let protocol = svc.definition().protocol();
            if let Some(violations) = Self::every_broken_rule(protocol, req).await {
                // Worded by this service's own refusal channel and rendered in its own
                // envelope, asked exactly as the framework's walk asks them, so a refusal
                // stating several clauses and one stating a single clause are the same
                // answer in everything but the clauses themselves.
                let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    chosen,
                    req,
                );
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped layer's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
