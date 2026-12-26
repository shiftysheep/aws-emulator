// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-assurance-assurance` service: how it claims requests and how it words the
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
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly, or serve one through a front that answers ahead of the generated
//!   walk. THIS SERVICE USES IT TWICE: an operation whose input reaches a union is served
//!   through [`union_arity`], which refuses a request that does not set exactly one
//!   member of that input member, and an operation whose input carries an ARN-typed member
//!   is served through [`published_patterns`], which holds such a value to the expression
//!   this service applies rather than to the placeholder its model publishes.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. THIS SERVICE USES IT: every constraint refusal is worded by
//!   [`stated_refusals`] — no submitted value, a `@pattern` quoted as the service
//!   publishes it, a member's expression stated before its bounds, and an enumerated type's
//!   value set listed in the order this service lists one in.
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
//! ## How a failure this service raises names its error shape
//!
//! By its fully qualified shape id in the body's `__type`, in the namespace this service's own
//! front end declares its shapes under — which [`wire`] states, at
//! [`ServerProtocol::serialize_error`] below, the one place every modelled failure of this
//! service passes through. A refusal the framework's own request validation states ahead of a
//! handler keeps the bare shape name it is rendered with; see that module's own docs.
//!
//! ## How a union-typed input member set other than exactly once is refused
//!
//! In the modelled `ValidationException`, by the front in [`union_arity`]: a union's arity is
//! decided while the request is READ, so no handler can state it. See that module's own docs.

/// How a failure this service raises names its error SHAPE: the fully qualified shape id in
/// the body's `__type`. See that module's own docs.
mod wire;

/// How a request that does not set exactly one member of a union-typed input member is
/// refused: the service's own modelled `ValidationException`, which the framework's reader
/// cannot carry. See that module's own docs.
mod union_arity;

/// How this service words a request its own request boundary refused: the clause, the value
/// half it withholds and the order the clauses of one member are stated in. See that module's
/// own docs.
mod stated_refusals;

/// The expression this service holds an ARN-typed member to, which its model publishes only a
/// placeholder for: both applied to the request and quoted by the clause about it. See that
/// module's own docs.
mod published_patterns;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};
use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The `com-amazonaws-assurance-assurance` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The fronts that answer ahead of the generated walk, keyed by the operation each stands
    /// in front of: the union-arity refusal ([`union_arity`]) and the expression this service
    /// holds an ARN-typed member to ([`published_patterns`]).
    request_fronts: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        let entry = crate::ServiceDefinition::new(engine);
        // Every implemented operation whose input reaches a union: `GetEnvironment`'s
        // `lookup` is the only one (see `union_arity::union_declaring`).
        let mut request_fronts = HashMap::from([union_arity::UnionArity::<
            crate::ops::get_environment::GetEnvironment<Eng>,
        >::serving(&entry)]);
        // Every operation whose input carries a member declaring the open ARN placeholder —
        // `ResourceArn`, which this model gives one input member of each of these four
        // (`grep -l 'pattern \^arn:\.\+\$' src/ops/*.rs`, reading each file's `## Input`
        // section). The class itself is read off the schema, so none of them names a member
        // here; an operation whose input carries no such member would pay for a second
        // reading of its request and find nothing, which is why the front is wired only to
        // these.
        request_fronts.extend([
            published_patterns::PublishedClass::serving::<
                crate::ops::start_resource_activities_query::StartResourceActivitiesQuery<Eng>,
            >(&entry),
            published_patterns::PublishedClass::serving::<
                crate::ops::tag_resource::TagResource<Eng>,
            >(&entry),
            published_patterns::PublishedClass::serving::<
                crate::ops::untag_resource::UntagResource<Eng>,
            >(&entry),
            published_patterns::PublishedClass::serving::<
                crate::ops::list_tags_for_resource::ListTagsForResource<Eng>,
            >(&entry),
        ]);
        Self {
            entry,
            request_fronts,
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
/// statement [`wire`] makes about how a failure this service raises names its error shape.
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
        self.entry
            .protocol()
            .deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn aws_smithy_schema::serde::SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        self.entry
            .protocol()
            .serialize_output(output, output_schema, operation_name, success_status)
    }

    fn serialize_error(
        &self,
        error: &dyn aws_smithy_schema::serde::SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        // The envelope, the status and every header are the model's protocol's own; what this
        // service states is the FORM the body names the error shape in (see [`wire`]).
        let rendered = wire::error_shape_id(error_schema, error_code);
        self.entry
            .protocol()
            .serialize_error(error, error_schema, &rendered, http_status)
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
        // An operation whose input reaches a union is served through its `UnionArity` front,
        // so a request that sets that member other than exactly once is refused in this
        // service's own `ValidationException` — stating the rule the union documents —
        // instead of in the generated reader's internal phrasing, which no handler can
        // replace because the arity is decided while the request is read. An operation whose
        // input carries an ARN-typed member is served through its `PublishedClass` front, so
        // a value outside the expression this service applies to one is refused at the
        // boundary rather than carried into a handler; neither rule can be applied in
        // `override_refusal`, which is handed the violations alone. Every other request, and
        // every request a front finds nothing to state, resolves through the generated
        // routing table unchanged.
        let routing_key = self.routing_key(req).ok()?;
        self.request_fronts
            .get(routing_key)
            .map(::std::convert::AsRef::as_ref)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent required
        // member, or a value outside a declared bound) to let this service reword it. This
        // service words every such refusal in [`stated_refusals`] — the member and the
        // requirement with no submitted value between them, a `@pattern` quoted as this
        // service publishes it, a member's expression stated before its bounds, and an
        // enumerated type's value set listed in the order this service lists one in — and that
        // answer carries the code the message belongs with. A refusal that is not a
        // constraint failure keeps the framework's own wording and its own code.
        stated_refusals::constraint_refusal(refusal)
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own protocol, with the one statement [`wire`] makes: a failure this
        // service RAISES names its error shape in the body by its fully qualified shape id.
        // Everything else — the routing key, the deserializer, every response that carries
        // content — is the generated entry's protocol, delegated to unchanged.
        Some(self)
    }
}
