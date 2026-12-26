// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-credentialbrokercontrol-awstesseracontrolplane` service: how it claims requests and how it words the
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

mod collection_clauses;

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The member an untag request names the tag keys to remove in
/// (`smithy_query(query="operation",operation="UntagResource")`), whose value is the
/// request context an authorization decision about tagging reads.
const TAG_KEYS_MEMBER: &str = "tagKeys";

/// The condition key that request context is read under, and the sentence a request
/// carrying none of it is refused with: fixed text naming the key and nothing of the
/// request.
const TAG_KEYS_CONTEXT_ABSENT: &str = "Context key aws:TagKeys is required but is not present";

/// Whether `violation` says the request named NO tag key at all: the `tagKeys` member
/// carrying fewer entries than the one its `@length` minimum requires, or absent
/// altogether.
///
/// A list LONGER than permitted, or a key that breaks a bound of its own, is a value
/// the request did supply, and is left to the shared constraint wording below; only a
/// request that supplies no key at all supplies no context for the decision.
fn names_no_tag_key(violation: &Violation) -> bool {
    violation.path == TAG_KEYS_MEMBER
        && matches!(
            violation.kind,
            ViolationKind::MinLength(_) | ViolationKind::MissingRequiredMember
        )
}

/// The `com-amazonaws-credentialbrokercontrol-awstesseracontrolplane` emulated service: the generated [`ServiceDefinition`] plus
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
        // This service's `sigv4Name` is the one the CredentialBroker DATA plane signs with
        // too, so the resolved routing key alone cannot tell the two apart and both would
        // claim every request — which is answered by neither. The models can tell them apart:
        // each binds its operations to URIs of its own, so a request is this plane's only when
        // its first path segment is one this model declares (`crate::ROUTE_PATH_SEGMENTS`,
        // matched by exact segment equality), and a request naming no operation of this plane
        // is answered in this service's own envelope rather than as an unattributable one.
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
        // Whether the caller may tag at all is decided before the request's values are
        // weighed, and an untag request supplies the tag keys it names as the request
        // context that decision reads: a request naming NONE supplies no such context,
        // so what it earns is the refusal naming the context key that is not present
        // rather than the bound the empty list fell outside of. It is stated here
        // because the framework refuses the request before the handler is reached.
        if let Refusal::Invalid(violations) = refusal {
            if violations.iter().any(names_no_tag_key) {
                return Some(Refused {
                    // The modelled 400 of this service, which is what carries the
                    // refusal whichever layer refused the request.
                    code: "ValidationException".to_string(),
                    message: TAG_KEYS_CONTEXT_ABSENT.to_string(),
                });
            }
        }
        // EVERY OTHER refusal is the walk's own. The centralized walk calls this on a
        // framework-level refusal (an absent required member, or a value outside a
        // declared bound) so this service can state it the way its API states one: the
        // envelope AWS answers a boundary refusal in, over clauses that name the member
        // and the requirement and state NO value — neither the bytes the request carried
        // nor the `null` the walk writes for an absent member — and that quote a
        // `@pattern` requirement as the expression itself, without the anchors a
        // whole-value pattern wraps it in.
        //
        // One further grouping: a constraint declared on the ELEMENT shape of a
        // COLLECTION — a list's member, a map's value — is stated at the COLLECTION
        // MEMBER, with that shape's whole declared constraint set nested in brackets and
        // with no element position, no key and no value, so one offending collection is
        // ONE validation error ([`collection_clauses`], which reads the sets off this
        // service's own input schemas).
        //
        // The envelope, the member paths, the clause count and every requirement stay
        // the framework's shared wording, so a constraint class it gains later cannot
        // arrive here with a sentence of this crate's own. The ONE exception is the
        // branch above, and it is not a constraint class: a request that names no tag
        // key never reaches the layer that weighs values, because whether the caller
        // may tag at all is decided from the context those keys ARE — so the sentence
        // belongs to that earlier decision rather than to the bound the empty list also
        // falls outside of.
        ::service_common::validation_message::aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
            refusal,
            ::service_common::validation::unanchored,
            // A clause of this service quotes no value, so a grouped one quotes no
            // collection either.
            |_| None,
            |_| true,
            collection_clauses::list_element_set,
            collection_clauses::map_value_clause,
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
