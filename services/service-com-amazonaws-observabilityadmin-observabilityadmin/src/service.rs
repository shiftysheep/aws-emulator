// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-observabilityadmin-observabilityadmin` service: how it claims requests and how it words the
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
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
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
//! ## The authorization pre-check in front of every operation
//!
//! A request the emulator's authentication layer would not verify is refused ahead of
//! dispatch, and this endpoint states that refusal itself: HTTP 401 with the front door's
//! own `{"message": "Unauthorized"}` envelope rather than the generic code the layer
//! reports or any of this service's modelled errors. [`front_door`] owns that rule and
//! states why it lives in the definition rather than in a handler or in
//! `override_refusal`.
//!
//! ## The input-validation door behind it
//!
//! A request that breaks the model's own rules is refused before any handler runs, and two of
//! those rules are broken while the request is READ — a `@required` member it omits, and a
//! union-typed member it does not set exactly one variant of — so the read stops at the first
//! and the refusal `override_refusal` is handed states only that one, at a position that
//! skips the variant of a union. [`input_refusal`] is the door that states every one of them,
//! in front of every modelled operation, and [`constraint_refusal`] is the ONE renderer both
//! it and `override_refusal` word a refusal with.
//!
//! ## The value half of a clause
//!
//! One half of a clause can be stated by none of the three: the VALUE a clause quotes, which
//! only the REQUEST holds — and whether a clause quotes one at all, which is a property of the
//! ENDPOINT the request reached and which the refusal seam is not told either.
//! [`quoted_collections`] is the layer in front of every operation that holds both, and it
//! words its refusals through the same one renderer.

mod constraint_refusal;
mod front_door;
mod input_refusal;
mod quoted_collections;
mod value_set_order;

use front_door::FrontDoorDefinition;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The `com-amazonaws-observabilityadmin-observabilityadmin` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with the one framework-level refusal this endpoint words
    /// itself wrapped: the authentication layer's, which it states as the front door's own
    /// HTTP 401 ([`front_door`]).
    entry: FrontDoorDefinition<crate::ServiceDefinition<Eng>>,
    /// One door per modelled operation, keyed by the routing key the model names that
    /// operation by ([`input_refusal`]): where the generated read stops at the first rule the
    /// request broke, the door states every one of them. Built once here, never per request;
    /// each entry holds the operation's TYPE only, so this is a table of names rather than a
    /// second set of operations.
    refusals: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The generated entry is built first: its routing table holds the one instance of
        // each generated operation, which is what each door reads the auth schemes of the
        // operation it fronts from.
        let entry = FrontDoorDefinition::new(crate::ServiceDefinition::new(engine));
        let refusals = input_refusal::refusal_table::<::engine::InMemoryEngine>(&entry);
        Self { entry, refusals }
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
        // Every modelled operation is served behind the door that states every rule of the
        // model a request broke ([`input_refusal`]), because the generated read reports only
        // the first of the two it finds while READING and the refusal seam below is handed no
        // request to find the rest in. The door delegates every other request — including
        // every one this service serves — to the generated operation in the routing table,
        // which stays the only thing that answers it.
        //
        // A request that names no modelled operation has nothing to read: the routing failure
        // is the answer it gets.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.refusals.get(key).map(|door| &**door)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. This endpoint words that class itself — every clause names the
        // refused member's position, the clauses are ordered by member path, and an
        // enumerated type's value set is named in the order this endpoint states one in —
        // through the
        // ONE renderer behind every operation ([`constraint_refusal`]), which the door in
        // front of each operation words its own refusals with too, so the two cannot differ.
        // The seam is handed the violations ALONE, so the value a clause quotes and the
        // endpoint that decides whether to quote it are stated in front of the operation
        // ([`quoted_collections`]) rather than here.
        //
        // An authentication refusal is declined THERE on purpose: this endpoint answers it
        // with a status and an envelope of its own (see the module docs and
        // [`front_door`]), and this seam can replace only the code and the message — a
        // wording chosen here would keep the framework's 403 and its modelled-error
        // envelope, which is not what the layer in front of this service states.
        constraint_refusal::constraint_refusal(refusal)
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
