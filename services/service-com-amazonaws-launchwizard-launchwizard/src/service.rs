// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-launchwizard-launchwizard` service: how it claims requests and how it words the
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
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The route that serves the ICON of a workload catalogue entry at the signed address
/// `GetWorkload` hands out for it. See the module docs of that file: the icon is an
/// artifact this emulator serves, so its address names this emulator and this route
/// answers it.
pub(crate) mod workload_icon;

/// How the one operation whose model declares no `ValidationException` states a request
/// the framework refused before its handler ran. See that module's docs.
pub(crate) mod modelled_refusal;

/// The `com-amazonaws-launchwizard-launchwizard` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Serves the signed addresses `GetWorkload` hands out for a catalogue entry's icon.
    /// Claimed through [`Service::override_operation`], which hands it the requests it
    /// claims (see [`workload_icon`]).
    workload_icon: workload_icon::WorkloadIconRoute<Eng>,
    /// Serves the version read behind the wrapper that states a pre-handler refusal of it
    /// in the one client error its own model declares (see [`modelled_refusal`]). Claimed
    /// through [`Service::override_operation`]; every request it does not refuse goes to
    /// the generated operation in the routing table.
    pattern_version_refusal: modelled_refusal::PatternVersionRefusal<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            workload_icon: workload_icon::WorkloadIconRoute::new(engine),
            pattern_version_refusal: modelled_refusal::ModelledRefusal::new(),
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
        // The fetch of a catalogue entry's ICON, which the generated table cannot serve:
        // the model binds no operation to that path, because an icon is the artifact a
        // `WorkloadData` member points at rather than an API call (see [`workload_icon`]).
        if self.workload_icon.claims(req).is_some() {
            return Some(&self.workload_icon as &dyn ErasedOperation);
        }
        // The version read, whose model declares no `ValidationException`: a request the
        // framework refuses before its handler runs is answered under the one client
        // error that operation DOES declare, rather than under a code it does not (see
        // [`modelled_refusal`]). Keyed by the protocol's own routing key, so a request
        // the model names no operation for resolves to nothing here and keeps the
        // framework's routing failure.
        let key = self.entry.protocol().routing_key(req).ok()?;
        if self.pattern_version_refusal.claims(key) {
            return Some(&self.pattern_version_refusal as &dyn ErasedOperation);
        }
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) before any handler
        // runs. Every operation whose refusal is answered from here declares
        // `ValidationException` (HTTP 400), which is also the code the framework names by
        // default — so the code is restated here deliberately, because the message is
        // replaced and a client branches on the pair. The ONE operation whose model
        // declares no `ValidationException` is served behind [`modelled_refusal`], which
        // states a refusal of it in the one client error its own model declares, so no
        // refusal of that operation reaches this hook; a failure of it that is no refusal
        // at all — a body the codec cannot read — still renders the framework's own
        // answer, here as everywhere.
        //
        // The message is this service's validation report (see
        // `crate::state::validation_report`): how many members failed, then one clause
        // per member naming the member's path and the requirement it failed, with no
        // rejected value echoed back, a `@pattern` unanchored, and a failing list
        // element reported at its collection with that collection's composed element
        // constraints. Authentication refusals, and a refusal that names no violation
        // at all, keep the framework's wording (`None`).
        match refusal {
            Refusal::Invalid(violations) if !violations.is_empty() => Some(Refused {
                code: "ValidationException".to_string(),
                message: crate::state::validation_report(violations),
            }),
            _ => None,
        }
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
