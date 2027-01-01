// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-credentialbroker-awstesseradataplane` service: how it claims requests and how it words the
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

pub mod consent_page;

/// The `com-amazonaws-credentialbroker-awstesseradataplane` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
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
        // This signing name is SHARED with the control plane of the same API, whose own
        // `sigv4Name` is this one too, so the routing key alone cannot tell the two apart and
        // both would claim every request. The models can: each binds its operations to URIs of
        // its own, so a request is this plane's only when its first path segment is one this
        // model declares (`crate::ROUTE_PATH_SEGMENTS`, matched by exact segment equality).
        //
        // Every request this service serves is a call of a modelled operation, authenticated
        // by the framework's own walk: the consent address it publishes in
        // `authorizationUrl` ([`consent_page`]) names a step performed wherever the end user's
        // identity provider performs it, and this emulator answers nothing there.
        ::service_common::claims_request(
            parts,
            self.entry.identity().signing_name(),
            crate::ROUTE_PATH_SEGMENTS,
            None,
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (a member the request
        // had to carry and did not, or a value outside a declared bound) so this plane can
        // state it the way its API states one: AWS's envelope over clauses that name the
        // member and the requirement, with a `@pattern` requirement quoted as the expression
        // itself — without the anchors a whole-value pattern wraps it in — and with the
        // submitted value stated for every member except the ones that carry CREDENTIAL
        // material ([`withholds_submitted_value`]).
        //
        // The envelope, the member paths, the clause count and every requirement stay the
        // framework's shared wording, so a constraint class it gains later cannot arrive here
        // with a sentence of this crate's own.
        ::service_common::validation_message::aws_validation_refusal_withholding(
            refusal,
            withholds_submitted_value,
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

/// Whether a refusal about the input member `member_path` states the value the request carried
/// there.
///
/// THE one seam this crate decides that by, for a refusal the framework rendered
/// ([`Service::override_refusal`] above) and for one a handler authored about a requirement the
/// framework cannot express ([`crate::state::missing_member_message`]) alike — so one member,
/// refused on two routes, is refused in one wording.
///
/// The value is withheld for the members whose value is CREDENTIAL material, because an error
/// body — and every log and trace that body reaches — is no place for one:
///
/// * `sessionUri`, the consent session's handle, which is a bearer value: whoever holds it can
///   complete that session's binding, and this plane is handed it by the end user's browser
///   rather than by the workload that started the session;
/// * `customState`, which the model marks `@sensitive`
///   (`smithy_query(query="operation", operation="StartOAuthSession")`) — the model saying the
///   same thing about the value the caller round-trips through the consent flow;
/// * `customParameters`, whose map VALUE shape the model marks `@sensitive` too
///   (`smithy_query(query="shape", shape="CustomParameters")`) — the same trait on the other
///   value a request carries through to the authorization server. A clause about one ENTRY of
///   that map is withheld whichever half it is about: a refusal path carries member names and
///   collection steps, not which half of an entry it reached, so a key clause cannot be told
///   from a value clause — the reading
///   [`::service_common::sensitive_members`] states for every service.
///
/// Every other member keeps the value half the framework writes, so a refusal still says which
/// value was refused wherever naming it discloses nothing.
pub(crate) fn withholds_submitted_value(member_path: &str) -> bool {
    // A path names the member inside the structures that hold it, and a clause about what sits
    // UNDER one of these members is a clause about that member's own value — a map entry is
    // named by the map member and then by its own step — so any step of the path decides, not
    // only the last one.
    member_path
        .split('.')
        .any(|step| matches!(step, "sessionUri" | "customState" | "customParameters"))
}

#[cfg(test)]
mod withholding_tests {
    use super::withholds_submitted_value;

    /// RULE: a refusal states no value for a member whose value the model marks `@sensitive`
    /// and for the session handle, at whatever depth the path names it — a custom parameter is
    /// named through the map member, so a clause about either half of one entry is withheld
    /// too — and keeps the value half for every other member.
    #[test]
    fn a_sensitive_member_is_withheld_at_whatever_depth_its_path_names_it() {
        // Rows span the shapes a refusal path takes: a top-level member, a member inside the
        // structure that holds it, both halves of a map entry, a collection element, and a
        // member whose NAME merely ends in or begins with a withheld one.
        let rows: &[(&str, bool)] = &[
            ("sessionUri", true),
            ("customState", true),
            ("customParameters", true),
            ("customParameters.vendorFlow", true),
            ("customParameters.1.member.key", true),
            ("session.sessionUri", true),
            ("credentialProviderArn", false),
            ("grantType", false),
            ("sessionBindingUrl", false),
            ("scopes.1.member", false),
            ("callerSessionUri", false),
            ("customStateMachine", false),
        ];

        for (path, withheld) in rows {
            assert_eq!(
                withholds_submitted_value(path),
                *withheld,
                "case {path:?}: expected withholds_submitted_value to be {withheld}, got {}",
                withholds_submitted_value(path)
            );
        }
    }
}
