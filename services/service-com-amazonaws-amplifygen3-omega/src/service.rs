// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-amplifygen3-omega` service: how it claims requests and how it words the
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
//! How this service words a request a modelled input constraint refused is
//! [`stated_refusals`]'s — the value a clause quotes, the collection it quotes at a
//! collection member, where a constraint broken by a collection's elements is stated, how a
//! `@pattern` requirement quotes its expression, and the order an enumerated type's value set
//! is listed in ([`enum_value_sets`]). Everything else about such a refusal —
//! the envelope, the clause, the member paths, every requirement sentence — stays the
//! framework's and the fleet's, so a refusal cannot drift from them.
//!
//! `override_operation` is taken for three classes of request:
//!
//! - every modelled operation, served behind the layer that still holds the REQUEST
//!   ([`refused_requests`]) so a clause can state the values the caller submitted rather
//!   than the framework's elision or count summary of them. It is not a re-route: the key is
//!   the one the generated table's own protocol reads, and the operation served is the one
//!   that table names for it, built from the same shared engine;
//! - the request the generated routing table resolves no operation for although this model
//!   binds its method and path to one, because a `@required` query-bound member of that
//!   route is absent ([`required_query_route`]);
//! - the presigned source-upload destination below.
//!
//! ## The source-upload plane
//!
//! `CreateSourceUpload` "creates a source upload and returns a presigned URL for
//! uploading application source artifacts from .zip files", and a URL is a promise that it
//! can be FOLLOWED. The destinations it publishes
//! (`crate::state::source_upload_zip_url`) are therefore PRESIGNED against the base this
//! emulator announces, under the reservation's own path
//! (`/source-uploads/<SourceUploadId>/zip/<receipt>`) — a path the model binds no
//! operation to, so it reaches this file twice:
//!
//! - [`Service::can_handle`] claims a request to a destination naming a source upload THIS
//!   store holds, so following the URL routes back here even when nothing else in the
//!   request names a service (a presigned URL is followed with no `Authorization` header,
//!   and a loopback endpoint host names no service at all).
//! - [`Service::override_operation`] SERVES it, through
//!   [`source_upload_zip::SourceUploadZipRoute`], and only for a request that presents the
//!   presigned authorization of a URL this service signed — which that route VERIFIES,
//!   field by field, against the destination it published, before anything is written.
//!
//! [`Service::override_routing_error`] only REFUSES there: that seam runs before
//! authentication, so a request to a destination presenting no presigned authorization is
//! told so and nothing else happens.
//!
//! The plane writes ONLY the artifact of the one source upload the URL names, and only
//! when the bytes PUT to it are the artifact that upload RESERVED — the one its
//! `ZipUpload$Digest` names (`crate::state::digest_names_bytes`). Bytes that hash to
//! anything else change nothing. A write is refused once the destination's own window has
//! closed, and bounded by `crate::state::MAX_ZIP_BYTES` per upload and
//! `crate::state::MAX_STORED_ZIP_BYTES` across the whole store. `GetSourceUpload` is where
//! the size of what landed is read back; nothing else about the service is reachable there.
//!
//! A destination is an OBJECT ADDRESS rather than a modelled operation, so what it answers
//! is framed the way an object store frames one: a write that lands answers `200` with no
//! body and the entity tag of the bytes it stored, and a refusal answers an `<Error>`
//! document with the code and the status that error class carries — not this service's own
//! restJson1 envelope, which belongs to its modelled operations.

pub mod enum_value_sets;
pub mod refused_requests;
pub mod required_query_route;
pub(crate) mod source_upload_zip;
pub mod stated_refusals;

/// This service's hand-authored type modules — the shapes the scaffold op-stub generator
/// cannot render, which its own note (`src/ops/SKIPPED_STUBS.md`) lists and explains.
///
/// They are declared from THIS file because this is the one module of the crate the
/// scaffold emits once and never regenerates. `src/ops/types/mod.rs`, which declares every
/// rendered type module, carries `@generated`: the model update rewrites it and lists only
/// what the generator rendered, so a declaration added there does not survive a refresh.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

use smithy_server_runtime::{http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service};
use std::sync::Arc;

/// The `com-amazonaws-amplifygen3-omega` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The route serving the presigned destination `CreateSourceUpload` publishes, built
    /// once from the SAME shared engine the generated entry threads into every operation,
    /// because [`Service::override_operation`] hands back a borrow of it. It must read the
    /// one store `CreateSourceUpload` wrote to and `GetSourceUpload` reads, not a second
    /// copy (see [`source_upload_zip`]).
    source_upload_zip: source_upload_zip::SourceUploadZipRoute<Eng>,
    /// The same modelled operations the generated table holds, each served so that a
    /// constraint clause can state the values the request carried ([`refused_requests`]).
    /// Keyed by the routing key the protocol resolves — the key the generated table uses —
    /// and built from the SAME shared engine, so a served operation reads and writes the one
    /// store.
    stating_refusals: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            stating_refusals: refused_requests::operations(&engine),
            source_upload_zip: source_upload_zip::SourceUploadZipRoute::new(engine),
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
        // A request that FOLLOWS a destination this service published is claimed by the
        // store that minted it, whatever else the request carries: a presigned URL is
        // followed with no `Authorization` header and its endpoint host may name no
        // service, so the route key cannot route it. The destination's path binds no
        // modelled operation, so nothing modelled is diverted here; the request is SERVED
        // by the route [`Service::override_operation`] hands it to, after the framework has
        // verified the presigned signature it carries (see [`source_upload_zip`]).
        if self.source_upload_zip.claims_path(parts) {
            return true;
        }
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
        // ONE class is named here: a request the model's own routing key resolves nothing
        // for, which nevertheless addressed the method and path of an operation of this
        // service and was matched to no route only because a `@required` query-bound member
        // of that route is absent. Handing it to the operation it addressed is what lets the
        // centralized walk refuse it as the bad request it is — this service's
        // `ValidationException` (400) naming the absent member — instead of the protocol's
        // routing default claiming, with 501, that nobody has implemented the operation
        // (see [`required_query_route`]).
        //
        // The presigned destination `CreateSourceUpload` publishes is served here too, and
        // for the same reason it is a route rather than a refusal: the model binds no
        // operation to its path, and only a route may answer a request by WRITING, which the
        // seam that words a routing failure may not do (see [`source_upload_zip`], which
        // verifies the authorization the destination's URL presents before it writes).
        // Claimed first, because such a request names no modelled route at all.
        if self.source_upload_zip.claims(req).is_some() {
            return Some(&self.source_upload_zip as &dyn ErasedOperation);
        }
        // Every modelled operation is served behind the layer that still holds the request,
        // so a constraint clause can state the values the caller submitted
        // ([`refused_requests`]). The key is the generated table's own, so a request this
        // resolves is the request that table would have resolved, and a key the model does
        // not name resolves to `None` here exactly as it does there.
        if let Ok(key) = self.entry.protocol().routing_key(req) {
            if let Some(operation) = self.stating_refusals.get(key) {
                return Some(operation);
            }
        }
        required_query_route::addressed_route(&self.entry, req)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // The words are [`stated_refusals`]'s. The layer that serves every modelled
        // operation ([`refused_requests`]) words its refusals through the same module — it
        // re-reads the request so a clause can state the values the caller submitted — so a
        // refusal reads the same whichever of the two answered it, and the one thing only the
        // request can supply is left out here rather than guessed. The code stays the
        // modelled `ValidationException` (HTTP 400), which is what the framework would have
        // answered.
        stated_refusals::stated_without_the_request(refusal)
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
        // A request to a destination this service published, which carries no presigned
        // authorization at all or whose window has closed, is exactly that case by
        // construction: [`Service::override_operation`] hands the route only a request that
        // presents one, so such a request named no operation. It is told so in the document
        // a store of objects words that refusal in — and nothing else here, because this
        // seam runs BEFORE authentication and so may only REFUSE: the write itself is the
        // route's, after the framework has verified the signature.
        let _target = crate::state::parse_source_upload_zip_path(::service_common::request_path(
            req.uri(),
        ))?;
        Some(source_upload_zip::plane_error(
            403,
            "AccessDenied",
            source_upload_zip::ZIP_UNAUTHORIZED_MESSAGE,
        ))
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
