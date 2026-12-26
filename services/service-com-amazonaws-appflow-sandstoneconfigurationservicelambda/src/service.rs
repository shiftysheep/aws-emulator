// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-appflow-sandstoneconfigurationservicelambda` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — EDITED HERE. One operation of this service is served behind a
//!   layer of its own: `CancelFlowExecutions` decides what it refuses from the STORE rather
//!   than from the shape of the values a request carries, which a service-level seam cannot
//!   express (see [`cancel_flow_executions_boundary`]). Every other request resolves through
//!   the generated routing table.
//! - `override_refusal` — EDITED HERE. A request refused for violating a modelled
//!   constraint is stated the way AppFlow states it: the framework's own envelope and
//!   clause, with a `@pattern` requirement quoted as the expression the SERVICE validates
//!   against. See "How this service words a refusal" below.
//! - `override_protocol` — EDITED HERE. The model's own `restJson1`, with the one reading of
//!   a request body this service makes itself: a `string` member the body carries as a JSON
//!   number or boolean states the text that scalar was written with (see
//!   [`body_scalar_text`]). Everything else about the protocol — its identity, its routing
//!   and every response it renders — is the generated entry's.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! # How this service words a refusal
//!
//! The envelope, the clause and the requirement are the framework's — `N validation
//! error(s) detected: Value '<submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>` — reached through the one shared statement of that wording
//! ([`::service_common::validation_message::aws_validation_refusal_with`]), so a
//! constraint class the framework gains later cannot arrive with a sentence of this
//! service's own. The clause QUOTES BACK the value the request submitted, which is the
//! only part of the message built from the request rather than chosen.
//!
//! One part of the clause is AppFlow's: a `@pattern` requirement is quoted as the
//! expression the SERVICE validates a value against ([`stated_pattern`]) rather than as
//! the model spells it — as the expression the WHOLE value has to match, so an end Smithy
//! anchored loses its anchor and an end the model leaves open is spelled with the run of
//! characters it admits, and, for a member whose service-side expression admits a narrower
//! character class than the published model's, as the service's own expression
//! ([`NAMED_BY_THE_SERVICE`]). Both are properties of a SHAPE, so they hold for every
//! member that reaches it and every operation that takes one, and neither depends on the
//! request. The CHECK is unaffected: it is still the model's pattern as written, so only
//! the quoting changes.
//!
//! One operation does not reach that seam at all. `CancelFlowExecutions` decides what it
//! refuses from the STORE rather than from the shape of the values a request carries, which
//! a service-level seam cannot express: it is served through the per-operation layer in
//! [`cancel_flow_executions_boundary`].

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// How a `string` member of a request BODY is read when the body carries it as a JSON number
/// or boolean: as the text that scalar was written with. Applied at the protocol seam below,
/// which is where the reading has to happen; that module states the whole rule.
mod body_scalar_text;

/// How a `CancelFlowExecutions` request is judged before its handler runs: the modelled
/// bounds on the values it carries are not applied ahead of the lookup and the
/// classification that answer it, and a body with no `flowName` is refused in the words
/// AppFlow's own front door states.
mod cancel_flow_executions_boundary;

/// The `@pattern` expressions this service VALIDATES with that its published model spells
/// differently, as (what the model declares, what the service names) pairs.
///
/// The declared expression is what identifies the shape here: the walk hands this seam a
/// pattern violation's EXPRESSION, not the shape that declared it, and the pair below is
/// the one expression of this service's model whose recorded refusals quote a different
/// character class — `FlowName`, which AppFlow validates without the `#` the published
/// model admits (`smithy_query(query="shape", shape="FlowName")`). Every other pattern is
/// quoted as the model declares it, minus its anchors.
///
/// A pair is a property of the SHAPE rather than of one request, so it is the same for
/// every member that reaches it (`CreateFlow`, `UpdateFlow`, `StartFlow`, `StopFlow`,
/// `DeleteFlow`, `DescribeFlow`, … all take a `FlowName`) and for every operation that
/// takes one.
const NAMED_BY_THE_SERVICE: [(&str, &str); 1] = [(
    r"^[a-zA-Z0-9][\w!@#.-]+$",
    r"[a-zA-Z0-9][\w!@.-]+",
)];

/// The expression a refusal quotes for the `@pattern` `declared`: the one the SERVICE
/// validates against.
///
/// That is [`NAMED_BY_THE_SERVICE`]'s for a shape whose service-side expression differs
/// from the published one, and otherwise the expression the WHOLE value must match — the
/// shared rendering of that dialect
/// ([`::service_common::validation::whole_value_expression`]), so this service cannot decide
/// an end differently from any other service recorded stating it. A Smithy `@pattern` is a
/// FIND, so the two ends are decided independently: an end the model anchors carries its
/// anchor away with it, and an end it leaves open admits any run of characters, which the
/// quoted expression spells.
fn stated_pattern(declared: &str) -> String {
    for (model_names, service_names) in NAMED_BY_THE_SERVICE {
        if declared == model_names {
            return service_names.to_string();
        }
    }
    ::service_common::validation::whole_value_expression(declared)
}

/// The `com-amazonaws-appflow-sandstoneconfigurationservicelambda` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The operations this service serves through a per-operation layer of its own, keyed
    /// by the routing key the protocol resolves — the key the generated table uses — and
    /// built from the SAME shared engine, so a wrapped operation reads and writes the one
    /// store. Today exactly one: see [`cancel_flow_executions_boundary`].
    judged_operations: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            judged_operations: cancel_flow_executions_boundary::judged_operations(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

/// The protocol this service answers modelled requests in: the model's own, with the one
/// reading of a request body this service makes itself ([`body_scalar_text`]).
///
/// Implemented on the service itself because the model-derived protocol it delegates to is
/// owned by the generated entry and reached by reference (`self.entry.protocol()`), and
/// [`Service::override_protocol`] hands back a borrow of `&self` — so there is one protocol
/// instance, the generated one, and no second routing table to drift from the model.
impl<Eng: Send + Sync + 'static> ServerProtocol for EmulatedService<Eng> {
    type Request = RtRequest;
    type Response = RtResponse;

    fn protocol_id(&self) -> &aws_smithy_schema::ShapeId {
        self.entry.protocol().protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a RtRequest) -> Result<&'a str, ProtocolError> {
        self.entry.protocol().routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a RtRequest,
        input_schema: &Schema,
    ) -> Result<Box<dyn aws_smithy_schema::serde::ShapeDeserializer + 'a>, ProtocolError> {
        // The model's own codec, with the one reading of a body member this service makes
        // itself: a `string` member carried as a JSON number or boolean states the text that
        // scalar was written with ([`body_scalar_text`]). Every other member is read and
        // judged exactly as the model declares it.
        let inner = self
            .entry
            .protocol()
            .deserialize_input(request, input_schema)?;
        Ok(body_scalar_text::reading(inner))
    }

    fn serialize_output(
        &self,
        output: &dyn aws_smithy_schema::serde::SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        self.entry.protocol().serialize_output(
            output,
            output_schema,
            operation_name,
            success_status,
        )
    }

    fn serialize_error(
        &self,
        error: &dyn aws_smithy_schema::serde::SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        self.entry
            .protocol()
            .serialize_error(error, error_schema, error_code, http_status)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn aws_smithy_schema::serde::SerializableStruct,
        event_schema: &Schema,
    ) -> Result<RtResponse, ProtocolError> {
        self.entry.protocol().serialize_event_stream_message(
            event_type,
            is_exception,
            event,
            event_schema,
        )
    }
}

/// `ServerProtocol` requires `Debug`; the generated entry is not `Debug`, so this names the
/// protocol being served rather than the service's internals.
impl<Eng: Send + Sync + 'static> std::fmt::Debug for EmulatedService<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmulatedService")
            .field("protocol", &self.entry.protocol().protocol_id())
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in the layer that judges
        // its request the way AppFlow judges it (see [`cancel_flow_executions_boundary`]).
        // A key that layer serves no operation for resolves to `None`, exactly as a key the
        // model does not name does, so every other request resolves through the generated
        // table and the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.judged_operations.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. AppFlow states such a refusal in the framework's own envelope and
        // clause — the submitted value quoted back included — with a `@pattern`
        // requirement quoted as the expression the service validates against; see "How
        // this service words a refusal" at the top of this file.
        ::service_common::validation_message::aws_validation_refusal_with(refusal, stated_pattern)
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every modelled request of this service is read, and every response it answers
        // rendered, by the protocol returned here: the model's own, with the one reading of a
        // request body this service makes itself — a `string` member the body carries as a
        // JSON number or boolean states the text that scalar was written with (see
        // [`body_scalar_text`]).
        Some(self)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
