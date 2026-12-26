// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-connect-amazonconnectservice` service: how it claims requests and how it words the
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

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;

/// The wire form of the failures of this service's newer operations: which body member they
/// report a failure's text in. Its own file because it is one concern of its own.
pub mod wire;

/// The request bodies the gateway in front of this service's operations could not READ, which
/// that gateway refuses ahead of everything else. Its own file because it is one concern of its
/// own: the deserialization half of what that gateway does to a body, where [`wire`] carries the
/// rest of its wire.
mod unreadable_body;

/// The data plane of the attached-file operations: the pre-signed upload and download targets
/// `StartAttachedFileUpload` and `GetAttachedFile` publish name no modelled operation, so a
/// request to one is served here. Its own file because it is one concern of its own.
mod attached_file_plane;

/// The requests that gateway refuses for a request PARAMETER they do not carry, which the
/// framework's own route lookup withholds a route from. Its own file because it is one concern of
/// its own, and the one this service answers before any operation is named.
pub mod absent_required_query_parameter;

/// The requests this SERVICE refuses for a mandatory parameter their BODY carries no value for.
/// Its own file because it is one concern of its own: the parameter half of what is decided about
/// a body before the operation behind it runs, where [`unreadable_body`] carries the half the
/// gateway in front of it owns.
mod absent_mandatory_parameter;

/// The type modules this crate writes by hand rather than rendering from the model.
///
/// Declared here because `src/ops/types/mod.rs` carries `@generated` and a model update may
/// rewrite it with only the modules the generator rendered, dropping a hand-written module's
/// `mod` line. See `src/ops/types_local/mod.rs`.
///
/// The generator currently renders a declaration of the same module into that file as well,
/// so the files below are loaded under two module paths — this one, which a handler names,
/// and the generated re-export through `crate::ops::types`. That is the point of declaring it
/// here (a refresh that stops rendering its own declaration leaves this one standing), so the
/// duplicate load is deliberate rather than an oversight.
#[allow(clippy::duplicate_mod)]
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

/// The first `/`-separated segment of `path`, or `None` for a path with no non-empty
/// first segment (`"/"`, `""`).
fn first_path_segment(path: &str) -> Option<&str> {
    let segment = path.trim_start_matches('/').split('/').next()?;
    (!segment.is_empty()).then_some(segment)
}

/// Whether `parts` addresses a path inside `path_segments` — the model-derived first
/// URI path segments this service declares (`crate::ROUTE_PATH_SEGMENTS`).
///
/// This mirrors the framework's own discriminator,
/// `emulator_server::can_handle_based_on_route_key_and_path`, which the generated
/// `can_handle` entry point uses. The framework helper takes a whole buffered
/// `http::Request`, which the `Service::can_handle` seam below does not receive, so the
/// rule is applied here over `Parts` instead of called. It is kept identical, including
/// both edge cases: an EMPTY list means the model published no usable discriminator and
/// is "no constraint", and the framework's own `ROOT_PATH_SEGMENT` sentinel is how a
/// service that must answer `POST /` claims the root path without claiming every path.
/// Matching is EXACT segment equality, deliberately never a prefix test.
fn claims_modeled_path(parts: &http::request::Parts, path_segments: &[&str]) -> bool {
    if path_segments.is_empty() {
        return true;
    }
    match first_path_segment(parts.uri.path()) {
        Some(segment) => path_segments.contains(&segment),
        None => path_segments.contains(&emulator_server::ROOT_PATH_SEGMENT),
    }
}

/// The `com-amazonaws-connect-amazonconnectservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The attached-file plane, over the SAME shared engine the generated entry threads into
    /// every operation: a request to a published attached-file URL names no modelled operation,
    /// so it is served by this one instead, and it must read and write the one store the
    /// operations use rather than a second copy.
    attached_files: attached_file_plane::AttachedFilePlane<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            attached_files: attached_file_plane::AttachedFilePlane::new(engine),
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
        // This service signs as `connect` — a signing name it SHARES with Amazon
        // Connect Contact Lens
        // (`services/service-com-amazonaws-connectcontactlens-amazonconnectcontactlens`),
        // whose endpoint is `contact-lens` while this one's is `connect`. The router's
        // routing key comes from the SigV4 credential scope first, so both services
        // resolve to `connect` and matching on the signing name ALONE makes both claim
        // every request — which the router answers `500 AmbiguousService`.
        //
        // So the claim is narrowed the way the framework narrows it for the other
        // signing-name collisions: the signing name must match AND the request must
        // address this service's own modeled URI path space (see `claims_modeled_path`).
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) if key == self.entry.identity().signing_name() => {
                claims_modeled_path(parts, crate::ROUTE_PATH_SEGMENTS)
            }
            _ => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NEITHER arm below is a re-route: both answer for the operation the model's own routing
        // key names, so a key the model does not name resolves to `None` here exactly as it does
        // in the generated table and the router's routing-error path is unchanged.
        //
        // A request to an attached-file URL this service PUBLISHED is the one exception, and it
        // is answered first: such a path is not in the model at all — it is one element deeper
        // than any route the attached-file operations bind — so nothing else could name an
        // operation for it. The PATH decides, read by the one reader of that form
        // (`crate::state::parse_attached_file_path`), so the URL this service hands out and the
        // request it serves back cannot disagree about which file is named. Naming an OPERATION
        // for it is also what puts the request through the router's own authentication, which is
        // what holds a published URL to the credential it carries. See `attached_file_plane`.
        if crate::state::parse_attached_file_path(::service_common::request_path(req.uri()))
            .is_some()
        {
            return Some(&self.attached_files as &dyn ErasedOperation);
        }
        //
        // A body the gateway in front of these operations could not READ against the model is
        // refused FIRST, because deserialization precedes every later layer: the framework would
        // otherwise answer such a body with the codec's own prose under the validation shape,
        // which is neither the sentence nor the shape that gateway states
        // ([`unreadable_body`]).
        if unreadable_body::refuses(self, req) {
            return Some(&unreadable_body::UNREADABLE_BODY);
        }
        // A parameter the addressed operation cannot act without that the body carries NO VALUE
        // for is this SERVICE's refusal rather than that gateway's, and it is answered before the
        // operation runs: the codec reads what the body holds for such a member as the empty form
        // of its modelled type, so neither the handler behind it nor the refusal seam
        // — which is handed the violations alone — could tell it from a value the caller sent
        // ([`absent_mandatory_parameter`]).
        if absent_mandatory_parameter::refuses(self, req) {
            return Some(&absent_mandatory_parameter::ABSENT_MANDATORY_PARAMETER);
        }
        // The operations whose wire this service states a fact about are answered through the
        // layer that states it (`wire`); every other request resolves through the generated
        // routing table, which that layer also delegates to, so no routing decision is made
        // here.
        wire::claims(self, req).then(wire::layer)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // RULE: a request BODY one of the operations the gateway fronts (`wire`) could not be
        // READ against the model never reaches that operation's handler at all — the gateway in
        // front of it refuses the body, under its own error shape and with the fixed sentence
        // `Invalid request body`, rather than with the framework's per-member constraint report,
        // which names the member path, the rule and whether the value was null. What that gateway
        // could not READ is a member the model requires that the document did not carry, or a
        // value outside the set its member's enum admits — neither becomes a value at all — at
        // any depth (`wire::body_the_gateway_could_not_read`), and a member of the wrong JSON
        // type, which never reaches this seam because no input is built from it
        // (`crate::service::unreadable_body`). It is NOT a value that READ perfectly well and
        // then broke a declared `@length`, `@range` or `@pattern`: that one is refused by the
        // validation behind the gateway, which names where the value sat and what it had to
        // satisfy, or by the operation itself in the sentence this service publishes for the
        // limit it broke. Nor is it a member the URI binds, whose refusal the recorded wire
        // carries in the validation envelope as well.
        //
        // RULE: every OTHER constraint refusal of this service is stated in the validation
        // envelope with NO value at all — `Value at '<member path>' failed to satisfy constraint:
        // <requirement>`. Connect's validation layer reports WHERE the refused value sat and WHAT
        // it had to satisfy, and never what the caller sent, so the length and the content of a
        // refusal do not vary with the request and no caller input is reflected back into the
        // response (the recorded refusals of this service carry that clause for a string past its
        // bound, a number past its range, a collection shorter than its minimum and a member the
        // request left out alike). The envelope, the member paths and every requirement stay the
        // framework's — only the value half is dropped — and a `@pattern` requirement is quoted as
        // the expression this service PUBLISHES, without the pair of anchors the model writes
        // around it to make it a whole-value match, which is the expression its recorded refusals
        // state. The check itself still runs the model's pattern as written.
        match refusal {
            Refusal::Invalid(violations) if wire::body_the_gateway_could_not_read(violations) => {
                service_common::restated_refusal::note_refusal(wire::BODY_REJECTION_NOTE);
                // The shape and the sentence are every REST front door's rather than this
                // service's, so both are the shared module's
                // (`service_common::front_door`); what is this service's own is the DOCUMENT
                // they travel in, which `wire` states.
                Some(Refused {
                    code: service_common::front_door::BAD_REQUEST_EXCEPTION.to_string(),
                    message: service_common::front_door::INVALID_REQUEST_BODY.to_string(),
                })
            }
            // The shape stays with the LAYER that refused the value: the validation layer's own,
            // except on the plane whose recordings carry a refused request value under one of the
            // operation's modelled errors (`wire::modelled_validation_error`), where that shape is
            // what a client branches on. The sentence is the same either way.
            _ => {
                let stated =
                    service_common::validation_message::aws_validation_refusal_withholding(
                        refusal,
                        |_member| true,
                    )?;
                Some(match wire::modelled_validation_error() {
                    Some(shape) => Refused {
                        code: shape.to_string(),
                        ..stated
                    },
                    None => stated,
                })
            }
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it.
        //
        // RULE: a request whose method and path are the ones an operation of this service binds
        // IS that operation's request, so a parameter that operation requires in the QUERY
        // STRING and the request does not carry is a refusal of the REQUEST — the gateway in
        // front of this service naming the absent parameters — rather than the framework's
        // report that no operation was named. The framework's route lookup withholds the route
        // of such a request, which is why this is the seam that answers it; see
        // [`absent_required_query_parameter`], where the rule and its reasons live. Every other
        // unrouted request keeps the protocol-correct default this service's envelope renders
        // (rest -> 501).
        absent_required_query_parameter::refusal_response(self, req)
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
