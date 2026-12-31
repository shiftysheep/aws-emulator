// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-chimesdkmessaging-chimemessagingservice` service: how it claims requests and how it words the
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

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// How this service words a request the framework refused before any handler ran: where a
/// constraint broken inside a collection is stated, which value the clause quotes, and the
/// order an enumerated type's values are listed in.
mod stated_constraints;
/// Every operation, served behind the shared wrapper that reads the collection a grouped
/// clause quotes off the request ([`stated_constraints`] words it).
mod submitted_collections;

/// This service's own `aws.api#service$endpointPrefix`, the name that identifies it
/// among the six services that sign as `chime`.
///
/// Source: `smithy_query(query="service_info",
/// model_path="services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/\
/// smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json")` —
/// `awsService.endpointPrefix`.
const OWN_ENDPOINT_PREFIX: &str = "messaging-chime";

/// The `com-amazonaws-chimesdkmessaging-chimemessagingservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each served so that a
    /// constraint clause states the collection and the value the REQUEST carried
    /// ([`submitted_collections`]). Keyed by the routing key the protocol resolves — the key
    /// the generated table uses — and built from the SAME shared engine, so a wrapped
    /// operation reads and writes the one store. Built once here, never per request, because
    /// [`Service::override_operation`] hands back a borrow of it.
    served: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // Which resource KINDS this service mints is a fact about the service rather than about
        // what a caller has done with it, so it is stated in the family's shared tag directory
        // as the service is mounted rather than by the first create. The family's generic
        // `/tags` routes are served by whichever member a request reached, and that member
        // cannot read this store: without this record it takes every ARN of one of this
        // service's kinds at its word and reports a channel or channel flow nothing was ever
        // created at as a live, untagged resource. See `crate::state::tagging_refusal`.
        if let Some(directory) = crate::state::chime_tags(&*engine) {
            crate::state::publish_owned_resource_kinds(&directory);
        }
        Self {
            served: submitted_collections::operations(&engine),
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

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `chime` — a signing name it SHARES with the five other
        // Amazon Chime services in this workspace, each of which serves its OWN endpoint
        // (`chime`, `identity-chime`, `media-pipelines-chime`, `meetings-chime`,
        // `voice-chime`). The router resolves a request's routing key from the SigV4
        // credential scope first, so all six see the key `chime`: claiming on the signing
        // name alone makes every one of them a claimant for every one of the others'
        // requests, and the router — which refuses rather than guesses — answers
        // `500 AmbiguousService` for ALL of it, including this service's own
        // `/channel-flows` and `/channels` traffic.
        //
        // So the claim is keyed on what identifies ONE service: the endpoint the request
        // addresses, and failing that this model's own URI path space. That rule, and the
        // readers for the path spaces the family shares, live once in `service-common`.
        //
        // The one shared space this model publishes is `/app-instances`, where it binds
        // only the streaming-configuration sub-space; the app-instance resource itself
        // belongs to the Chime SDK Identity endpoint. (`/tags` is shared by five of the
        // six: a request that names no endpoint is served by the family's declared
        // tagging owner, and this service serves that space at its OWN endpoint from the
        // same shared ARN-keyed tag directory, so both answer alike — see
        // `chime_family`.)
        service_common::chime_family::claims_chime_family_request(
            parts,
            OWN_ENDPOINT_PREFIX,
            crate::ROUTE_PATH_SEGMENTS,
            |parts| {
                service_common::chime_family::addresses_app_instance_streaming_configurations(
                    parts.uri.path(),
                )
            },
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: every request is served by the operation the generated table
        // resolves for it — the key below is the one that table's own protocol reads, and the
        // operation it names is the one served — behind the shared wrapper that reads the
        // collection a constraint clause quotes off the request
        // ([`submitted_collections`]), which no wording seam is handed. A key the model does
        // not name resolves to `None` here exactly as it does in the generated table, so the
        // router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.served.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Everything about the envelope this service answers is
        // already the framework's — HTTP 400, the `ValidationException` code, the
        // `N validation error(s) detected: ` prefix, the member paths and every
        // requirement clause — so the whole body below is the two RENDERINGS that
        // envelope's interpolated slots take, stated once in `service-common` for
        // every service on a JSON protocol (this one answers restJson1) rather than
        // spelled here. See [`stated_constraints`].
        stated_constraints::stated(refusal)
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
