// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-lambdaweb-lambdaweb` service: how it claims requests and how it words the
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
//!   services, or routing that keys on the access-key id. This service claims two
//!   things: its own modelled request space, and a request addressed to the name
//!   one of its stored web function endpoints publishes ([`published_endpoint_host`]).
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. This service takes it for ONE request that names no modelled operation at
//!   all: a request addressed to the name a web function endpoint publishes, served by
//!   that endpoint's own decision ([`published_endpoint_host`]). Every other request is
//!   served by the operation the generated routing table would resolve for it, behind the
//!   shared quoted-refusals wrapper ([`submitted_values`]), which is no re-route.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. What it states differently lives in ONE place
//!   ([`stated_refusals`]): the expression a `@pattern` requirement names, where a
//!   constraint broken by a collection's elements is reported, and the order an enumerated
//!   type's admissible values are listed in (`enum_value_sets`). The code, the envelope,
//!   the member paths and every other requirement stay the framework's.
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
//! A sixth seam, `override_protocol`, is the one this service also takes: every timestamp
//! member of this model targets one shape that declares `@timestampFormat("date-time")`, so
//! each instant it reports is an RFC 3339 string rather than the protocol's default
//! epoch-seconds number.

/// The order this service lists an enumerated type's value set in when it refuses a
/// value outside that type — the one thing it restates about a boundary refusal.
mod enum_value_sets;

/// The requests a PUBLISHED WEB FUNCTION ENDPOINT HOST claims at this emulator's own
/// endpoint, and the endpoint decision that answers them.
pub mod published_endpoint_host;

/// How this service states a constraint refusal: the expression a `@pattern` requirement
/// names, and where a constraint broken by a collection's elements is reported.
pub mod stated_refusals;

/// Every modelled operation, served so that a constraint clause quotes the value the request
/// carried rather than the framework's own rendering of it.
mod submitted_values;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-lambdaweb-lambdaweb` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
    /// The SAME shared engine the generated entry threads into every operation.
    ///
    /// Held here because a PUBLISHED ENDPOINT's own traffic
    /// ([`published_endpoint_host`]) is claimed by `can_handle`, which is not an operation
    /// with a `self.engine` of its own: it must read the one store the control-plane
    /// operations write, not a second copy.
    engine: Arc<Eng>,
    /// The plane that SERVES a published endpoint's own traffic, over that same shared
    /// engine.
    ///
    /// Held in a field, built once, because `override_operation` hands back a reference
    /// borrowed from `&self`.
    published_endpoint: published_endpoint_host::PublishedEndpointHost<Eng>,
    /// This service's modelled operations, each served behind the shared quoted-refusals
    /// wrapper ([`submitted_values`]). Keyed by the routing key the protocol resolves — the
    /// key the generated table is keyed by — so this resolves the operation that table
    /// would and re-routes nothing.
    submitted_values: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            // Every instant this service reports carries the fraction the stored record
            // holds, at the resolution it was taken at: the canonical RFC 3339 rendering,
            // which neither pads nor truncates what the clock measured.
            protocol: ::service_common::date_time_json::DateTimeRestJson::new(),
            published_endpoint: published_endpoint_host::PublishedEndpointHost::new(Arc::clone(
                &engine,
            )),
            submitted_values: submitted_values::operations(&engine),
            engine,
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
        // This service signs as `lambda` — a signing name it SHARES with the Lambda
        // control plane, Lambda Core and Lambda MicroVMs (`smithy_query(
        // query="service_info")` gives all four `sigv4Name: lambda`). The router
        // resolves a request's routing key from the SigV4 credential scope first, so all
        // four see the key `lambda`: claiming on the signing name alone makes each one
        // claim the others' traffic, which the router answers `500 AmbiguousService`
        // instead of serving any of them.
        //
        // So the claim is narrowed to this service's own request space, by the one rule
        // `service-common` states for a shared signing name: this model is `restJson1`
        // (a REST protocol, so the `rpc_service_shape_id` argument is `None`), and a
        // REST service's own surface is the modelled URI path space its generated
        // `ROUTE_PATH_SEGMENTS` publishes — here the single API-date segment
        // `2025-03-07` every web-function operation binds (its own tagging operations
        // included), which no peer model binds.
        service_common::claims_request(
            parts,
            self.entry.identity().signing_name(),
            crate::ROUTE_PATH_SEGMENTS,
            None,
        )
        // And a PUBLISHED ENDPOINT's own traffic: a request addressed to the NAME an endpoint
        // this service holds is known by in a zone of this emulator's own, kept beside the
        // address it publishes ([`published_endpoint_host::claims_parts`]). Such a request
        // names no modelled operation and its host's first label names no service, so the
        // front door could resolve no target service for it and answered `404 UnknownService`,
        // for a name this service itself answers for.
        //
        // The claim is narrowed to an endpoint this store HOLDS, read from the one shared
        // store, rather than to a host or a path shape alone, so one request keeps one
        // claimant. It is a ROUTING predicate and nothing more: it admits no caller. What such
        // a request must PRESENT is the stored endpoint's own `authType`, and that decision —
        // the request's own credential, read through
        // [`crate::state::endpoint_plane::presented_credential`], against the authorization
        // type the addressed endpoint carries — is taken on the serving path before the
        // request is answered ([`published_endpoint_host`], which states it in full): an
        // `IamAuth` endpoint answers a request presenting no SigV4 credential with its own
        // `403 Forbidden` page, and only an `ApplicationManaged` endpoint ("your application
        // handles authorization") is served anonymously, as AWS serves one.
        || published_endpoint_host::claims_parts(&*self.engine, parts)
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
        // No ROUTING of a modelled operation is overridden. What IS served from here is the
        // one request of this service that names no modelled operation at all: a published
        // endpoint's own traffic, served by the plane that claimed it, so the claim and the
        // answer are decided by the one rule. The plane AUTHENTICATES the caller itself,
        // against the addressed endpoint's stored `authType` (see `can_handle` above and
        // [`published_endpoint_host`]); this seam decides routing alone.
        if self.published_endpoint.claims(req) {
            return Some(&self.published_endpoint);
        }
        // Every other request is served by the operation the generated table resolves for it —
        // NOT a re-route: the key is the one that table's own protocol reads, and the operation
        // it names is the one served, behind the shared quoted-refusals wrapper
        // ([`submitted_values`]) so a constraint clause that states a value states the one the
        // caller submitted rather than the framework's elision or count summary of it. A key
        // the model does not name resolves to `None` here exactly as it does in the generated
        // table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. What this service states differently is stated in ONE place
        // ([`stated_refusals`], which the wrapper in front of every modelled operation words
        // its own answers through as well, so the two cannot drift): the expression a
        // `@pattern` requirement names, where a constraint broken by a collection's elements
        // is reported, and the order an enumerated type's admissible values are listed in.
        // The code, the envelope, the member paths and every other requirement stay the
        // framework's.
        //
        // No collection is quoted on this path: the collection a grouped clause states is the
        // value that member HELD, which no violation carries and only the request can answer
        // ([`submitted_values`], the layer that holds it).
        stated_refusals::as_stated(refusal, &|_| None)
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
        // Every timestamp member of this model targets `DateTime`, which declares
        // `@timestampFormat("date-time")` (`smithy_query(query="shape", shape="DateTime")`):
        // a web function's `createdAt` and `updatedAt`, a revision's `createdAt`, an
        // endpoint's two. So every instant this service reports is an RFC 3339 date-time
        // STRING rather than the protocol's default epoch-seconds number, and a date-time
        // string sent for one is read as one. The codec is otherwise the model's own
        // `restJson1`.
        Some(&self.protocol)
    }
}
