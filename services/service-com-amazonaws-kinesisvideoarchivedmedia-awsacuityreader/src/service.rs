// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader` service: how it claims requests and how it words the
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

/// Reading the Matroska container one archived fragment IS: the track it
/// declares, the codec private data a sample description comes from, and the
/// frames of its Cluster.
///
/// It lives beside the operations rather than inside one of them because TWO
/// readers of this plane look inside a fragment — the clip `GetClip` muxes and
/// the media a streaming session's playback plane serves — and two readers of
/// one container are two chances to disagree about what a producer ingested.
pub mod archived_container;
/// The requirements this plane puts on the media it reads — the video codecs its
/// tracks may name, the audio codec a further track may name, and the decoder
/// configuration record the archived-media documentation asks that video track
/// for — and the modelled refusals they raise.
///
/// It lives beside the operations because all THREE that read inside a fragment
/// declare those refusals: the clip `GetClip` muxes and the sessions
/// `GetHLSStreamingSessionURL` and `GetDASHStreamingSessionURL` mint.
pub mod media_requirements;
/// The MEDIA a streaming session's playback plane serves, written from the
/// archived container: the MP4 initialization fragment, the MP4 media fragment of
/// one archived fragment, and the MPEG TS fragment an `MPEG_TS` session serves
/// instead of those two.
pub mod playback_media;
/// The playlists and the manifest a streaming session's playback plane serves: the
/// HLS master and media playlists and the MPEG-DASH manifest, rendered from the
/// session that was minted and the fragments the archive still holds.
pub mod playback_manifest;
/// The playback plane of a streaming session: the resources the URL
/// `GetHLSStreamingSessionURL` and `GetDASHStreamingSessionURL` hand out are
/// fetched at, claimed by their path and served from the recorded session.
pub mod playback_session;

/// Whether the CALLER may perform the action a request asks for, decided against the
/// identity-based IAM policies in force on the principal its credentials name.
///
/// IAM decides a signed call ahead of the service, so every operation of this read plane
/// asks this gate before it resolves the stream the request addresses; it lives beside
/// this file rather than in one handler because the decision is the same rule for all six.
pub mod authorization;

/// Every INPUT shape of this service, as the generated schema statics.
///
/// What they are read for: a constraint broken by the ELEMENTS of a collection member is
/// stated at that member with the element shape's WHOLE declared constraint set, and that
/// set is a property of the model rather than of the request — the refusal carries only
/// the constraints a value actually broke. Codegen attaches a collection member's element
/// constraints to that member's schema, so the sets are read off these shapes.
///
/// ALL of them, not the ones one refusal happens to name: the rule holds for every
/// constrained collection of every operation. `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`
/// names exactly these statics; one missing from this list is not a wrong clause, only a
/// clause stating the constraints that failed rather than the element shape's whole set.
const INPUT_SCHEMAS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::GET_CLIP_INPUT_SCHEMA,
    crate::ops::types::GET_DASH_STREAMING_SESSION_URL_INPUT_SCHEMA,
    crate::ops::types::GET_HLS_STREAMING_SESSION_URL_INPUT_SCHEMA,
    crate::ops::types::GET_IMAGES_INPUT_SCHEMA,
    crate::ops::types::GET_MEDIA_FOR_FRAGMENT_LIST_INPUT_SCHEMA,
    crate::ops::types::LIST_FRAGMENTS_INPUT_SCHEMA,
];

/// The requirement a grouped clause NESTS for a collection member, from the constraint set
/// its elements or its values declare: each constraint as its own `Member must …` sentence,
/// inside the bracketed set `wrapped` spells.
///
/// A nested requirement states a `@pattern` AS THE MODEL WRITES IT — the `^`/`$` pair
/// included — which is what the recorded refusal of a value outside the element pattern of
/// this endpoint's fragment list carries, while a clause of this endpoint's own states the
/// expression alone. The two renderings are not one choice: a nested set is the declared set
/// of a shape, and a clause is this endpoint's own sentence about one value.
fn nested_requirement(
    declared: Vec<::aws_smithy_schema_server::constraints::ViolationKind>,
    wrapped: impl Fn(&[String]) -> String,
) -> Option<String> {
    let requirements: Vec<String> = declared
        .into_iter()
        .map(service_common::validation_message::requirement)
        .collect();
    (!requirements.is_empty()).then(|| wrapped(&requirements))
}

/// Whether this service serves the request these `parts` came from.
///
/// `emulator_server::can_handle_based_on_route_key_and_path` is the agent-immutable
/// owner of this rule, and it is CALLED here rather than re-implemented: the request's
/// routing key must match this service's signing name AND its first URI path segment
/// must be one the generated, model-derived `ROUTE_PATH_SEGMENTS` declares, by exact
/// segment equality.
///
/// That path conjunct is what separates services sharing one SigV4 signing name. FIVE
/// emulated services sign as `kinesisvideo` and are addressed by that one endpoint
/// prefix — this archived-media endpoint, the Kinesis Video control plane, Media,
/// Signaling Channels and WebRTC Storage — so the routing key alone matches all five
/// and the router, which refuses rather than guesses, answers `500 AmbiguousService`
/// for ALL of them: a code no AWS model carries. Their modelled path spaces are
/// DISJOINT at the first segment (`getClip`, `getHLSStreamingSessionURL`,
/// `listFragments`, … here; `createStream`/`listTagsForStream`/… in the control plane;
/// `getMedia` in Media; `v1` in Signaling Channels; `joinStorageSession` in WebRTC
/// Storage), which is exactly the case this framework discriminator exists for.
///
/// The helper takes a whole `http::Request` while [`Service::can_handle`] is handed
/// only the request's parts, so the two things it reads — the URI and the headers —
/// are re-presented to it as a bodiless request. It reads neither the body nor the
/// method, so nothing it decides on is missing.
fn can_handle_parts(parts: &http::request::Parts) -> bool {
    let Ok(mut request) = http::Request::builder()
        .uri(parts.uri.clone())
        .body(bytes::Bytes::new())
    else {
        return false;
    };
    *request.headers_mut() = parts.headers.clone();
    emulator_server::can_handle_based_on_route_key_and_path(
        &request,
        crate::ROUTE_KEY,
        crate::ROUTE_PATH_SEGMENTS,
    )
}

/// The `com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The shared engine, held beside the entry so the seams below can read this
    /// service's own store — which is where the streaming sessions the playback
    /// plane serves live ([`playback_session`]).
    engine: Arc<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            engine,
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
        // A request that FOLLOWED the streaming-session URL this service reported is
        // claimed by its PATH and by the CREDENTIAL that URL carries, VERIFIED here
        // against this service's own store: a media player holds no AWS credentials
        // and signs nothing — the playback URL is "an authenticated URL (that
        // includes an encrypted session token)" — so the session token is the
        // credential of this plane, and `claims_playback_path` claims a request only
        // when that token resolves (exactly, in constant time) to a session one of
        // the two streaming-session operations really minted, on the protocol it was
        // minted for, while its own `Expires` window is open. A request presenting
        // no token, a forged or expired one is claimed by nothing here and is
        // answered by the router rather than with media. The two playback path
        // spaces (`/hls/…`, `/dash/…`) are modelled by none of the five services
        // that share this signing name, so this claim diverts nothing from any of
        // them.
        if playback_session::claims_playback_path(&*self.engine, parts) {
            return true;
        }
        // Otherwise delegated to the framework's own predicate — see
        // [`can_handle_parts`]: this service's signing name (`kinesisvideo`) is shared
        // with the Kinesis Video control plane, Media, Signaling Channels and WebRTC
        // Storage, so the claim is the routing key AND the model-derived first URI path
        // segment. Matching on the signing name alone would have five services claim
        // every `kinesisvideo` request, which the router answers with 500
        // `AmbiguousService` instead of serving any of them.
        can_handle_parts(parts)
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
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // This endpoint reports a constraint its MODEL declares on the ELEMENTS of a
        // collection member, and one its VALUES broke where the member is a map, against
        // that MEMBER: no element position, no entry key, no `member` step and no element
        // value, with every requirement the element or value shape declares nested inside
        // `Member must satisfy constraint: [ … ]` / `Map value must satisfy constraint:
        // [ … ]` — so a caller is told what every element or value of that member has to
        // satisfy, rather than which one of them offended. The framework reports it at the
        // offending element or entry instead, which is the only difference; every other
        // clause, the envelope, the member paths and the error code stay the framework's,
        // which is also the code this `restJson1` service already answers a constraint
        // refusal with.
        //
        // This endpoint also states every clause WITHOUT the value that broke the
        // constraint: `Value at '<member>' failed to satisfy constraint: …`, whatever
        // the member and whatever the class — a pattern, a bound, a length or a value
        // set. The requirement is what the caller has to satisfy, and the value it sent
        // is already in its own request, so the refusal carries nothing of it back; that
        // is the same half the framework already drops for a collection, applied to every
        // member of every operation here rather than to collections alone.
        //
        // An authentication refusal is a different failure with its own code and status,
        // and nothing about it is this service's to word.
        let stated = match refusal {
            // An enumerated type's admissible values are listed in the order this family's
            // front door walks its own TABLE of them, which is neither the order the model
            // declares them in nor lexicographic, so each violation is re-ordered before
            // the envelope is rendered — the same derivation the Kinesis Video Streams
            // control plane states its sets in. It is computed from the declared values
            // alone, so it belongs to the enumerated TYPE rather than to a member, an
            // operation or a depth, and a type the model gains needs no row anywhere.
            // Only the values move: the member path, the value half and the requirement's
            // wording stay with the one place that writes them.
            Refusal::Invalid(violations) => Refusal::Invalid(
                violations
                    .iter()
                    .map(service_common::validation_message::in_hashed_enum_order)
                    .collect(),
            ),
            other => other.clone(),
        };
        service_common::validation_message::aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
            &stated,
            // This endpoint quotes a `@pattern` requirement of its OWN clause as the
            // expression a value has to match, WITHOUT the `^`/`$` pair the model writes
            // around it: the expression is the requirement, and the pair is the model's own
            // full-match wrapping of it. A NESTED set states the model's own text instead
            // ([`nested_requirement`]).
            service_common::validation::unanchored,
            // A grouped clause quotes no collection either: see the paragraph above.
            |_| None,
            // Every member, every class: see the paragraph above.
            |_| true,
            // The requirement a grouped clause nests for the ELEMENTS of a collection
            // member, read off this endpoint's own input schemas.
            |collection| {
                nested_requirement(
                    service_common::validation_message::element_constraint_set(
                        INPUT_SCHEMAS,
                        collection,
                    )?,
                    service_common::validation_message::element_set_requirement,
                )
            },
            // A constraint one of a MAP's values broke, stated at the map member with the
            // value shape's whole declared set and no value — the map counterpart of the
            // element grouping, read off the same input schemas and stating a nested
            // `@pattern` the same way the element set states one.
            |path| {
                service_common::validation_message::map_value_set_clause(
                    path,
                    INPUT_SCHEMAS,
                    |expression| expression.to_string(),
                )
            },
        )
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it.
        //
        // A request that followed the streaming-session URL this service reported is
        // exactly that case by construction: the model binds no operation to a
        // playback path — the resources a player fetches are what a session URL points
        // at rather than API calls — so the playlist, the manifest and the media are
        // served here, from the session the minting call recorded
        // ([`playback_session`]).
        //
        // The CREDENTIAL is checked before any of that is served:
        // `serve_playback_path` verifies the session token the URL carries against
        // this service's own store (`playback_session::verified_session`, the same
        // verification `can_handle` above claims on) and answers a request presenting
        // no token, an unknown one, an expired one or one minted for the other
        // protocol with nothing at all rather than with media.
        if let Some(served) = playback_session::serve_playback_path(&*self.engine, req) {
            return Some(served);
        }
        // Every other unroutable request keeps this family's own wording. The
        // framework's `rest` default is `501 NotImplemented`, which no endpoint of the
        // Kinesis Video Streams family answers: a request whose method and URI name no
        // operation this endpoint hosts is rejected by the front door ahead of any
        // handler, in the one envelope that family states an unroutable request in —
        // the control plane's `service::unknown_operation`, which owns that wording for
        // the whole family.
        Some(
            ::service_com_amazonaws_kinesisvideo_kinesisvideo_20170930::service::unknown_operation
                ::unknown_operation_response(),
        )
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
