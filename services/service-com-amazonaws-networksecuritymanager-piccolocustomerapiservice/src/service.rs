// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-networksecuritymanager-piccolocustomerapiservice` service: how it claims requests and how it words the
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
//!   correctly. This service takes it: every modelled operation is served behind the layer
//!   that reads the value and the collections a constraint clause quotes
//!   ([`submitted_collections`]), which is NOT a re-route — each wrapper delegates to the
//!   very operation the generated table names for the same key, built from the same shared
//!   engine.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. This service takes it too ([`stated_refusal`]).
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! A sixth seam, `override_protocol`, is the one this service also takes: every timestamp
//! member of this model targets `DateTimestamp`, which declares the `date-time` form, so
//! the codec that reads and writes one is the workspace's shared
//! [`service_common::date_time_json::DateTimeRestJson`] — the model's own `restJson1` in
//! every other respect.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

mod enum_value_sets;
mod stated_refusal;
mod submitted_collections;

/// The `com-amazonaws-networksecuritymanager-piccolocustomerapiservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
    /// Every modelled operation, served so that a constraint clause states the value — and
    /// the collection — the request carried ([`submitted_collections`]). Keyed by the
    /// routing key the protocol resolves — the key the generated table uses — and built from
    /// the SAME shared engine, so a wrapped operation reads and writes the one store.
    quoting_submitted_values: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            quoting_submitted_values: submitted_collections::operations(&engine),
            entry: crate::ServiceDefinition::new(engine),
            protocol: ::service_common::date_time_json::DateTimeRestJson::new(),
        }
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
        // NOT a re-route: every operation named here is the one the generated routing table
        // holds for this request's own key, wrapped so that a constraint clause can state
        // the value — and the collection — the request carried, which no wording seam can
        // state because it is handed the violations alone ([`submitted_collections`]). A key
        // the table does not hold declines here, leaving the generated table's own routing
        // untouched.
        self.quoting_submitted_values
            .get(self.entry.protocol().routing_key(req).ok()?)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // What this service states rather than the framework lives in [`stated_refusal`],
        // over the fleet's shared home for refusal wording: a `@pattern` requirement quoted
        // without the whole-value anchors the model wraps it in, an enumerated type's
        // admissible values listed in the order the front door's own table of those values
        // is walked, and a constraint broken by one ELEMENT of a collection stated at the
        // collection member over the element shape's whole declared set.
        //
        // The envelope, the clause, the member path, the clause count and every other
        // requirement stay the framework's, so this seam cannot word a constraint
        // differently from the services that state the same sentence. `None` for anything
        // that is not a constraint refusal — an unauthenticated caller keeps the
        // framework's 403 and its wording.
        //
        // The VALUE a clause quotes needs the request this seam is not handed, so a clause
        // quoting the whole submitted value or a submitted collection is stated by the
        // layer in front of each operation ([`submitted_collections`]), which words the
        // refusal through this same module.
        stated_refusal::stated(refusal)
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
        // Every timestamp member of this model targets ONE shape,
        // `com.amazonaws.networksecuritymanager#DateTimestamp`, and it carries
        // `@timestampFormat("date-time")`
        // (`smithy_query(query="shape",shape="DateTimestamp")`), so every timestamp this
        // service answers — every entity's `updatedAt`, and a synchronization status's
        // `evaluatedAt` — is an RFC 3339 string rather than the protocol's default
        // epoch-seconds number, in both directions. The generated member schemas drop that
        // format, and the shared codec supplies it; it never overrides a member that
        // declares one.
        Some(&self.protocol)
    }
}
