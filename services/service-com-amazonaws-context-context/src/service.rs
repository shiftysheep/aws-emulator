// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-context-context` service: how it claims requests and how it words the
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

use crate::ops::agentic_retrieve_stream::{AgenticRetrieveStream, AGENTIC_RETRIEVE_STREAM};
use service_common::event_stream::EventStreamRoute;
use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// How AWS Context states a request its own boundary refused, or `None` to keep the
/// framework's wording.
///
/// The ENVELOPE is AWS's (`N validation error(s) detected: ` over one clause per violated
/// constraint, joined with `; `) and only two things about a CLAUSE are this service's own:
///
/// * a clause names the offending MEMBER PATH and the REQUIREMENT that member broke, and
///   NOTHING of the value the request carried — `Value at '<path>' failed to satisfy
///   constraint: <requirement>`. A requirement is what EVERY value of the member has to
///   satisfy rather than a report on the one value that did not, so the refusal reads the
///   same whatever a caller submitted: neither the bytes a present member sent (which a
///   caller can make arbitrarily long, and which a `@sensitive` member must never echo) nor
///   the `null` an absent member would otherwise be stated with;
/// * a `@pattern` requirement is quoted WITHOUT the `^`/`$` a whole-value pattern is written
///   with, so a caller that lifts the expression out of the message compiles the expression
///   this service publishes for the member rather than the model's own text.
///
/// Both hold for a constraint CLASS and not for an operation or a member, so every operation
/// of this service — and every member any of them gains — is refused in the same words.
/// Nothing else is chosen here: the envelope, the clause count, the member paths, the
/// `@pattern` rendering and every requirement are
/// [`service_common::validation_message`]'s and the framework's, so no class and no member
/// can drift into a sentence of its own.
///
/// The CODE travels with the message and is the shared renderer's `ValidationException`
/// (HTTP 400) — the error this model declares for the class, and what the framework already
/// answered — so only the words change.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own code and status, and nothing about it is this service's
/// to word.
fn refused(refusal: &Refusal) -> Option<Refused> {
    // `true` for EVERY member path: the value is withheld in every clause, whatever
    // constraint it broke and whether or not the model marks that member `@sensitive`.
    ::service_common::validation_message::aws_validation_refusal_withholding(refusal, |_| true)
}

/// The `com-amazonaws-context-context` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Serves `AgenticRetrieveStream`, whose output is a `@streaming` event-stream union.
    /// The generated `ErasedOperation` shim of such an operation declines the request (it
    /// cannot drive `serialize_as_event_stream<P>` through an object-safe `run`), so this
    /// copy is held behind an [`EventStreamRoute`] and routed by
    /// [`Service::override_operation`]. It owns the shared engine, so the graph it reads is
    /// the one every other handler of this service writes.
    agentic_retrieve_stream: EventStreamRoute<AgenticRetrieveStream<Eng>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            agentic_retrieve_stream: EventStreamRoute(AgenticRetrieveStream::new(Arc::clone(
                &engine,
            ))),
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
        // `AgenticRetrieveStream` answers an event-stream body, which the generated shim for
        // a `@streaming`-output operation cannot serialize — it declines the request — so
        // this seam routes it to the hand-authored handler, which reads its own request and
        // refuses a constraint violation in this service's own words.
        //
        // The request is recognised by the key the model's OWN route table resolves for it
        // (`POST /service/Context/operation/AgenticRetrieveStream`), not by a path written
        // here, so this seam cannot drift from the surface the model binds. Every other
        // request answers `None` and resolves through that same table.
        let key = self.entry.protocol().routing_key(req).ok()?;
        (key == AGENTIC_RETRIEVE_STREAM)
            .then_some(&self.agentic_retrieve_stream as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording. The one sentence this service states for that class lives in
        // `refused` below, beside the reasons it states it that way.
        refused(refusal)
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

#[cfg(test)]
mod tests {
    use super::refused;
    use smithy_server_runtime::{Refusal, Violation, ViolationKind};

    /// One violation of `kind` at `path`, carrying the value a request sent.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("submitted".to_owned()),
            sensitive: false,
        }
    }

    /// Only an input-constraint refusal is this service's to word: an authentication
    /// refusal keeps the framework's own code and wording, so a caller still branches on
    /// the failure it actually had. The wire-level counterpart, over real operations, is
    /// `tests/all/validation_message_wording.rs`.
    #[test]
    fn an_authentication_refusal_keeps_the_frameworks_wording() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
    }

    /// The chosen message travels with the code the model declares for the class, so a
    /// client branching on `ValidationException` still finds it.
    #[test]
    fn a_constraint_refusal_keeps_the_modelled_code() {
        let stated = refused(&Refusal::Invalid(vec![violation(
            "name",
            ViolationKind::MinLength(3),
        )]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.code, "ValidationException",
            "the code stays the modelled one, got {:?}",
            stated.code
        );
        assert!(
            !stated.message.contains("submitted"),
            "the clause states no value, got {:?}",
            stated.message
        );
    }
}
