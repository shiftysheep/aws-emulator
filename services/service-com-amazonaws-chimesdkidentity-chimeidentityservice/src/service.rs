// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-chimesdkidentity-chimeidentityservice` service: how it claims requests and how it words the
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
//! ## What every client error of this service carries
//!
//! Every client-error body of the Amazon Chime family names the request it answers in a
//! `RequestId` member, beside the `Code` and `Message` the models declare: no model declares
//! it, so no handler can set it — it belongs to the service's error ENVELOPE, and is written
//! once here for every answer rather than per operation. This service is also the family's
//! declared owner of the generic `/tags` space (see `can_handle`), so the refusals it serves
//! for ANY member's resource carry it too. The shared request-id report
//! ([`service_common::query_error_envelope`]) writes it at both seams that can answer: the
//! wrapper around the modelled operations, and the wrapper around the framework-level
//! renderers, so a response an operation produced and a response no operation produced name
//! their request alike. A success is left untouched: its body is the modelled output.

use service_common::query_error_envelope::{
    with_request_id_error_member_named, RequestIdEnvelopeDefinition, RequestIdReportedOperation,
};
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The family's shared `/tags` routes, served so that a clause about a tag KEY LIST states
/// the member the model declares and the keys the request sent.
mod shared_tagging_refusals;

/// This service mounted behind the production router, which every unit test of this crate
/// that drives an operation end to end goes through rather than wiring the front door again.
#[cfg(test)]
pub mod test_support;

/// The member this service's JSON error bodies name the request they answer in.
///
/// Capitalized, beside the `Code` and `Message` the model declares capitalized
/// (`smithy_query(query="shape", shape="BadRequestException")`), which is how the recorded
/// error bodies of this family spell it. The id itself is minted per response by the shared
/// report; nothing here states its form.
const REQUEST_ID_MEMBER: &str = "RequestId";

/// How one response of this service names the request it answers: the `RequestId` member of
/// its JSON error body.
///
/// A `Report` the service hands BOTH seams that can answer — the wrapper around every
/// modelled operation and the wrapper around the framework-level renderers — so a response an
/// operation produced and a response no operation produced name their request the same way.
fn report_request_id(
    resp: aws_smithy_runtime_api::http::Response,
) -> aws_smithy_runtime_api::http::Response {
    with_request_id_error_member_named(resp, REQUEST_ID_MEMBER)
}

/// This service's own `aws.api#service$endpointPrefix`, the name that identifies it
/// among the six services that sign as `chime`.
///
/// Source: `smithy_query(query="service_info",
/// model_path="services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/\
/// smithy-model/com-amazonaws-chimesdkidentity-chimeidentityservice.json")` —
/// `awsService.endpointPrefix`.
const OWN_ENDPOINT_PREFIX: &str = "identity-chime";

/// The `com-amazonaws-chimesdkidentity-chimeidentityservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with its framework-level error renderers wrapped so a response
    /// no operation produced names the request it answers too.
    entry: RequestIdEnvelopeDefinition<crate::ServiceDefinition<Eng>>,
    /// Every modelled operation of this service, served exactly as the generated routing
    /// table serves it and then reported through [`report_request_id`], so no answer leaves
    /// without naming the request it answered.
    reported: RequestIdReportedOperation,
    /// The family's shared `/tags` routes, served through that same delegation behind the
    /// wrapper that reads the collection a constraint clause quotes off the request
    /// ([`shared_tagging_refusals`]). Keyed by the routing key the protocol resolves — the key
    /// the generated table uses — and built once here, because [`Service::override_operation`]
    /// hands back a borrow of it.
    tagging: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// Mounting this service also STATES, in the Amazon Chime family's shared ARN-keyed tag
    /// directory, which resource KINDS it mints at all: that is a fact about the service
    /// rather than about what a caller has done with it, and the family's generic `/tags`
    /// routes are served by whichever member a request addressed, which cannot read this
    /// service's store. Without the statement that member takes every ARN of one of these
    /// kinds at its word until the first create of that kind has run, and reports a resource
    /// nothing was ever created at as a live, untagged one — while this service's own endpoint
    /// refuses the very same ARN. Which ARNs of those kinds are LIVE is the other half, and it
    /// is the creates and deletes that state it (`crate::state::tagging_arn`).
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        if let Some(directory) = crate::state::chime_tags(&*engine) {
            crate::state::publish_owned_resource_kinds(&directory);
        }
        Self {
            entry: RequestIdEnvelopeDefinition::reporting(
                crate::ServiceDefinition::new(engine),
                report_request_id,
            ),
            reported: RequestIdReportedOperation::new(report_request_id),
            tagging: shared_tagging_refusals::operations::<::engine::InMemoryEngine>(),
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
        // (`chime`, `media-pipelines-chime`, `meetings-chime`, `messaging-chime`,
        // `voice-chime`). The router resolves a request's routing key from the SigV4
        // credential scope first, so all six see the key `chime`: claiming on the signing
        // name alone makes every one of them a claimant for every one of the others'
        // requests, and the router — which refuses rather than guesses — answers
        // `500 AmbiguousService` for ALL of it, including this service's own
        // `/app-instances` traffic.
        //
        // So the claim is keyed on what identifies ONE service: the endpoint the request
        // addresses, and failing that this model's own URI path space. That rule, and the
        // readers for the path spaces the family shares, live once in `service-common`.
        //
        // This model owns the `/app-instances` resource space it shares with Chime SDK
        // Messaging, which binds only the streaming-configuration sub-space of it — so
        // this service claims the COMPLEMENT of that one sub-space. It is also the
        // family's declared owner of the generic `/tags` space five of the six bind
        // identically, which it can serve for ANY member's resource because the tags live
        // in the family's shared ARN-keyed directory rather than in this service's own
        // state — see `chime_family`.
        service_common::chime_family::claims_chime_family_request(
            parts,
            OWN_ENDPOINT_PREFIX,
            crate::ROUTE_PATH_SEGMENTS,
            |parts| {
                let path = parts.uri.path();
                (service_common::chime_family::addresses_app_instance_space(path)
                    && !service_common::chime_family::addresses_app_instance_streaming_configurations(
                        path,
                    ))
                    || service_common::chime_family::claims_shared_tagging_space(
                        parts,
                        OWN_ENDPOINT_PREFIX,
                    )
            },
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the operation handed back serves the request through the very row
        // of the generated routing table the protocol resolves for it, and only reports the
        // request id on whatever that row answered — a success, a modelled error, or a
        // constraint refusal raised while the operation was being served. A request the
        // table does not answer declines here exactly as it would there, leaving the
        // router's routing-error path (itself reported through the wrapped entry) unchanged.
        //
        // A request in the family's SHARED tagging space is served through that same
        // delegation, behind the wrapper that reads the collection a constraint clause quotes
        // off the request ([`shared_tagging_refusals`]): the clause a tag key outside its
        // declared bounds earns names the member the model declares and the keys the caller
        // sent, which no wording seam can state because it is handed the violations alone.
        if !self.entry.routes(req) {
            return None;
        }
        // The three rows of that table are the tagging space's own operations, so the key the
        // protocol resolved is what decides it: a request of any other operation finds no row
        // and is served through the delegation above, exactly as before.
        if let Some(operation) = self
            .definition()
            .protocol()
            .routing_key(req)
            .ok()
            .and_then(|key| self.tagging.get(key))
        {
            return Some(operation);
        }
        Some(&self.reported as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // This service answers the `ValidationException` envelope the framework already
        // renders — same 400, same code, same `N validation error(s) detected:` prefix,
        // same member paths, same echoed value — with TWO renderings of its own.
        //
        // One: a `@pattern` requirement is quoted as the expression a value has to satisfy,
        // WITHOUT the `^` / `$` the model wraps it in to turn Smithy's find into a
        // whole-value match. That wrapping is how the model spells "the whole value
        // matches", not part of the character grammar the service publishes, so a client
        // that lifts the expression out of the message and re-validates locally gets the
        // one the service advertises rather than a doubly anchored one. The CHECK is
        // unchanged: it still runs the model's pattern as written, anchors included.
        //
        // Two: a clause about a member whose own `@length` a COLLECTION broke states that
        // collection, which the framework's walk cannot — it checks the bound before it
        // descends into the elements, so all it has is its own `<n> items` / `<n> entries`
        // size summary, wire text no caller sent. Where that summary states ZERO the
        // collection is settled by the summary alone (an empty list is `[]`, an empty map
        // `{}`), which is the whole of what this seam — handed the violations and not the
        // request they were found in — can restore, so an EMPTY collection is stated and a
        // clause about a longer one keeps the framework's own text. It matters on the
        // family's shared tagging routes above all: this service is their declared owner, so
        // a tag list or key list sent empty for ANY member's resource is refused here.
        //
        // Both renderings are shared by every service on a JSON protocol (this one answers
        // restJson1), so they are reached in `service-common` rather than spelled here, and
        // they cover every `@pattern`-constrained and every collection-valued member of
        // every operation this service models — not the one a recording happened to break. A
        // pattern the model does NOT wrap in that pair is quoted exactly as written.
        ::service_common::validation_message::aws_validation_refusal(&stating_empty_collections(
            refusal,
        ))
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

/// `refusal` with the value half of a clause about an EMPTY collection restored to the
/// collection the request carried.
///
/// The one half of the collection rule this seam can serve: it is handed the violations and
/// not the request they were found in, and the framework's own size summary (`0 items`,
/// `0 entries`) settles an empty collection completely — an empty list renders `[]` and an
/// empty map `{}` — so the restoring rule itself is the shared
/// [`::service_common::validation_message::quoting_an_empty_submitted_collection`] and nothing
/// about how a collection renders is decided here. A summary stating any other size needs the
/// request's own elements and keeps the framework's text, and so does every clause of another
/// class. A refusal that is not a constraint refusal is handed back as it came.
fn stating_empty_collections(refusal: &Refusal) -> Refusal {
    let Refusal::Invalid(violations) = refusal else {
        return refusal.clone();
    };
    Refusal::Invalid(
        violations
            .iter()
            .cloned()
            .map(::service_common::validation_message::quoting_an_empty_submitted_collection)
            .collect(),
    )
}
