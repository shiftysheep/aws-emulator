// SPDX-License-Identifier: CC0-1.0

//! The one modelled requirement this endpoint does NOT apply on the wire: the `@length`
//! MINIMUM of a message template's ATTRIBUTE values.
//!
//! An attribute of a message template is a value a placeholder in the template's content is
//! filled from, and the model declares every one of them `len 1..32767`
//! (`smithy_query(query="shape",shape="MessageTemplateAttributeValue")`). The MAXIMUM is
//! applied — a value past it is refused, in the modelled `ValidationException` naming the
//! member path it sat at — while the minimum is not: an EMPTY attribute value is stored and
//! read back as the empty string, which is the recorded answer and is what a template whose
//! placeholder is to render as nothing needs.
//!
//! No handler can admit such a value on its own: the walk that refuses it is model-driven and
//! runs inside the framework's own deserialize -> validate -> handle -> serialize sequence,
//! before any handler is reached. The only layer that can is one in FRONT of that sequence,
//! which is what this is — and both steps it takes are the shared ones
//! ([`::service_common::past_the_walk`], the fleet's one home for them): whether the walk
//! refuses this request and everything it found is a requirement this endpoint does not apply,
//! and then the same three steps that sequence runs with the walk between the read and the
//! handler left out. Nothing else about the request changes, and a request carrying any OTHER
//! fault — including a value past the attribute maximum — is handed to the layers this stage
//! wraps, which refuse it exactly as they did before.

use ::service_common::past_the_walk::{only_unapplied_requirements, served_past_the_walk};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service, Violation, ViolationKind,
};
use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};

/// One operation carrying a message-template attributes document, served so that an EMPTY
/// attribute value reaches its handler.
///
/// `Inner` is whatever layer this endpoint already serves the operation through — its front
/// door, and the layer that quotes a refused value in full — so this stage is simply EARLIER
/// and answers only the one request those layers would refuse for a requirement this endpoint
/// does not apply. `operation` is the same operation `Inner` ends at, built from the same
/// shared engine, because serving past the walk calls `handle` directly.
pub struct EmptyAttributeValuesAdmitted<O, Inner> {
    operation: O,
    inner: Inner,
    /// The member this operation carries the attributes document at, as a violation path
    /// spells one — `defaultAttributes` on the writes, `attributes` on the render.
    document: &'static str,
}

impl<O, Inner> EmptyAttributeValuesAdmitted<O, Inner> {
    /// Serve `inner` behind this stage, with `operation` the one it ends at and `document` the
    /// member the attributes travel at.
    pub fn new(operation: O, inner: Inner, document: &'static str) -> Self {
        Self {
            operation,
            inner,
            document,
        }
    }
}

impl<O: Operation, Inner> EmptyAttributeValuesAdmitted<O, Inner> {
    /// Whether `req` is one to serve past the constraint walk: that walk refuses it and every
    /// violation it found is an attribute value under the `@length` minimum this endpoint does
    /// not apply.
    ///
    /// The violations are the shared collecting walk's over this operation's own input schema,
    /// so this and the walk behind it cannot find a different set. The protocol is read, used
    /// and dropped inside this one function, so nothing borrowed from the service definition is
    /// held across the caller's await.
    fn admitted(&self, svc: &dyn Service, req: &RtRequest) -> bool {
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        only_unapplied_requirements::<O>(protocol, req, |violation| self.unapplied(violation))
    }

    /// Whether one violation is that unapplied requirement: a `@length` minimum broken by a
    /// value inside this operation's attributes document, and nothing else.
    fn unapplied(&self, violation: &Violation) -> bool {
        matches!(violation.kind, ViolationKind::MinLength(_))
            && super::body_door::inside_member(&violation.path, self.document)
    }
}

impl<O, Inner> ErasedOperation for EmptyAttributeValuesAdmitted<O, Inner>
where
    O: Operation,
    Inner: ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            if self.admitted(svc, req) {
                // `None` is a body that does not READ as this operation's input at all, which
                // the layers behind this stage answer in the framework's own envelope.
                if let Some(response) =
                    served_past_the_walk::<O>(&self.operation, svc, req, ctx).await
                {
                    return response;
                }
            }
            self.inner.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.inner.auth_schemes()
    }
}
