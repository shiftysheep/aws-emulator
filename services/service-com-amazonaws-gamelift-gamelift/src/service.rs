// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-gamelift-gamelift` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE. The routing key and the handler stay the
//!   generated table's; every modelled operation is served through
//!   [`modelled_refusal`]'s wrapper, which states a request refused for breaking a
//!   modelled constraint in this service's OWN `InvalidRequestException`. See "Why
//!   this file validates input" below.
//! - `override_refusal` — EDITED HERE. A refusal the framework still renders itself
//!   (one with no modelled operation to read the request against) is worded from the
//!   same violations through the same [`modelled_refusal::refused_for`], so the two
//!   refusal paths cannot disagree.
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
//! ## Why this file validates input
//!
//! `com.amazonaws.gamelift#InvalidRequestException` (`@error("client")`,
//! `@httpError(400)`) is a COMMON error of every operation of this service, so a 400 a
//! caller gets for a value outside a rule the model declares is answered in THAT shape
//! — whose text member the model spells `Message`, which is what puts `$.Message` in
//! the body. The framework's pre-dispatch envelope cannot answer in a modelled shape,
//! and the only seam over it ([`Service::override_refusal`]) chooses an error code and a
//! sentence rather than a body. [`modelled_refusal`] closes that gap and owns the WORDS
//! of every such refusal; its header states the rule in full.

mod modelled_refusal;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-gamelift-gamelift` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Every modelled operation the generated table holds, as a
    /// [`modelled_refusal`] wrapper keyed by the routing key the protocol resolves — the
    /// key the generated table itself uses. The wrappers hold no engine and no operation
    /// instance: a request none of them refuses is served by the generated table's own
    /// instance, so there is no second copy of any operation and no second store.
    refusals: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            refusals: modelled_refusal::constraint_refusals::<::engine::InMemoryEngine>(),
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
        // NOT a re-route: the key is the one the generated table's own protocol
        // resolves, and the operation it names is the one served — wrapped so a request
        // refused for a modelled constraint is stated in this service's OWN
        // `InvalidRequestException`, whose `Message` member is what puts `$.Message` in
        // the body, instead of the framework's generic envelope. A request that passes
        // is delegated to the generated operation in the routing table, which stays the
        // only thing that serves it.
        //
        // A request that names no modelled operation has nothing to validate: the
        // routing failure is the answer it gets.
        //
        // The key is read with the codec of the protocol THIS REQUEST is served in —
        // this model declares two (`awsJson1_1` and `rpcv2Cbor`), which name the
        // operation in different places — so the wrapper is reached for a request in
        // either of them, exactly as the router's own lookup resolves it.
        let key = self
            .entry
            .wire_protocol(req)
            .protocol()
            .routing_key(req)
            .ok()?;
        self.refusals.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The FALLBACK path. A refusal of a request that named a modelled operation is
        // answered by [`modelled_refusal`]'s wrapper above, in the modelled shape; what
        // still arrives here is a refusal with no modelled operation to read the request
        // against. It is worded from the same violations through the same helper, so the
        // two paths cannot state one request two ways — the code and the report travel
        // together, as a client branches on the code.
        modelled_refusal::refused_for(refusal)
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
