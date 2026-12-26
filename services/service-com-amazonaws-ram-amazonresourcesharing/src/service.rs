// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-ram-amazonresourcesharing` service: how it claims requests and how it words the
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
//!   generated routing table. Return `Some(op)` to route one yourself. THIS service
//!   routes the operations that answer a modelled requirement for themselves through a front
//!   that stands before the framework's constraint walk ([`served_past_the_walk`]): the two
//!   that declare a permission version's template parameters, so the handler words a
//!   declaration typed outside the modelled value set ([`declared_parameter_type`]), and the
//!   resource-policy read, whose page-size maximum the service does not apply
//!   ([`unapplied_page_size_bound`]).
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. THIS service states the error class its model declares, and the sentence
//!   it words that requirement with where it has one ([`stated_value_sets`]).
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

mod declared_parameter_type;
mod served_past_the_walk;
mod stated_value_sets;
mod unapplied_page_size_bound;

use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

use crate::ops::create_permission::CreatePermission;
use crate::ops::create_permission_version::CreatePermissionVersion;
use crate::ops::get_resource_policies::GetResourcePolicies;
use served_past_the_walk::ServedPastTheWalk;

/// The error shape this service answers a request whose parameters it will not take.
///
/// "The operation failed because a parameter you specified isn't valid"
/// (`InvalidParameterException`, `@httpError 400`), which every operation of this service
/// declares (`smithy_query(query="digest")`). It is the only client-input error class this
/// model carries: the model declares NO `ValidationException`, so a refusal stated as one
/// would name a shape no client of this service can deserialize.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// State a request the framework refused before any handler ran as the error class this
/// service's model declares for it, in this service's own words where it has them, or `None`
/// to keep the framework's own wording.
///
/// A value outside a modelled constraint — a member the shape requires and the request left
/// out, a value past a declared bound, a value outside an enumerated type's value set — is
/// "a parameter you specified isn't valid", and that is the error class every operation of
/// this service declares for it ([`INVALID_PARAMETER_EXCEPTION`]). The framework's default
/// states it as the synthetic `ValidationException` this model does not declare, so the
/// code is restated here, for every operation and every constraint class at once.
///
/// The MESSAGE is this service's own sentence for the requirement it refused
/// ([`stated_value_sets`]) where this service words one, and otherwise the framework's own
/// (`N validation error(s) detected: ` over one clause per violation,
/// [`aws_smithy_schema_server::envelope`], handed the violations back unchanged) — so a
/// requirement with no sentence of this service's cannot drift from the clause, the member
/// paths or the requirements the walk reports.
///
/// An authentication refusal keeps the framework's wording: it is not an input-parameter
/// failure.
fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let message = stated_value_sets::stated_sentence(violations)
        .or_else(|| ::aws_smithy_schema_server::envelope(violations))?;
    Some(Refused {
        code: INVALID_PARAMETER_EXCEPTION.to_string(),
        message,
    })
}

/// The `com-amazonaws-ram-amazonresourcesharing` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The operations served in FRONT of the framework's constraint walk, held here as well
    /// as in the entry's table: each answers one modelled requirement for itself, either by
    /// wording its refusal in a way only the whole request can be worded in
    /// ([`declared_parameter_type`]) or by serving a request the model declares out of bounds
    /// and the service answers ([`unapplied_page_size_bound`]). Keyed by the routing key the
    /// protocol resolves — the key the generated table uses — and built from the SAME shared
    /// engine, so a wrapped operation reads and writes the one store. See
    /// [`served_past_the_walk`].
    served_past_the_walk: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation names below read as they did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        let mut served_past_the_walk = OperationRoutingTable::new();
        served_past_the_walk.add_operation(
            <CreatePermission<Eng> as Operation>::NAME,
            Box::new(ServedPastTheWalk::new(
                CreatePermission::new(Arc::clone(&engine)),
                declared_parameter_type::stated_by_the_handler,
            )) as Box<dyn ErasedOperation>,
        );
        served_past_the_walk.add_operation(
            <CreatePermissionVersion<Eng> as Operation>::NAME,
            Box::new(ServedPastTheWalk::new(
                CreatePermissionVersion::new(Arc::clone(&engine)),
                declared_parameter_type::stated_by_the_handler,
            )) as Box<dyn ErasedOperation>,
        );
        served_past_the_walk.add_operation(
            <GetResourcePolicies<Eng> as Operation>::NAME,
            Box::new(ServedPastTheWalk::new(
                GetResourcePolicies::new(Arc::clone(&engine)),
                unapplied_page_size_bound::unapplied_page_size_bound,
            )) as Box<dyn ErasedOperation>,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            served_past_the_walk,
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
        // The operations that answer a modelled requirement for themselves are served through
        // the wrapper that stands in front of the framework's constraint walk
        // ([`served_past_the_walk`]). The wrapper delegates every other request to the very
        // operation the generated table would have named, so nothing else about the routing
        // changes; a request whose key names any other operation is declined here and resolves
        // through that table.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.served_past_the_walk.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound). This service states it
        // as the input error class its model declares, with its own sentence for the
        // requirements it words and the framework's for the rest ([`stated_refusal`]).
        stated_refusal(refusal)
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
