// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-route53resolver-route53resolver` service: how it claims requests and how it words the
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
//!   before any handler ran. This one is wired up: every half of the answer stays
//!   the framework's, with the one exception of the ORDER an enumerated type's
//!   admissible values are listed in ([`enum_value_sets`]).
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

/// Where this service states a constraint one ELEMENT of a list broke, and what that clause
/// says.
mod element_constraint_clauses;
/// The order this service lists an enumerated type's admissible values in when it refuses a
/// value outside that type.
mod enum_value_sets;
/// Every modelled operation of this service, served so that a constraint clause states the
/// value the request carried rather than the framework's elision or count summary of it.
pub mod submitted_values;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-route53resolver-route53resolver` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each served so that a
    /// constraint clause that states a value states the one the REQUEST carried
    /// ([`submitted_values`]). Keyed by the routing key the protocol resolves — the key the
    /// generated table uses — and built from the SAME shared engine, so a wrapped operation
    /// reads and writes the one store. Held on the service because
    /// [`Service::override_operation`] hands back a borrow of `self`.
    submitted_values: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// Mounting this service also records it as what decides the engine's in-VPC DNS queries
    /// ([`crate::state::dns_firewall::register_as_the_vpc_query_filter`]): DNS Firewall's rule
    /// groups are this service's records, and every component that ANSWERS a query asked inside
    /// a VPC reads their decision out of that register rather than holding a copy of the rules.
    ///
    /// It records the service as the engine's Resolver DATA PLANE the same way
    /// ([`crate::state::vpc_dns_register::register_as_the_vpc_private_dns`]): which addresses of
    /// a VPC answer DNS, what the security groups on an inbound endpoint's interfaces admit, and
    /// what the private hosted zones associated with the VPC hold are this service's and Route
    /// 53's records, so a component that CARRIES an in-VPC query reads them out of that register
    /// too.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        crate::state::dns_firewall::register_as_the_vpc_query_filter(&*engine);
        crate::state::vpc_dns_register::register_as_the_vpc_private_dns(&*engine);
        Self {
            submitted_values: submitted_values::operations(&engine),
            entry: crate::ServiceDefinition::new(engine),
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
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // Every request is served by the operation the generated table resolves for it —
        // NOT a re-route: the key is the one that table's own protocol reads, and the
        // operation it names is the one served, behind the shared quoted-refusals wrapper
        // ([`submitted_values`]) so a constraint clause that states a value states the one
        // the caller submitted rather than the framework's elision or count summary of it.
        // A key the model does not name resolves to `None` here exactly as it does in the
        // generated table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) so this service can
        // state it the way the service it emulates states it, which no model records.
        //
        // ONE thing is this service's own, and it is applied to every constrained member
        // of every operation of it alike: the order an enumerated type's admissible values
        // are listed in when a value outside that type is refused ([`enum_value_sets`]).
        // Every other half of the answer — the code, the envelope, the member path, the
        // value half and every requirement's wording — is the framework's own, read back
        // through it, so a refusal stated here and one the framework's walk states cannot
        // differ in anything but that order.
        enum_value_sets::as_stated(refusal)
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
