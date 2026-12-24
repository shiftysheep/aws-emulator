// SPDX-License-Identifier: CC0-1.0

//! The ONE request id an answer of this service names its request by: reported in the header
//! this protocol names a request in, and stated in the WORDS of the refusals whose message
//! carries this service's diagnostic clause.
//!
//! Most of this service's refusals close their sentence with the clause its framework appends
//! to a refusal — the component that raised it, the status and the class it was raised under,
//! and the id the answer names its request by
//! ([`crate::state::messages`]'s `with_diagnostic`). An SDK hands that whole sentence to its
//! caller beside the call's response metadata, so a client reading the id out of the message
//! and one reading it off the response must see ONE value.
//!
//! That is why the id cannot be minted as the answer is rendered: it is decided as this layer
//! is entered, held in scope while the request is served
//! (`service_common::query_error_envelope`'s `answered_under_one_request_id` /
//! `served_request_id`) and reported on the way out. Nothing else about the answer changes:
//! the request is served by exactly the operation that would have served it, and the status,
//! the other headers and every byte of the body stay with the renderer that owns them.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::query_error_envelope::{
    answered_under_one_request_id, modeled_operation, with_stated_request_id_header, StatedReport,
};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// Serve the modelled operation this service's own routing table names for `req`, exactly as
/// that table would.
///
/// No operation of its own is held and no routing decision is made: the operation run is the
/// one the generated table names, so the framework still owns the whole deserialize ->
/// validate -> handle -> serialize sequence and every status, code and message it answers
/// with. A request the table names none for is answered as the framework answers an
/// unroutable one, which the two wrappers below are never handed (`Service::override_operation`
/// claims a request only when the table holds its key).
async fn serve_table_operation<'r>(
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> RtResponse {
    match modeled_operation(svc, req) {
        Some(operation) => operation.run(svc, req, ctx).await,
        None => svc.definition().routing_error_response(req),
    }
}

/// Serves the operation the routing table names for a request under ONE request id — decided
/// as this layer is entered, readable by a handler that states it in its own words, and
/// reported on whatever was answered with the service's own `report`.
///
/// The counterpart of `service_common::query_error_envelope::RequestIdReportedOperation` for
/// an answer whose own words carry the id: that one mints the id as the answer is rendered,
/// which is too late for a sentence a handler has already built.
pub struct ServedTableOperation {
    /// How the decided id is reported on the answer.
    report: StatedReport,
}

impl ServedTableOperation {
    /// Serve every modelled operation of the service, reporting the decided id with `report`.
    #[must_use]
    pub fn new(report: StatedReport) -> Self {
        Self { report }
    }

    /// Serve every modelled operation of the service, reporting the decided id in the response
    /// header alone ([`with_stated_request_id_header`]) — this protocol's whole report.
    #[must_use]
    pub fn header() -> Self {
        Self::new(with_stated_request_id_header)
    }
}

impl ErasedOperation for ServedTableOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(answered_under_one_request_id(
            serve_table_operation(svc, req, ctx),
            self.report,
        ))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", which is the
        // operation this layer serves: wrapping must not change which schemes sign it.
        None
    }
}

/// Serves an operation this service already WRAPPED — behind its front door, say — under that
/// same one request id.
///
/// The counterpart of `service_common::query_error_envelope::RequestIdReportingOperation` for
/// an answer whose own words carry the id, and the wrapper for a service that serves some of
/// its operations wrapped: the id is reported on the response the wrapped operation produced,
/// whatever layer inside it answered.
pub struct ServedOperation<O> {
    operation: O,
    /// How the decided id is reported on the answer.
    report: StatedReport,
}

impl<O: ErasedOperation> ServedOperation<O> {
    /// Serve `operation` and report the decided id in the response header alone.
    pub fn header(operation: O) -> Self {
        Self {
            operation,
            report: with_stated_request_id_header,
        }
    }
}

impl<O: ErasedOperation> ErasedOperation for ServedOperation<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(answered_under_one_request_id(
            self.operation.run(svc, req, ctx),
            self.report,
        ))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // See [`ServedTableOperation::auth_schemes`]: the operation this layer serves is what
        // decides, so wrapping cannot weaken its schemes.
        self.operation.auth_schemes()
    }
}
