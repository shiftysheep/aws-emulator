// SPDX-License-Identifier: CC0-1.0

//! Where the FORM a failure names its error shape in is put on the answers this service
//! writes: one wrapper over its operations, one over its generated definition.
//!
//! The form itself is stated beside this module ([`super::validation_error_type`]): a refused
//! input names the validation shape in the qualified form — the name, then the locator of the
//! namespace that declares it — rather than as a bare name, and the locator is read off this
//! service's own identity, so nothing about the value is restated at a call site.
//!
//! Both wrappers exist because a service answers from two places: the operations it serves, and
//! the renderers its generated definition owns — a pre-dispatch refusal the router answers
//! without reaching an operation, a routing failure, and a transport failure detected up front.
//! [`ServedErrorShape`] covers the first and [`ServedErrorShapeDefinition`] the second, so one
//! form holds for every answer this service writes, whichever layer rendered it. A SUCCESS is
//! returned byte for byte through both.
//!
//! The wire behaviour they add up to is `tests/all/validation_error_type_form.rs`.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, OperationRoutingTable,
    Refused, ServerHttpProtocol, Service, ServiceIdentity, WireProtocol,
};

use super::validation_error_type::{
    validation_error_type_locator, with_qualified_validation_error_type,
};

/// Serves every modelled operation of this service through the layers underneath
/// ([`super::reported_dynamic_sni::ServedResponse`]) and names the error shape of whatever they
/// answered as this service's wire names one
/// ([`with_qualified_validation_error_type`]).
///
/// It wraps those layers rather than sitting beside them because
/// [`Service::override_operation`] hands back ONE operation for a request: this is the
/// outermost of them, so it covers a refusal the layer in front of the handlers states, one the
/// framework's own walk states, and one a handler raised alike.
pub struct ServedErrorShape {
    inner: super::reported_dynamic_sni::ServedResponse,
}

impl ServedErrorShape {
    /// The one value a service holds, built once in its constructor — for the reason the layers
    /// it wraps are built there.
    pub fn new<Eng: Send + Sync + 'static>() -> Self {
        Self {
            inner: super::reported_dynamic_sni::ServedResponse::new::<Eng>(),
        }
    }

    /// Whether one of this service's modelled operations serves `req` — the layers' own
    /// condition, so the claim and what is served cannot disagree.
    pub fn serves(&self, definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
        self.inner.serves(definition, req)
    }
}

impl ErasedOperation for ServedErrorShape {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // Read off the definition BEFORE the future is built: `&dyn ErasedServiceDefinition` is
        // not `Sync`, so holding one across an await would make this future non-`Send`. The
        // locator is the SERVING service's own, so nothing about the value is restated here.
        let locator = validation_error_type_locator(svc.definition().identity().shape_id());
        Box::pin(async move {
            let served = self.inner.run(svc, req, ctx).await;
            with_qualified_validation_error_type(served, &locator)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", exactly as the
        // layers this wraps answer, so no wrapper can weaken the model's schemes.
        None
    }
}

/// This service's generated definition with the responses IT renders naming their error shape
/// the same way ([`with_qualified_validation_error_type`]).
///
/// Identity, the routing table and the protocol are read straight off the inner definition, so
/// nothing model-derived is restated here, and a SUCCESS never passes through it at all. The
/// responses operations DO produce are served through [`ServedErrorShape`], so one form covers
/// every answer.
pub struct ServedErrorShapeDefinition<D> {
    inner: D,
    locator: String,
}

impl<D: ErasedServiceDefinition> ServedErrorShapeDefinition<D> {
    /// Wrap `inner`, so a refused input it renders itself names its shape as this service's
    /// wire names one. The locator is the wrapped definition's own
    /// ([`validation_error_type_locator`]), so this wrapper and the per-operation one cannot
    /// report two locators for one wire.
    pub fn new(inner: D) -> Self {
        let locator = validation_error_type_locator(inner.identity().shape_id());
        Self { inner, locator }
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for ServedErrorShapeDefinition<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        with_qualified_validation_error_type(self.inner.routing_error_response(req), &self.locator)
    }

    fn framework_error_response(
        &self,
        error: ::aws_smithy_schema_server::ProtocolError,
        req: &RtRequest,
    ) -> RtResponse {
        with_qualified_validation_error_type(
            self.inner.framework_error_response(error, req),
            &self.locator,
        )
    }

    fn refusal_response(
        &self,
        error: ::aws_smithy_schema_server::ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        with_qualified_validation_error_type(
            self.inner.refusal_response(error, chosen, req),
            &self.locator,
        )
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}
