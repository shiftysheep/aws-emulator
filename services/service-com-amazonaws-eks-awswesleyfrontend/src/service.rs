// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-eks-awswesleyfrontend` service: how it claims requests and how it words the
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
//!   correctly. EDITED HERE: every request this service serves is handed to
//!   [`request_pipeline`], the sequence that runs before any handler — the IAM
//!   authorization decision ([`authorization`]), then the pre-dispatch contracts:
//!   a request the model's own tag contract refuses, so that refusal is stated in
//!   the class the tagging front end of this API states its own in (see
//!   [`tag_contract`]), and a
//!   request whose own addressing, authorization or cluster its operation answers
//!   before the body — the `@httpLabel` cluster name, the pass-role authorization
//!   of a role it hands Amazon EKS, the page size it asks for, a capability type
//!   this API does not define, the missing cluster, and the add-on
//!   `resolveConflicts` the cluster is resolved ahead of (see [`precedence`], with
//!   [`off_enum_member_contract`] for the rule the undefined-value half of it
//!   implements and [`resolve_conflicts_contract`] for the add-on member's own
//!   sentence). A request none of them answers is served by the generated operation
//!   the routing table names, exactly as before.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. EDITED HERE: the two documents a cluster's OIDC
//!   provider publishes under the issuer this service announces for it — its OpenID
//!   Connect discovery document and its key set — are fetched anonymously on paths the
//!   model describes no operation for, and are answered through this seam (see
//!   [`cluster_oidc_provider`]). Every other unrouted request keeps the entry's
//!   protocol-correct default (query -> 400 InvalidAction, awsJson -> 404, …).
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! A sixth seam, `override_protocol`, is the one this service also takes: it serves
//! the model's own `restJson1` with the input deserializer wrapped, because this
//! service reads a body leniently — a scalar supplied in another of JSON's scalar
//! types than the modelled one, and the one member it reads without regard to case
//! (see [`lenient_json`]).
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! # Every call this front door serves is audited
//!
//! A control-plane call of an account is a management event, so each operation is served
//! through the audit recorder ([`management_events`]) and the call is recorded in the
//! account's event history, where CloudTrail's `LookupEvents` reports it — a refused call as
//! well as an accepted one. That is wired where the operations are built
//! ([`management_events::audited_table`]), which is the routing table this service's
//! definition answers with and the table the pre-dispatch sequence hands a request to, so no
//! request can be served by a path that records nothing.
//!
//! # Naming the request a response answers
//!
//! Every response this front door sends names the request it answered, in the response header
//! AWS reports that id in (`x-amzn-RequestId`) — a success, a modelled error and a refusal
//! alike, each under a freshly minted id of its own. It is a property of the RESPONSE and not
//! of any modelled shape: no output or error shape of this model declares it, so no handler
//! can set it, and the framework's restJson1 renderers do not write it. A client reads it as
//! the id of the call it made, which is what lets that call be named in a support case or
//! joined to the audit record of it — the record carries that same value as its `requestID`.
//!
//! That rule is not stated here: `service_common::query_error_envelope` owns it for every
//! emulated service, and this file only chooses the report this protocol takes (the header
//! alone — restJson1 has no envelope element for the id) and wires it at the two layers every
//! response passes through:
//!
//! * [`RequestIdReportingOperation::header`] composed around the pre-dispatch sequence, which
//!   is what `override_operation` hands the router in place of each modelled operation, so
//!   the report covers everything that sequence answers — a success, a modelled error, a
//!   refusal it worded itself, and a constraint refusal raised while the operation was being
//!   served (the audit recorder inside it names the request on an operation's own answer, and
//!   records that same id);
//! * [`RequestIdEnvelopeDefinition::header_only`], the definition wrapper
//!   [`Service::definition`] hands back, which covers a response NO operation produced: a
//!   routing failure, a transport failure detected up front, and a pre-dispatch
//!   authentication refusal.
//!
//! Nothing else about a response changes: the status, the other headers and every byte of the
//! body stay as the renderer wrote them.

pub mod authorization;
pub mod body_binding;
pub mod cluster_oidc_provider;
pub mod lenient_json;
pub mod lenient_scalars;
/// The record CloudTrail reports for every call this front door serves.
pub mod management_events;
pub mod off_enum_member_contract;
pub mod page_size_sentence;
pub mod page_token_ceiling;
pub mod parameter_contract;
pub mod precedence;
pub mod request_pipeline;
pub mod required_query_contract;
pub mod resolve_conflicts_contract;
pub mod tag_contract;

use aws_smithy_schema::Schema;
use service_common::audited_operation::AuditedDefinition;
use service_common::query_error_envelope::{
    RequestIdEnvelopeDefinition, RequestIdReportingOperation,
};
use smithy_server_runtime::{
    http, DeserializableStruct, ErasedOperation, ErasedServiceDefinition, Refusal, Refused,
    ServerHttpProtocol, Service,
};
use std::sync::Arc;

/// The codec a layer that runs BEFORE dispatch reads a request body with.
///
/// It has to be the codec the modelled sequence will read that body with — this
/// service's own (see [`lenient_json`]) — because a layer that reads a member
/// differently from the handler it precedes can refuse a request that handler
/// would have served: this service reads one add-on member without regard to case
/// (see [`lenient_scalars`]), and a pre-dispatch contract reading the strict codec
/// would judge such a value as naming nothing. The model's own codec stands in
/// only for a service that overrides none.
pub fn body_codec<'svc>(
    svc: &'svc dyn Service,
    definition: &'svc dyn ErasedServiceDefinition,
) -> &'svc dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| definition.protocol())
}

/// Read a request into `T` through the protocol and schema the dispatch sequence uses, so
/// a layer that runs before dispatch reads exactly the value the handler would be given,
/// or `None` for a body it cannot read at all — which is the framework's refusal, not that
/// layer's question.
///
/// One reader for every such layer ([`authorization`] and [`precedence`] both ask it), so
/// two of them cannot read one request differently.
pub fn read_input<T: DeserializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    schema: &'static Schema,
    req: &aws_smithy_runtime_api::http::Request,
) -> Option<T> {
    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    T::deserialize(&mut *deserializer).ok()
}

/// The `com-amazonaws-eks-awswesleyfrontend` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, routing through this service's AUDITED operations and with its
    /// framework-level error renderers wrapped so a response NO operation produced still
    /// names the request it answers (see the module docs).
    entry: RequestIdEnvelopeDefinition<AuditedDefinition<crate::ServiceDefinition<Eng>>>,
    /// The shared engine, as the seams that answer a request from OUTSIDE the modelled
    /// surface reach this emulator's stores: the two documents a cluster's OIDC provider
    /// publishes are served from the cluster record and the plane that signs its projected
    /// tokens (see [`cluster_oidc_provider`]). The same engine the generated entry and the
    /// pipeline below are built from, so there is one store rather than a copy per seam.
    engine: Arc<Eng>,
    /// What this service does with a request before a handler runs, in the order
    /// it does it: the IAM authorization decision, then the pre-dispatch
    /// contracts, then the modelled operation (see [`request_pipeline`]). Held on
    /// the service because [`Service::override_operation`] hands back a borrow of
    /// one of its own operations, and holding the shared engine because the
    /// authorization decision and the missing-cluster half of [`precedence`] are
    /// answered from this emulator's stores. Composed inside the shared request-id
    /// report, so whatever that sequence answers names the request it answered.
    pipeline: RequestIdReportingOperation<request_pipeline::RequestPipeline<Eng>>,
    /// The codec the modelled sequence reads and writes this service's requests
    /// with: the model's own `restJson1`, reading a body the way this service
    /// reads one (see [`lenient_json`]). Held on the service because
    /// [`Service::override_protocol`] hands back a borrow of it and must never
    /// build one per request.
    protocol: lenient_json::LenientRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // Every operation of this service is served through the audited table, so the record
        // a call leaves is the same for all 70 of them (see
        // [`management_events::audited_table`]).
        let audited = management_events::audited_table(&engine);
        Self {
            entry: RequestIdEnvelopeDefinition::header_only(AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                audited,
            )),
            pipeline: RequestIdReportingOperation::header(
                request_pipeline::RequestPipeline::new(Arc::clone(&engine)),
            ),
            protocol: lenient_json::LenientRestJson::new(),
            engine,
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
        // The router reads it through this one accessor. Do not edit the entry: what is
        // handed back is the shared `RequestIdEnvelopeDefinition` over the shared
        // `AuditedDefinition`, which reads identity and protocol straight off that entry,
        // routes through this service's audited operations, and names the request on the
        // answers no operation produced (see the module docs).
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        smithy_server_runtime::resolve_route_key(parts)
            .is_some_and(|key| key == self.entry.identity().signing_name())
            // The two documents a cluster's OIDC provider publishes are fetched by whatever
            // relying party follows the issuer this service announced for that cluster —
            // anonymously, with no credential scope and no `X-Amz-Target`, at whatever
            // address that issuer named, which is this emulator's own and names no service
            // either. A GET of exactly those paths is therefore claimed here, so each
            // document resolves where the issuer said it would
            // ([`cluster_oidc_provider`]); every other path still needs the routing key
            // above.
            || cluster_oidc_provider::is_provider_document(parts)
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
        // EDITED HERE: every request this service serves is handed to
        // [`request_pipeline`], which runs what this service does BEFORE a handler —
        // the IAM authorization decision, then the pre-dispatch contracts (the tag
        // contract, the add-on `resolveConflicts` contract and the precedence layer)
        // — and then hands the request to the modelled operation the routing key
        // names. Each of those decisions needs the operation, which only this seam
        // knows, and the authorization one needs the request context, which only a
        // claimed operation is handed: that is why the whole sequence lives behind
        // this one claim rather than being re-derived here. See
        // [`request_pipeline`], [`authorization`], [`tag_contract`],
        // [`resolve_conflicts_contract`] (with [`off_enum_member_contract`] for the
        // rule it implements) and [`precedence`].
        //
        // Claimed only for a routing key the generated table actually serves, so a
        // request naming no operation of this service still reaches
        // `override_routing_error` rather than a layer with nothing to run. The key
        // is resolved by the model's own codec, which is the one that carries this
        // service's route table.
        //
        // ONE exception, and it is a request this service DOES serve: a `@required`
        // `@httpQuery` member is part of the route the codec matches, so a request
        // that omits one resolves no routing key at all even though its method and
        // path name an operation of this API. Such a request is claimed too, and the
        // layer answers it with the modelled parameter refusal rather than letting it
        // fall through to the not-implemented tail (see
        // [`required_query_contract`]).
        let served = self
            .entry
            .protocol()
            .routing_key(req)
            .ok()
            .is_some_and(|key| self.entry.routing_table().get(key).is_some());
        (served || required_query_contract::has_a_question(req))
            .then_some(&self.pipeline as &dyn ErasedOperation)
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // This service reads a request body leniently: a scalar supplied in
        // another of JSON's scalar types than the modelled one, and the one member
        // it reads without regard to case. The codec that applies it is otherwise
        // the model's own `restJson1`, and it writes every response unchanged. See
        // [`lenient_json`].
        Some(&self.protocol)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // EKS states that class of refusal as `InvalidParameterException` — "The
        // specified parameter is invalid. Review the available parameters for the
        // API request." — which nearly every operation that takes input declares,
        // rather than as the framework's generic `ValidationException`. So a
        // `CreateCluster` whose `name` breaks the modelled
        // `^[0-9A-Za-z][A-Za-z0-9\-_]*$` pattern or its 1..100 length answers
        // 400 `InvalidParameterException`, as the real service does.
        //
        // The MESSAGE is this service's own wherever it states one for the rule that
        // was broken (see [`parameter_contract`]): a parameter Amazon EKS publishes
        // its own refusal sentence for is answered in that sentence rather than in
        // the framework's constrained-leaf report, which is a different error
        // contract from the one this API states. A rule it states no sentence for
        // keeps the framework's report, which already names the member and the
        // constraint it broke.
        //
        // The seam is per SERVICE, not per operation, so it cannot word the two tag
        // operations — the only ones here that model `BadRequestException` instead —
        // in their own channel, nor the tag-count ceiling the tagging front end states
        // in that same class on every operation carrying a `tags` map. Those are
        // claimed BEFORE dispatch by `override_operation` above, so such a refusal
        // never reaches this seam; everything that does reach it declares
        // `InvalidParameterException`.
        //
        // Wording the refusal per OPERATION is not reachable from here:
        // `Refusal` (vendor/smithy-server-runtime/src/pre_dispatch.rs) carries
        // only the violations, no operation identity, and a refusal is raised
        // before any operation is named. So this picks the code the majority of
        // this service's operations declare, and the minority that declares another
        // one is answered before dispatch instead (see [`tag_contract`]) rather than
        // guessed at from the member paths in the violations.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: "InvalidParameterException".to_string(),
                message: parameter_contract::refusal_message(violations)
                    .or_else(|| aws_smithy_schema_server::envelope(violations))
                    .unwrap_or_else(|| "invalid request".to_string()),
            }),
            // Authentication refusals belong to the framework: the emulator, not a
            // service, verifies signatures.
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
        //
        // This service serves two addresses of its own outside the modelled surface: the
        // OpenID Connect discovery document and the key set of a cluster's OIDC provider,
        // under the issuer `Cluster$identity.oidc.issuer` publishes for that cluster. Both
        // are fetched anonymously by whatever relying party follows that issuer, and this
        // seam is consulted before the router authenticates anything, so each is reachable
        // exactly as it is on AWS (see [`cluster_oidc_provider`]). Every other URL it
        // reports is either an address of this emulator a modelled operation publishes or,
        // for a Marketplace add-on's product page, the AWS Marketplace address the add-on
        // catalog carries for that listing (see
        // `crate::state::addon_marketplace_listing`).
        cluster_oidc_provider::answer(&*self.engine, req)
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
