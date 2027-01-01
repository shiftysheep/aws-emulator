// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-keyspacesstreams-keyspacesstreams` service: how it claims requests and how it words the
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
//! ## This service's edited seams
//!
//! * [`authorization`] — the per-request IAM decision every operation takes before it
//!   serves anything out of the stream store: `AccessDeniedException` is a service-common
//!   error of this model, so every operation has to be able to answer it.
//! * [`refusals`] — the fixed WORDS this service states each class of refusal with, held
//!   in one place so two handlers cannot word one class differently.
//! * [`unreadable_values`] — the request-DESERIALIZATION layer `override_operation` runs
//!   ahead of dispatch: a value the modelled member it is bound to cannot be read from is a
//!   protocol-level serialization failure, not one of this service's modelled refusals.
//! * [`validation`] — how a request the framework refused before any handler ran is stated:
//!   a value outside a modelled bound is worded the way AWS's own boundary validator words
//!   it (through `service_common::validation_message`), EXCEPT at a member the request
//!   addresses its target by, whose undecodable value is the input-FORMAT failure that
//!   member's own verdict states. `override_refusal` delegates there whole.
//! * [`wire_status`] — the HTTP status this service puts a modelled error on the wire at.
//!
//! ## Naming the request a response answers
//!
//! Every response this service sends names the request it answered, in the response header
//! this protocol reports that id in (`x-amzn-RequestId`) — a success and a refusal alike. It
//! is a property of the RESPONSE, not of any modelled shape: no output or error shape of this
//! model declares it, so no handler can set it, and the framework's awsJson renderers do not
//! write it. A client reads it as the call's request id, which is the value an SDK surfaces
//! as `ResponseMetadata.RequestId` and the key a caller correlates a call with its audit
//! record by.
//!
//! That rule is not stated here: `service_common::query_error_envelope` owns it for every
//! emulated service, and this file only chooses the report this protocol takes (the header
//! alone — awsJson1_0 has no envelope element for the id) and wires it at the two layers
//! every response of this service passes through:
//!
//! * [`RequestIdReportingOperation::header`] around the wrapper `override_operation` hands
//!   the router in place of each modelled operation, so the report covers everything an
//!   operation answers — a success, a modelled error, and a constraint refusal raised while
//!   that operation was being served, whichever layer worded it — and around the one refusal
//!   this service answers ahead of dispatch ([`unreadable_values`]);
//! * [`RequestIdEnvelopeDefinition::header_only`], the definition wrapper
//!   [`Service::definition`] hands back, covers a response NO operation produced: a routing
//!   failure, a transport failure detected up front, and a pre-dispatch authentication
//!   refusal.
//!
//! Nothing else about a response changes: the status, the other headers and every byte of the
//! body stay as the renderer wrote them.
//!
//! ## The audit record of the same call
//!
//! That id is also how a caller joins its call to the account's audit trail, so the two are
//! one wiring: every request is served through this service's AUDITED routing table
//! ([`management_events::audited_table`]), which records the call under the very id the
//! caller was answered with — a management event in event history for the calls that discover
//! and describe a table's streams, and a data event delivered to the account's trails for the
//! calls that read a stream's contents ([`data_events`]).

/// The per-request IAM decision every operation of this service takes before it reads the
/// stream store.
pub mod authorization;
/// This front door's DATA leg: the calls that read a stream's contents, which CloudTrail
/// records as data events of the table that stream follows. See the module docs of that file.
pub mod data_events;
/// This front door's AUDIT leg: every call it serves recorded as a CloudTrail event of
/// `cassandra.amazonaws.com`. See the module docs of that file; it is wired in where the entry
/// is built below, so the table every request is routed from is the audited one.
pub mod management_events;
/// The fixed text this service words each class of refusal with.
pub mod refusals;
/// The refusal of a value no modelled member can be read from.
mod unreadable_values;
/// How a request the framework refused before any handler ran is stated. See the module docs
/// of that file.
pub mod validation;
/// The status a modelled error of this service is served at.
pub mod wire_status;

use service_common::query_error_envelope::{
    RequestIdEnvelopeDefinition, RequestIdReportingOperation,
};
use service_common::restated_refusal::RestatedRefusalOperation;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-keyspacesstreams-keyspacesstreams` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, serving every request through this service's AUDITED routing
    /// table ([`management_events`]), with its framework-level error renderers wrapped so a
    /// response no operation produced still names the request it answers (see the module
    /// docs).
    entry: RequestIdEnvelopeDefinition<
        management_events::AuditedDefinition<crate::ServiceDefinition<Eng>>,
    >,
    /// Serves every modelled operation — the very one the generated routing table names for
    /// the request — completes the body of a refusal that operation's walk raised with the
    /// CLASS this service stated for it ([`validation::stated_body`]), and names the request
    /// on whatever it answered. Held, not built per request: `override_operation` hands back
    /// a reference to it.
    served: RequestIdReportingOperation<RestatedRefusalOperation>,
    /// Answers a request whose body carries a value no modelled member it is bound to can be
    /// read from ([`unreadable_values`]), inside the same report every other answer of this
    /// service passes through.
    unreadable_values: RequestIdReportingOperation<unreadable_values::UnreadableValues>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            // The AUDIT leg sits INNERMOST, so the routing table every layer above resolves
            // an operation from — the request-id report, and this service's own dispatch —
            // is the audited one ([`management_events`]).
            entry: RequestIdEnvelopeDefinition::header_only(management_events::AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                management_events::audited_table(&engine),
            )),
            served: RequestIdReportingOperation::header(RestatedRefusalOperation::new(
                validation::stated_body,
            )),
            unreadable_values: RequestIdReportingOperation::header(
                unreadable_values::UnreadableValues,
            ),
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
        // This service's SigV4 signing name, `cassandra`, is Amazon Keyspaces's too
        // (`service-com-amazonaws-keyspaces-keyspacesservice`), so the default
        // signing-name rule would have BOTH services claim every signed request —
        // which the router answers for neither, rejecting the ambiguous claim. Claim
        // instead a request that NAMES this service (the `X-Amz-Target` prefix an
        // awsJson1_0 request carries, or this service's own endpoint host) AND whose
        // resolved route key is one this service answers for. The second conjunct
        // keeps the claim exclusive the other way round too: a request whose SigV4
        // scope names some third service belongs to that service, however it is
        // targeted.
        if !names_keyspaces_streams(parts) {
            return false;
        }
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => {
                key == self.entry.identity().signing_name()
                    || key == STREAMS_TARGET_PREFIX
                    || key == STREAMS_ENDPOINT_PREFIX
            }
            // Unreachable in practice — `names_keyspaces_streams` returned true, so the
            // target or the host named this service, and those are the very signals
            // `resolve_route_key` falls back to — so fail closed rather than claim a
            // request nothing identifies.
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // A value whose JSON class the modelled type of its member cannot be read from
        // never becomes a value at all, so no operation can answer it with one of its own
        // modelled errors: it is the protocol's serialization failure, a different error
        // class and a different remediation for the caller ([`unreadable_values`]). This
        // seam is the one place a service has before dispatch, so the decision is taken
        // here; every other request resolves through the generated routing table.
        if unreadable_values::refuses(self.definition(), req) {
            return Some(&self.unreadable_values);
        }
        // Every other request the generated routing table can serve is claimed for the shared
        // request-id report, which serves the very operation that table names — so the
        // framework keeps the whole deserialize -> validate -> handle -> serialize walk and
        // every status, code and message it answers with, and only the header naming the
        // request is added afterwards (see the module docs). A request the table cannot serve
        // is declined here, so the router answers it as the unroutable request it is, through
        // the definition wrapper that names the request on that answer too.
        if self.entry.routes(req) {
            return Some(&self.served);
        }
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. Which words those are is [`validation`]'s whole subject — the
        // envelope AWS's own boundary validator states, with the renderings and the
        // orders this service's recordings show, and the input-FORMAT verdict a member
        // the request addresses its target by states instead — and none of it is
        // written here, so a refusal this seam answers and one the layer that restores a
        // clause's value half answers are the same words.
        validation::stated_refusal(refusal)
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

/// This service's `X-Amz-Target` prefix, normalized (`sdkId` `KeyspacesStreams`).
const STREAMS_TARGET_PREFIX: &str = "keyspacesstreams";
/// This service's endpoint prefix, from its model's `endpointPrefix`.
const STREAMS_ENDPOINT_PREFIX: &str = "cassandra-streams";

/// Whether a request names KeyspacesStreams rather than Amazon Keyspaces, the other
/// service that signs as `cassandra`.
///
/// The signals that name a service directly, in the order
/// [`smithy_server_runtime::resolve_route_key`] reads them: the `X-Amz-Target` prefix
/// (`KeyspacesStreams.GetRecords` -> `keyspacesstreams`), then the endpoint host's
/// first label (`cassandra-streams.<region>.amazonaws.com` -> `cassandra-streams`).
///
/// The Keyspaces service holds the mirror image of this helper, in
/// `services/service-com-amazonaws-keyspaces-keyspacesservice/src/service.rs`, where
/// it DECLINES what this one claims. The two decide one split, so change them
/// together.
fn names_keyspaces_streams(parts: &http::request::Parts) -> bool {
    let named = emulator_server::service_from_target(&parts.headers)
        .or_else(|| emulator_server::service_from_host(&parts.headers))
        .or_else(|| emulator_server::service_from_authority(&parts.uri));
    named.is_some_and(|service| {
        service == STREAMS_TARGET_PREFIX || service == STREAMS_ENDPOINT_PREFIX
    })
}
