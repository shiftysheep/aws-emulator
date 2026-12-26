// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-chime-ucbuzzconsoleservice` service: how it claims requests and how it words the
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
//! A sixth seam, `override_protocol`, is the one this service also takes: every timestamp
//! member of this model targets one timestamp shape that declares the `date-time` form, so
//! every instant this service carries is an RFC 3339 STRING rather than the epoch-seconds
//! number `restJson1` defaults to (see `override_protocol` below).
//!
//! ## What every client-error answer of this service carries
//!
//! Stated once here rather than per operation, because it holds for every failure this
//! service renders — the ones its handlers raise and the ones the framework refused before
//! any handler ran alike: the `Code` the model's error-code enum publishes for the error
//! class, and the `RequestId` the answer is correlated by ([`error_envelope`]).
//!
//! One class of value is refused before a request reaches this service at all, and names the
//! shape of the layer that refused it rather than one of this model's: a value the contract the
//! API PUBLISHES for the request does not admit ([`published_contract`]).

use service_common::query_error_envelope::RequestIdEnvelopeDefinition;
use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `Code` and the `RequestId` every client-error answer of this service carries.
mod error_envelope;

/// Which layer refuses a request this service will not serve, and what that refusal's clause
/// states.
mod published_contract;

/// The two page-size bounds a request of this endpoint is checked against.
mod published_page_size;

/// This service's own `aws.api#service$endpointPrefix`, the name that identifies it
/// among the six services that sign as `chime`.
///
/// It is the SHARED signing name itself: this is the original Amazon Chime endpoint, out
/// of which the five `*-chime` SDK endpoints were carved. That is why a `chime`-signed
/// request that names no endpoint at all is THIS service's — see `can_handle`.
///
/// Source: `smithy_query(query="service_info",
/// model_path="services/service-com-amazonaws-chime-ucbuzzconsoleservice/smithy-model/\
/// com-amazonaws-chime-ucbuzzconsoleservice.json")` — `awsService.endpointPrefix`.
const OWN_ENDPOINT_PREFIX: &str = "chime";

/// The `com-amazonaws-chime-ucbuzzconsoleservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with its framework-level error renderers wrapped so a response no
    /// operation produced carries this service's error envelope too ([`error_envelope`]).
    entry: RequestIdEnvelopeDefinition<crate::ServiceDefinition<Eng>>,
    /// Every operation of this service, served through that same envelope — and through the
    /// scope that tells the refusal seam which operation it is wording a refusal for
    /// ([`published_contract`]). Held here, never built per request, because
    /// [`Service::override_operation`] hands back a borrow of it.
    served: ::service_common::restated_refusal::RestatedRefusalOperation,
    /// This service's wire protocol: the model's own `restJson1`, with the `date-time` form
    /// every timestamp member of this model declares supplied at the codec seam. Built ONCE
    /// here, never per request, because [`Service::override_protocol`] hands back a borrow
    /// of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: RequestIdEnvelopeDefinition::reporting(
                crate::ServiceDefinition::new(engine),
                error_envelope::report_error_envelope,
            ),
            served: ::service_common::restated_refusal::RestatedRefusalOperation::new(
                error_envelope::restate,
            ),
            protocol: ::service_common::date_time_json::DateTimeRestJson::new(),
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
        // This service signs as `chime` — a signing name it SHARES with the five Amazon
        // Chime SDK services in this workspace, each of which serves its OWN endpoint
        // (`identity-chime`, `media-pipelines-chime`, `meetings-chime`,
        // `messaging-chime`, `voice-chime`). The router resolves a request's routing key
        // from the SigV4 credential scope first, so all six see the key `chime`: claiming
        // on the signing name alone makes every one of them a claimant for every one of
        // the others' requests, and the router — which refuses rather than guesses —
        // answers `500 AmbiguousService` for ALL of it, including this service's own
        // `/accounts` traffic.
        //
        // So the claim is keyed on what identifies ONE service: the endpoint the request
        // addresses, and failing that this model's own URI path space. That rule, and the
        // readers for the path spaces the family shares, live once in `service-common`.
        //
        // Two shared spaces are this service's. The telephony space
        // (`/phone-numbers`, `/phone-number-orders`, `/phone-number-countries`,
        // `/settings`, `/search`) is bound IDENTICALLY by the Chime SDK Voice model, so
        // no path tells the two apart — but this endpoint's `endpointPrefix` IS the
        // shared signing name, so a request that names no endpoint names this one, and
        // the Voice endpoint claims that space only when the request addresses
        // `voice-chime`. Under `/meetings`, which the Chime SDK Meetings endpoint owns,
        // this model binds only `/meetings/{MeetingId}/dial-outs`.
        service_common::chime_family::claims_chime_family_request(
            parts,
            OWN_ENDPOINT_PREFIX,
            crate::ROUTE_PATH_SEGMENTS,
            |parts| {
                let path = parts.uri.path();
                service_common::chime_family::addresses_shared_telephony_space(path)
                    || service_common::chime_family::addresses_meeting_dial_outs(path)
            },
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: every request is served by the very operation this service's own
        // generated routing table names for it, through the one layer every answer of this
        // service passes — the error envelope stated once for the whole service
        // ([`error_envelope`]), so no failure can leave without the `Code` a client branches
        // on and the `RequestId` it is correlated by. A
        // request the table does not answer declines here exactly as it would there, leaving
        // the router's routing-error path unchanged.
        self.entry.routes(req).then_some(&self.served as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // Amazon Chime states a request that breaks a rule its OWN model declares as
        // `BadRequestException` — "The input parameters don't match the service's
        // restrictions" — the HTTP 400 every operation in this service declares. The
        // framework's generic `ValidationException` is not a code a Chime client can
        // branch on, so both the code and the message are replaced here; the status
        // (400 for a refused value, 403 for an unauthenticated caller) stays with the
        // protocol, which owns it.
        //
        // ONE class of value is refused before the request reaches this service at all, and so
        // is NOT stated under one of its shapes: a value the contract the API PUBLISHES for the
        // request does not admit, which the validation layer in front refuses under its own
        // shape and with the published bound or value set in the clause
        // ([`published_contract`], which owns that split and what each clause states). The
        // envelope, the clauses, the member paths and the count stay the framework's either
        // way.
        match refusal {
            Refusal::Invalid(violations) => Some(published_contract::stated_refusal(violations)),
            // 403 in this service's model is `ForbiddenException`.
            Refusal::Unauthenticated => Some(Refused {
                code: "ForbiddenException".to_string(),
                message: "The client is permanently forbidden from making the request."
                    .to_string(),
            }),
            // `Refusal` is `#[non_exhaustive]`: a refusal this service has no modelled
            // answer for keeps the framework's own wording.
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // EVERY timestamp member of this model targets the one timestamp shape that declares
        // the `date-time` form (`smithy_query(query="shape", shape="Iso8601Timestamp")`), so
        // every instant this service reads or writes — an account's, a user's, a phone
        // number's or an order's, and the account's own updated calling name — travels as an
        // RFC 3339 STRING, not as the epoch-seconds number the protocol falls back to when a
        // member schema carries no format. The codec is the model's own `restJson1` in every
        // other respect, and a member that did declare another form would keep that form.
        Some(&self.protocol)
    }
}
