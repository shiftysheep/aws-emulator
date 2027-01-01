// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-datazone-datazone` service: how it claims requests and how it words the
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
//! - `override_operation` — which operation serves a request. This service DOES take it, and
//!   for EVERY request the model routes: the authorization decision AWS takes in front of a
//!   handler is taken here (see [`authorization`]), so a caller whose identity-based IAM
//!   policies do not allow the action is refused before any handler reads or writes anything,
//!   and the request is then served by the very operation the generated routing table holds —
//!   or, for the few operations this service serves through a front of its own, by that front
//!   behind the same decision: the one constraint clause whose wording depends on the
//!   OPERATION that was named, which the refusal seam below cannot see (see
//!   [`ranged_body_members`]), the traversal depth the graph query's own maximum does not
//!   bound (see [`unenforced_traversal_depth`]), and the media type a modelled blob
//!   `@httpPayload` is announced under (see [`payload_media_type`]).
//!   Two requests are named here besides: the data portal address a domain reports, which
//!   no modelled operation names and which is served through this seam so the router
//!   AUTHENTICATES its caller before the page is read (see [`data_portal`]), and a request
//!   whose method and path are a route of this model that the
//!   framework's own route lookup withheld because a `@required` query-bound member is absent
//!   (see [`required_query_route`]), which the request boundary refuses for the absent member
//!   before it is judged against anything.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. This service DOES take it, for the one part of a
//!   constraint violation's sentence the shared renderer cannot derive: the form a
//!   modelled `@pattern` is REPORTED in (see [`validation_message`]). Every refusal
//!   that reports no pattern keeps the framework's wording.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. This service DOES take it: the entry's own
//!   protocol-correct answer, with the one difference a FAILURE's body carries
//!   (see [`rest_json_error_body`]), so a request this service does not serve
//!   answers in the same envelope every other failure of it does.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! A sixth seam, `override_protocol`, is one this service DOES take: it serves the
//! model's own `restJson1` codec with the differences the shared renderer cannot
//! express — what a FAILURE's body carries (see [`rest_json_error_body`]) and the member
//! name the live wire renders a domain listing's summaries under (see
//! [`recorded_response_members`]). Those differences are properties of this service's wire
//! envelope, not of one renderer, so both seams that WRITE a body here — the protocol (a
//! failure a handler raised, and every success body) and the routing error (a request no
//! modeled operation serves) — answer through it. (The refusal seam writes no body: it
//! chooses only the code and the message inside the envelope the framework renders.)
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// What a failure carries on the wire — the one difference from the model's own
/// `restJson1` renderer this service takes.
pub mod rest_json_error_body;

/// What a SUCCESS carries on the wire that this checkout's model snapshot does not declare:
/// the member name the live wire renders a domain listing's summaries under.
pub mod recorded_response_members;

/// Replacing the body of a response this service has already rendered, which both of the
/// seams above do.
pub mod response_body;

/// How a refusal of the INPUT is worded: the one part of a constraint violation's sentence
/// the shared renderer cannot derive, the reported `@pattern`.
pub mod validation_message;

/// The route that answers at the data portal address a domain reports, which this emulator
/// publishes on its own endpoint.
pub mod data_portal;

/// The one constraint clause whose wording depends on which operation the request named: a
/// `@range` broken by a member the request body carried.
mod ranged_body_members;

/// Whether IAM lets a request perform the action it asks for: the decision AWS takes in front
/// of every operation, before a handler reads or writes anything.
pub mod authorization;

/// The operation a request addressed when the framework's route lookup named none, only
/// because a `@required` query-bound member of that route is absent.
pub mod required_query_route;

/// The media type this service announces on a response whose whole body is a modelled blob
/// `@httpPayload`.
mod payload_media_type;

/// The one modelled `@range` maximum this service declares and does not apply: how many hops
/// a graph query asks to be traversed.
mod unenforced_traversal_depth;

/// Which error class a refusal of the resource-tagging plane names in `x-amzn-errortype`: the
/// shared tagging layer's own, rather than a shape this model declares.
pub(crate) mod error_type_locator;

/// The `com-amazonaws-datazone-datazone` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: rest_json_error_body::DataZoneRestJson,
    /// The portal plane as an operation the router authenticates and runs, holding the shared
    /// engine for the page it renders ([`data_portal`]).
    data_portal: data_portal::DataPortalRoute<Eng>,
    /// Every modelled operation of this service behind the authorization decision AWS takes
    /// in front of a handler ([`authorization`]), holding the fronts this service serves some
    /// of those operations through — the front that states the value a `@range` clause
    /// refused, one per operation that states it (see
    /// [`ranged_body_members`]), the one that serves a graph traversal deeper than the model's
    /// own maximum (see [`unenforced_traversal_depth`]), and the one that announces the media
    /// type a modelled blob `@httpPayload` is served under (see [`payload_media_type`]) — so
    /// that decision is taken before anything about the request's input is examined.
    authorized: authorization::Gated<Eng>,
}

/// One [`ranged_body_members::RangedBodyMembers`] per operation named, keyed by the
/// operation's own `Operation::NAME` — the key the router resolves a request to, read off the
/// operation rather than spelled out, so an operation cannot be registered under a key the
/// router will not resolve.
macro_rules! ranged_body_front {
    ($($op:ty),+ $(,)?) => {{
        let mut front: std::collections::HashMap<&'static str, Box<dyn ErasedOperation>> =
            std::collections::HashMap::new();
        $(
            front.insert(
                <$op as smithy_server_runtime::Operation>::NAME,
                Box::new(ranged_body_members::RangedBodyMembers::<$op>(
                    ::std::marker::PhantomData,
                )) as Box<dyn ErasedOperation>,
            );
        )+
        front
    }};
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            protocol: rest_json_error_body::DataZoneRestJson::new(),
            data_portal: data_portal::DataPortalRoute::new(Arc::clone(&engine)),
            // The operations whose `@range` clause STATES the value it refused: the searches
            // over a domain's user and group profiles, the one plane of this service the live
            // wire is recorded stating it for (see [`ranged_body_members`]). Every other
            // operation — the searches over the catalog, the listings that bind `maxResults`
            // to the query string, the graph query — names the member alone, which is what the
            // generated walk and the refusal seam below already word, so none of them is
            // served through this front. The fronts sit BEHIND the authorization gate, which
            // decides every modelled operation of this service.
            authorized: authorization::Gated::new(engine, {
                let mut fronts = ranged_body_front![
                    crate::ops::search_group_profiles::SearchGroupProfiles<Eng>,
                    crate::ops::search_user_profiles::SearchUserProfiles<Eng>,
                ];
                // The graph query is served through the front that takes a traversal deeper
                // than the model's own maximum, which this service does not apply to the value
                // a request states (see [`unenforced_traversal_depth`]): the depth is put at
                // the deepest walk the service runs before anything validates it, and every
                // other bound of this operation's body is then refused exactly as the
                // generated walk refuses one.
                fronts.insert(
                    <crate::ops::query_graph::QueryGraph<Eng> as smithy_server_runtime::Operation>::NAME,
                    Box::new(unenforced_traversal_depth::ServedAtTheDeepestWalk::<
                        crate::ops::query_graph::QueryGraph<Eng>,
                    >(::std::marker::PhantomData)) as Box<dyn ErasedOperation>,
                );
                // And every operation whose whole response body is a modelled blob
                // `@httpPayload` is served through the front that announces the media type
                // the document that payload carries is labelled with (see
                // [`payload_media_type`]) — a property of the rendered RESPONSE, which
                // neither the handler nor the refusal seam below can state. WHICH operations
                // those are is read off the shipped output schemas rather than listed here.
                for read in payload_media_type::payload_bodied_reads() {
                    fronts.insert(
                        read,
                        Box::new(payload_media_type::ANNOUNCED_EVENT_PAYLOAD)
                            as Box<dyn ErasedOperation>,
                    );
                }
                fronts
            }),
        }
    }

    /// The operation key the router resolves `req` to: the MODEL's own protocol's, read
    /// through the generated entry, which is where this service's route table lives — the
    /// protocol this service overrides carries none (see [`rest_json_error_body`]).
    fn routing_key<'r>(&self, req: &'r aws_smithy_runtime_api::http::Request) -> Option<&'r str> {
        smithy_server_runtime::ErasedServiceDefinition::wire_protocol(&self.entry, req)
            .protocol()
            .routing_key(req)
            .ok()
    }
}

/// Serve `req` through the GENERATED walk of the operation `O`: deserialize -> validate ->
/// `handle` -> serialize, as the generated routing table holds it.
///
/// What a front of this service hands a request on to once it has decided it has nothing of
/// its own to state about it. Reached through the routing table rather than through
/// [`Service::override_operation`], which would route straight back to the front, and keyed by
/// the operation's own `Operation::NAME`, so a front cannot serve a different operation than
/// the walk behind it.
pub(crate) async fn served_by_the_generated_walk<'r, O: smithy_server_runtime::Operation>(
    svc: &'r dyn Service,
    req: &'r aws_smithy_runtime_api::http::Request,
    ctx: &'r smithy_server_runtime::OperationContext<'r>,
) -> aws_smithy_runtime_api::http::Response {
    match svc.definition().routing_table().get(O::NAME) {
        Some(operation) => operation.run(svc, req, ctx).await,
        None => svc.definition().routing_error_response(req),
    }
}

impl Service for EmulatedService<::engine::InMemoryEngine> {

    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // The data portal a domain reports (`portalUrl`) is addressed by the plane PATH on
        // this emulator's own endpoint — the address a response publishes — or by the HOST a
        // portal is known by, naming the domain, the studio and the Region over the portal
        // domain, for a client whose own resolver sends that name here. A request for it may
        // resolve
        // no routing key of its own — a client holding a URL addresses it by address, which
        // names no service — so this claim is what decides that this service's model,
        // protocol and envelope answer it. It opens no surface: `can_handle` only selects the
        // service, and the router then authenticates the request against the schemes the
        // operation it resolves declares, which for this address is the portal route's own
        // SigV4 ([`data_portal::DataPortalRoute::auth_schemes`]).
        if data_portal::claimed(parts) {
            return true;
        }
        // Every other request: claim it when its resolved route key is this service's
        // signing name. Edit this for anything the model does not express — a signing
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
        // TAKEN for every request this service serves. The data portal a domain reports
        // (`portalUrl`) addresses a host this service minted and no modelled operation names,
        // so it is served by the route in [`data_portal`] — through this seam rather than the
        // routing-error one, because the router authenticates the operation it resolved here
        // before running it, which is what puts the stored domain that page renders behind the
        // emulator's own front door. It names no IAM action, so it is not judged by the gate
        // below.
        if data_portal::addressed(req) {
            return Some(&self.data_portal);
        }
        // And for every request the model DOES route, which is served behind the
        // authorization decision AWS takes in front of a handler ([`authorization`]): NOT a
        // re-route, since the key is the one the generated table's own protocol resolves and
        // the operation it names is the one served — the gate hands the request to the
        // instance that table holds, or to the front this service serves that operation
        // through. Those fronts are the one constraint clause whose wording depends on the
        // OPERATION that was named — an operation whose `@range` clause states the value it
        // refused is served through its [`ranged_body_members`] front, which the refusal seam
        // below, handed the violations and no request, cannot tell from the operations that
        // name the member alone — the traversal depth the graph query's own maximum does not
        // bound (see [`unenforced_traversal_depth`]), and the media type a blob `@httpPayload`
        // response is announced under (see [`payload_media_type`]).
        if self.routing_key(req).is_some() {
            return Some(&self.authorized);
        }
        // The routing table named NOTHING for this request. When its method and path are
        // a route this model binds, the request is that operation's — the lookup
        // withheld the route only because a `@required` query-bound member is absent —
        // so it is served by the operation it addressed, which refuses the absent member
        // itself (see [`required_query_route`]). Every other unrouted request keeps the
        // routing answer it already had.
        required_query_route::addressed_route(&self.entry, req)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // TAKEN for the one part of a violation's sentence the shared renderer cannot
        // derive: a modelled `@pattern` is a FIND expression, while the expression a
        // refusal REPORTS is that constraint's whole-value form (see
        // [`validation_message`]). Everything else about the refusal — the envelope, every
        // other clause, and withholding a `@sensitive` member's value — stays the
        // framework's, and a refusal reporting no pattern keeps its wording untouched,
        // which is what `None` asks for.
        //
        // This seam is handed the violations and no request, so the one clause whose
        // wording depends on the operation that was named — the `@range` a profile search
        // refuses — is worded ahead of it by [`ranged_body_members`], where the operation is
        // known.
        validation_message::reworded(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it.
        //
        // The STATUS, the headers and the wording stay the generated entry's: this service
        // states nothing of its own about a request it does not serve. Only the BODY is this
        // service's, and by the same rule every other failure of it follows
        // ([`rest_json_error_body`]): a `restJson1` failure names its error shape in
        // `x-amzn-errortype`, so its body carries the shape's own members and no
        // discriminator. The shared pre-dispatch renderer writes one for every service it
        // serves, and this is the seam that owns a routing failure's answer here. (The one
        // address this service serves that the model does not describe — a domain's data
        // portal — is answered through `override_operation` instead, so that the router
        // authenticates its caller; see [`data_portal`].)
        Some(rest_json_error_body::with_served_error_body(
            smithy_server_runtime::ErasedServiceDefinition::routing_error_response(
                &self.entry,
                req,
            ),
        ))
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering.
        //
        // NOT taken, unlike the routing seam above: this one is handed the failure by
        // shared reference and no request, so the entry's own renderer — which consumes
        // the failure and reads the request's protocol — cannot be called from here, and
        // re-deriving a body would state the failure a second way. The body that renderer
        // writes stays as it writes it.
        let _ = error;
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own restJson1 codec, with the differences the shared renderer cannot
        // express: a failure's body carries the error shape's own members and nothing else,
        // because this protocol names the shape in a header (see `rest_json_error_body`),
        // and a success body carries the member the live wire renders that the model
        // snapshot does not declare (see `recorded_response_members`). Borrowed from the
        // field built in `new`, never constructed per request.
        Some(&self.protocol)
    }
}
