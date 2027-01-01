// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-networkmanager-networkmanager` service: how it claims requests and how it words the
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
//! What this file wires in beside those seams is the FRONT DOOR this API is published
//! behind — the stages the layer ahead of every operation takes, and the answers it states
//! for a caller it cannot verify and for a call it has no resource to authorize. The
//! generated entry is wrapped in that door's definition wrapper, which is the one seam
//! handed the authentication layer's verdict; see [`front_door`] for the rules and for where
//! each is stated.

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service, Violation,
};
use std::sync::Arc;

/// How a listing serves the PAGE SIZE it was asked for, where the surface serving it reads
/// that page size other than as the model's own bound on the member. See that module's own
/// docs.
mod page_size_bounds;

/// The stages the layer AHEAD of every operation takes — who is calling, and which resource
/// the call is authorized against. See that module's own docs.
mod front_door;

/// Which member of an error body this service reports a failure's text in, and the one seam
/// every answer of every operation passes through to get there. See that module's own docs.
mod error_detail_member;

/// The FORM the `x-amzn-errortype` header names a failure's error shape in: the bare shape
/// name, with no namespace in front of it and no service-stack locator behind it. See that
/// module's own docs.
mod error_shape_locator;

/// Which operation this endpoint places a request on whose request LINE names one of its routes
/// but which leaves out a query parameter that operation declares `@required`. See that module's
/// own docs.
mod required_parameter_routes;

/// This service's answer to the one question other services ask about its resources: whether
/// the account holds the core network an ARN names. See that module's own docs.
mod core_network_owner;

use ::service_common::validation_message::aws_validation_refusal_withholding_violations_with;
use error_detail_member::ServedAnswers;
use front_door::FrontDoorDefinition;

/// The `com-amazonaws-networkmanager-networkmanager` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with the one framework-level refusal this endpoint words itself
    /// wrapped: the authentication layer's verdict about the CALLER, which the front door
    /// ahead of this API states as its own HTTP 401 `UnauthorizedException` ([`front_door`]).
    entry: FrontDoorDefinition<crate::ServiceDefinition<Eng>>,
    /// The one seam every answer of every operation of this service passes through: it serves
    /// the operation the service names for the request — the page-size front of a listing that
    /// has one ([`page_size_bounds`]), otherwise the generated routing table's own entry — and
    /// states the two rules this service's answers carry over the one the framework rendered:
    /// the member a failure's text travels in ([`error_detail_member`]) and the form its error
    /// shape is named in ([`error_shape_locator`]).
    served_answers: ServedAnswers,
    /// The answer the same door gives a request that addresses a network scope by a value
    /// that is not an id of one, served INSTEAD of the operation the request named: it has no
    /// scope to authorize the caller against ([`front_door`]).
    unauthorized_target: ::service_common::front_door::UnauthorizedTarget,
    /// The answer that door gives a request on the one route it binds nothing for, served
    /// INSTEAD of the operation the model names for it: the door cannot place the request on
    /// an action to authorize at all, so no resource is resolved for it ([`front_door`]).
    unauthorizable_request: front_door::UnauthorizableRequest,
}

/// One [`page_size_bounds::PageSizeBounds`] per operation named, keyed by the operation's own
/// `Operation::NAME` — the key the router resolves a request to, read off the operation
/// rather than spelled out, so an operation cannot be registered under a key the router will
/// not resolve.
macro_rules! page_size_front {
    ($($op:ty),+ $(,)?) => {{
        let mut front: std::collections::HashMap<&'static str, Box<dyn ErasedOperation>> =
            std::collections::HashMap::new();
        $(
            front.insert(
                <$op as smithy_server_runtime::Operation>::NAME,
                Box::new(page_size_bounds::PageSizeBounds::<$op>(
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
        // This service OWNS the account's core networks, so it records itself as their owner on
        // the shared engine: a service that merely takes a core network's ARN as an input
        // resolves that reference against this store rather than against a copy of it
        // ([`core_network_owner`]).
        core_network_owner::registering(&engine, crate::state::SERVICE_CODE);
        Self {
            entry: FrontDoorDefinition::new(crate::ServiceDefinition::new(engine)),
            // The listings whose page size this service reads other than as the model's own
            // bound on the member: the listing of SSE connects, which reads it off the request
            // line and pages by a cap below the modelled maximum, and the network-scope
            // listings, whose refusal carries the field list a caller reads it through
            // (`crate::state::caps_page_size` / `crate::state::states_page_size_range`).
            // Every other listing — the rest of the SSE-connect slice included — keeps the
            // constraint walk's own clause over the modelled range, which `override_refusal`
            // below already words as AWS words it.
            served_answers: ServedAnswers::new(page_size_front![
                crate::ops::list_sse_connects::ListSseConnects<Eng>,
                crate::ops::list_network_scopes::ListNetworkScopes<Eng>,
                crate::ops::list_network_scope_principals::ListNetworkScopePrincipals<Eng>,
            ]),
            unauthorized_target: ::service_common::front_door::UnauthorizedTarget,
            unauthorizable_request: ::service_common::front_door::UnauthorizableRequest,
        }
    }
}

/// The operation this service names for `req`: the one its generated routing table resolves, or
/// the one the request LINE names for a route whose required query parameter the request left out
/// ([`required_parameter_routes`]). `None` for a request that names no operation of this service
/// at all.
///
/// The ONE reading of that, taken both where a request is CLAIMED for this service's answer seam
/// and where it is SERVED through it, so the two cannot resolve different operations.
pub(crate) fn named_operation<'r>(
    definition: &dyn ErasedServiceDefinition,
    req: &'r aws_smithy_runtime_api::http::Request,
) -> Option<&'r str> {
    definition
        .protocol()
        .routing_key(req)
        .ok()
        .filter(|key| definition.routing_table().get(key).is_some())
        .or_else(|| required_parameter_routes::addressed_route(req))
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
        // The stage ahead of the operation: the door resolves the network scope a request
        // addresses before it dispatches anything, and a value that is not an id of a scope
        // leaves it nothing to authorize the call against, so it is refused there rather than
        // answered about the resource ([`front_door`]). It is read first, because authorizing
        // the call comes before reading what the call says — and ahead of the stage below,
        // because a path that addresses no resource of the kind it names is refused whatever
        // route carries it.
        if front_door::names_no_network_scope(req.uri()) {
            return Some(&self.unauthorized_target);
        }

        // The stage behind it: WHICH action the door would authorize. It derives that from the
        // request line, and the one route this endpoint binds nothing for names no action at
        // all, so a request on it is refused there — before the operation the model names for
        // it is dispatched, so nothing about the resource the path addresses is read
        // ([`front_door`]).
        if front_door::names_no_authorizable_operation(req.method(), req.uri()) {
            return Some(&self.unauthorizable_request);
        }

        // Every operation is served through the one seam that states the two rules this
        // service's answers carry over the one the framework rendered — the member a failure's
        // text travels in ([`error_detail_member`]) and the form its error shape is named in
        // ([`error_shape_locator`]) — which is also where a listing whose page size this service
        // reads other than as the model's own bound on the member is served through its
        // `PageSizeBounds` front. Both delegate to the operation the generated routing table
        // names, so what a request is answered with — a success, a modelled error, a refusal the
        // walk raised — is still the framework's own.
        //
        // A request whose routing key names no modelled operation is left alone, so the
        // framework renders its own routing failure — EXCEPT one whose request line names a route
        // of this endpoint and whose only unresolved half is a query parameter the route's
        // operation requires and the request left out, which is that operation's to refuse about
        // the member ([`required_parameter_routes`]).
        named_operation(&self.entry, req)?;
        Some(&self.served_answers)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Network Manager states a constraint violation WITHOUT the value that broke
        // it: the clause names the member path and the requirement only, so no
        // caller-supplied value — of any length — is echoed back into a client's logs.
        // The code stays the modelled `ValidationException` (HTTP 400), which is what
        // the framework would have answered; only the value half of each clause goes.
        //
        // A member that was ABSENT has no submitted value to withhold, and the `null`
        // the framework writes for it states that absence rather than echoing anything,
        // so such a clause is left as the framework wrote it. A `@pattern` requirement
        // is quoted as the MODEL writes the expression, anchors included, which is how
        // this service's refusals spell it.
        //
        // An authentication refusal is not an input-constraint failure and is not worded
        // here at all: the front door states it itself, at the one seam handed that verdict
        // ([`front_door`]).
        //
        // The SSE CONNECT surface is the one exception, and is asked FIRST: its recorded
        // refusals are a sentence of its own rather than this envelope
        // (`crate::state::sse_surface_refusal`), which claims only a refusal every violation
        // of which it states. Everything it leaves falls through to the envelope below.
        if let Some(stated) = crate::state::sse_surface_refusal(refusal) {
            return Some(stated);
        }
        aws_validation_refusal_withholding_violations_with(
            refusal,
            |pattern: &str| pattern.to_string(),
            |violation: &Violation| violation.value.is_some(),
        )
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
