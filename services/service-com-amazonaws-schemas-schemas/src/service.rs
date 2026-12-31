// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-schemas-schemas` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE. Every routable request is served through the
//!   routing table exactly as it would have been, and a refusal the FRAMEWORK rendered
//!   for it — one raised while reading and validating the request, before any handler
//!   ran — is answered as this service's one modelled 400 instead of as an error type
//!   its model does not declare. See [`modelled_refusal`].
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. It carries a code and a sentence, which is less than this
//!   service's 400 requires, so the whole modelled shape is answered through
//!   `override_operation` instead and this seam keeps the framework's code on purpose;
//!   see the inline note on that method.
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
//! ## How a response with no body is framed
//!
//! Several operations here answer with no body at all: every operation whose output is
//! `Unit` (`smithy_query(query="digest")` — `DeleteSchema`, `DeleteSchemaVersion`,
//! `DeleteRegistry`, `DeleteResourcePolicy`, `DeleteDiscoverer`, `TagResource` and
//! `UntagResource`). Which STATUS each of them answers is that operation's own fact,
//! carried on its `Operation::SUCCESS_STATUS` and not inferred from the empty body —
//! the resource removals answer 204, while the policy endpoint answers 200 for every
//! method it serves, the policy removal included.
//!
//! A response with no body still has a LENGTH, and AWS states it:
//! these answers carry `content-length: 0`. The protocol's serializer leaves the header
//! off, which leaves the length to the transport to frame — so a client that requires a
//! framing header on an empty response sees a differently framed reply than AWS sends.
//! `override_protocol` below therefore serves a protocol that is the model's own in
//! every respect except one: a response this service serializes with an empty body says
//! so with `content-length: 0`. A response WITH a body is left exactly as the model's
//! protocol renders it.
//!
//! That framing is what this service answers, and it is what the in-process front door
//! delivers (the inter-service callback path and the SDK connector both serve the
//! router's response unchanged). On an answer served over HTTP/1.1 it survives for
//! every status that may carry a body — the empty 200 the policy removal answers keeps
//! it — but not on a `204`: the HTTP writer the vendored transport uses removes
//! `content-length` there, which RFC 7230 §3.3.2 forbids, and that is below anything
//! this crate decides. `tests/all/empty_response_framing.rs` and
//! `tests/all/empty_result_statuses.rs` pin both halves.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// What this service answers for a request the framework refused before any handler ran:
/// its one modelled 400, rather than the error type the framework's own renderer names.
mod modelled_refusal;

use aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};

/// The `com-amazonaws-schemas-schemas` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The wrapper every routable request is served through, so a refusal the framework
    /// rendered carries this service's modelled `BadRequestException`. Held in a field,
    /// built once, because `override_operation` hands back a borrow of it.
    framework_refusals: ::service_common::restated_refusal::CompletedRefusalOperation,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            framework_refusals: modelled_refusal::answering_framework_refusals(),
        }
    }
}

/// How a response with no body is framed: with the `content-length: 0` that states
/// its length, rather than with no framing header at all. See the module docs.
///
/// Only an EMPTY body is touched, and only the one header: a response that carries a
/// body is framed from the body it carries, which is already right.
fn frame_empty_body(response: &mut WireResponse) {
    let empty = response
        .body()
        .bytes()
        .is_some_and(<[u8]>::is_empty);
    if empty {
        response.headers_mut().insert("content-length", "0");
    }
}

/// The protocol this service answers modeled requests in: the model's own, with the
/// one framing correction the module docs state.
///
/// Implemented on the service itself because the model-derived protocol it delegates to
/// is owned by the generated entry and reached by reference (`self.entry.protocol()`),
/// and [`Service::override_protocol`] hands back a borrow of `&self` — so there is one
/// protocol instance, the generated one, and no second routing table to drift from the
/// model.
impl<Eng: Send + Sync + 'static> ServerProtocol for EmulatedService<Eng> {
    type Request = WireRequest;
    type Response = WireResponse;

    fn protocol_id(&self) -> &aws_smithy_schema::ShapeId {
        self.entry.protocol().protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a WireRequest) -> Result<&'a str, ProtocolError> {
        self.entry.protocol().routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a WireRequest,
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
    ) -> Result<WireResponse, ProtocolError> {
        let mut response = self.entry.protocol().serialize_output(
            output,
            output_schema,
            operation_name,
            success_status,
        )?;
        // The status, the body and every other header are the protocol's: only the
        // framing of an answer that has no body is added.
        frame_empty_body(&mut response);
        Ok(response)
    }

    fn serialize_error(
        &self,
        error: &dyn aws_smithy_schema::serde::SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<WireResponse, ProtocolError> {
        let mut response = self
            .entry
            .protocol()
            .serialize_error(error, error_schema, error_code, http_status)?;
        // A modelled failure of this service carries a JSON error envelope, so this
        // body is never empty; the same framing is applied for the same reason rather
        // than leaving one of the two paths to answer differently.
        frame_empty_body(&mut response);
        Ok(response)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn aws_smithy_schema::serde::SerializableStruct,
        event_schema: &Schema,
    ) -> Result<WireResponse, ProtocolError> {
        self.entry.protocol().serialize_event_stream_message(
            event_type,
            is_exception,
            event,
            event_schema,
        )
    }
}

/// `ServerProtocol` requires `Debug`; the generated entry is not `Debug`, so this
/// names the protocol being served rather than the service's internals.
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
        // Every request the generated routing table can serve is served through the
        // framework exactly as that table would, and a refusal the framework rendered for
        // it is then answered as this service's one modelled 400 (see
        // [`modelled_refusal`]). The routing stays the model's: a request the table cannot
        // serve is declined here, so the router answers it as the unroutable request it is.
        ::service_common::restated_refusal::routes(&self.entry, req)
            .then_some(&self.framework_refusals as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it, and it can return only a code and a sentence — which is NOT what
        // this service answers such a refusal with: `BadRequestException` declares `Code`
        // and `Message` @required, so a body carrying a code and a `message` is not the
        // error the model declares. The whole shape is answered instead, by the wrapper
        // `override_operation` hands back ([`modelled_refusal`]), which replaces the body
        // this seam's default wording produced.
        //
        // `None` is therefore deliberate rather than unedited: the framework's own code is
        // what marks the body to replace, and it is the code the refusals this seam is
        // never asked about (a body no codec could read) are rendered under too — so
        // leaving it alone is what lets ONE wrapper answer every framework-rendered
        // refusal as this service's modelled 400, including the ones that never reach
        // here.
        let _ = refusal;
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every response a modeled operation of this service produces is serialized
        // by the protocol returned here. See the module docs: it is the model's own
        // protocol, with one correction — an answer with no body is framed with
        // `content-length: 0` instead of with no framing header.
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
