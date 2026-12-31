// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-georoutes-routesservice` service: how it claims requests and how it words the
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
//!   generated routing table. This service returns `Some(op)` for every modelled
//!   operation, serving each through the `validation::ModelledValidation` front so a
//!   refused input is stated in the modelled `ValidationException`.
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
//! # How this service refuses a request before a handler runs
//!
//! Every modelled operation is served through the [`validation::ModelledRefusal`] layer, which
//! takes IAM's decision on the action first — so a caller no policy allows is refused before
//! any of its input is judged, as each handler's own first statement does — and then completes
//! a refusal the framework rendered for this service's error code into the whole modelled
//! `ValidationException`: `Message`, `Reason` and `FieldList` together, which
//! [`smithy_server_runtime::Refused`] cannot carry. The shape itself is built in
//! [`Self::override_refusal`] below, the one seam the violations reach. See the `validation`
//! module for the plumbing and for which rules such a refusal states.

mod validation;

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-georoutes-routesservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The one [`validation::ModelledRefusal`] every modelled operation of this service is
    /// served through: neither the authorization decision nor a modelled constraint is about
    /// which operation was asked, so there is one layer rather than one per operation.
    modelled_refusal: validation::ModelledRefusal<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            modelled_refusal: validation::ModelledRefusal::new(Arc::clone(&engine)),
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
        // Every modelled operation is served through the one `ModelledRefusal` layer, so a
        // caller IAM does not allow is refused before its input is read, and a refusal the
        // framework renders for this service's error code is completed into the whole modelled
        // `ValidationException`. A request neither decision answers is served by the routing
        // table exactly as it would have been; a request that table cannot serve is DECLINED
        // here, so the router answers it as the unroutable request it is
        // ([`::service_common::restated_refusal::routes`]).
        ::service_common::restated_refusal::routes(&self.entry, req)
            .then_some(&self.modelled_refusal as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent required
        // member, or a value outside a declared bound) BEFORE any handler runs, and it is the
        // only seam the violations reach. This service words such a refusal the way its
        // handlers do: the modelled `ValidationException`, and a sentence that names the
        // member at fault in the model's own spelling and states the rule it broke, quoting
        // none of the rejected value — never the generic constraint-validator envelope, which
        // names members by a spelling no caller of this service ever sees. That wording lives
        // once in `crate::state`, so a rule caught at the boundary and the same rule caught in
        // a handler read alike.
        //
        // `Refused` is an error code and a message, so the `Reason` and `FieldList` the model
        // marks @required cannot be returned here: the WHOLE shape is noted for this request
        // instead, and written onto the refusal by the `validation::ModelledRefusal` layer
        // once the framework has rendered it. The code and the message below are what that
        // renderer states in the meantime, so a refusal the serializer cannot render still
        // carries this service's own code and this rule's own sentence.
        match refusal {
            Refusal::Invalid(violations) => {
                let exception = validation::boundary_exception(violations)?;
                let message = exception.message.clone();
                ::service_common::restated_refusal::note_stated_refusal(
                    validation::stated_refusal(exception),
                );
                Some(Refused {
                    code: validation::VALIDATION_EXCEPTION_CODE.to_string(),
                    message,
                })
            }
            // An unauthenticated caller is not an input-validation failure, and a
            // refusal the framework cannot describe structurally keeps its wording.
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
