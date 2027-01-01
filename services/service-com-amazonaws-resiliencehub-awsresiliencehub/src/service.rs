// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-resiliencehub-awsresiliencehub` service: how it claims requests and how it words the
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
//!   before any handler ran. EDITED HERE: a value one of the rules this service's request
//!   schema declares refused is stated as that validator's own bracketed report
//!   ([`schema_findings`]) rather than in the AWS-wide counted envelope.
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
//! A failure of this service names its error shape in BOTH places a JSON failure can name it:
//! the `x-amzn-errortype` response header a REST client resolves it from, and the body's
//! discriminator member beside the error shape's own modelled members ([`error_type_locator`]
//! names the two places, [`rest_json_error_body`] states the rule). That is what the
//! framework's shared `restJson1` renderer writes, so this service takes neither the
//! `override_protocol` seam nor a codec of its own.

/// Where a failure of this service names its error shape: the `x-amzn-errortype` header and
/// the body's discriminator member.
pub mod error_type_locator;

/// What the body of a failure this service answers carries.
pub mod rest_json_error_body;

/// How a value one of the rules this service's request schema declares refused is stated.
pub mod schema_findings;

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;

/// Whether the request these `parts` came from matches this service's SigV4 signing name
/// AND the URI path space its own model publishes (`crate::ROUTE_PATH_SEGMENTS`, derived
/// from the model's `smithy.api#http` URIs at build time — one literal first segment per
/// operation, e.g. `/list-apps`, `/describe-app`).
///
/// `emulator_server::can_handle_based_on_route_key_and_path` is the agent-immutable owner
/// of that rule, and it is CALLED here rather than re-implemented: the request's route key
/// must match this service's signing name AND its first URI path segment must be one of
/// the segments passed, by exact segment equality. The shim is the same one
/// `appconfig`, `appconfigdata`, `ivs` and `ivsrealtime` use, and it keeps this crate's
/// dependency set — and so the workspace lock file every concurrent change rewrites —
/// untouched.
///
/// The helper takes a whole `http::Request` while [`Service::can_handle`] is handed only
/// the request's parts, so the two things it reads — the URI and the headers — are
/// re-presented to it as a bodiless request. It reads neither the body nor the method, so
/// nothing it decides on is missing.
fn claims_route_key_and_own_path(parts: &http::request::Parts) -> bool {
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

/// The `com-amazonaws-resiliencehub-awsresiliencehub` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry: this model's own `restJson1` identity, routing table and error
    /// renderers, which name a failure's error shape in the header AND in the body
    /// ([`error_type_locator`]).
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

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `resiliencehub` — a signing name it SHARES with the V2
        // Resilience Hub endpoint (`services/service-com-amazonaws-resiliencehubv2-\
        // ngrhservicecore`, `aws.auth#sigv4` name `resiliencehub`, the same
        // `endpointPrefix`). The router resolves a request's routing key from the SigV4
        // credential scope first, so both services see the same key, and claiming on the
        // signing name ALONE makes BOTH claim every request — which the router refuses as
        // `500 AmbiguousService` (in an awsJson envelope, which no restJson1 client can
        // parse) instead of serving either.
        //
        // AWS separates the two by API version in the URI path, which is what this claim
        // uses: this model is `restJson1` with each operation bound under its own literal
        // first segment (`/list-apps`, `/create-resiliency-policy`, …), so the generated
        // `ROUTE_PATH_SEGMENTS` names them all and the claim is the route key AND one of
        // them, leaving the V2 `/v2/…` space to V2 alone.
        claims_route_key_and_own_path(parts)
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // `None`: the modelled sequence is read and answered by this model's own `restJson1`,
        // whose failures name the error shape in the `x-amzn-errortype` header AND in the
        // body's discriminator member — which is what this service's wire carries
        // ([`rest_json_error_body`]).
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // This service does not state a constraint violation in the common AWS
        // framework form that counts the errors and names the member: it validates the
        // request against the operation's modelled input as a SCHEMA and reports what that
        // validation found as the validator's own bracketed list of findings, one per rule
        // the request broke — whichever operation and whichever member carried the value.
        // [`schema_findings`] is where that report is built; it answers `None` for a
        // refusal it has no finding for, so those keep the framework's wording.
        //
        // The CODE is restated with the message, because a message without its
        // matching code is worse than leaving both alone: this service models
        // `ValidationException` (HTTP 400) as the client-input error of every
        // operation, and that is the code the framework's own default names here.
        let Refusal::Invalid(violations) = refusal else {
            // An authentication refusal is the framework's 403 to word, not ours.
            return None;
        };
        let message = schema_findings::constraint_report(violations)?;
        Some(Refused {
            code: crate::state::VALIDATION_EXCEPTION_CODE.to_string(),
            message,
        })
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. `None` keeps the protocol-correct default this
        // service's envelope renders (rest -> 501), which already names its error shape the
        // way this wire carries it ([`error_type_locator`]).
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
