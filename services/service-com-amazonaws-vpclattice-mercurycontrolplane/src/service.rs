// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-vpclattice-mercurycontrolplane` service: how it claims requests and how it words the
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
//! A sixth seam, `override_protocol`, is taken here too: it settles the WIDTH of the
//! fractional-second component RFC 3339 leaves optional, which the format alone does not
//! state. This control plane answers every `date-time` member at MILLISECOND precision —
//! three digits, an instant on the second included — so the shared `restJson1` date-time
//! codec is held in a field and handed back from that seam
//! ([`EmulatedService::protocol`]). Nothing else about the codec changes: the model's own
//! `restJson1` reads and writes every other member.
//!
//! One thing about a FAILURE is settled here too, over both places a service answers from: the
//! FORM the `x-amzn-errortype` header names a refused input's error shape in
//! ([`validation_error_type`]), which this service's wire carries qualified by the locator of
//! the namespace declaring the shape rather than as a bare name. It is put on what the
//! operations answer and on what the generated definition renders itself
//! ([`served_error_shape`]), so one form holds whichever layer refused the request.
//!
//! Beside the modelled operations this service serves ONE request no routing key names: a
//! service's OWN TRAFFIC, sent to one of the names a lattice service answers at. That is the
//! DATA plane ([`data_plane`]), claimed in [`EmulatedService::can_handle`] and served from
//! [`EmulatedService::override_operation`], which is what hands it the in-process transport a
//! `forward` to a `LAMBDA` target group invokes the function over ([`lambda_target`]). That
//! plane is mounted ONCE PER KIND OF CALLER — a request presenting a SigV4 credential and one
//! presenting none — because whether the emulator AUTHENTICATES a request is carried by the
//! auth schemes the serving operation declares, and the service's own auth policy decides
//! about the principal the emulator authenticated ([`data_plane_authorization`]).

pub mod data_plane;
mod data_plane_authorization;
mod lambda_target;
mod reported_dynamic_sni;
pub mod request_validation;
pub mod served_error_shape;
pub mod validation_error_type;

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

/// The error code this service answers a request refused for a modelled input
/// constraint with: the `ValidationException` (`@httpError 400`) every operation of this
/// service declares, which is also the code the framework's own default picks there.
/// Restated here because a reworded refusal replaces the code and the message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `violation` with its `@pattern` requirement quoted the way this service quotes one: the
/// expression the WHOLE VALUE has to match (`service_common::validation::whole_value_expression`,
/// the shared home for that rendering, which `crate::state::reported_pattern` renders a
/// handler-checked pattern through too). Every other violation is left exactly as the
/// framework's walk reported it.
///
/// Only the RENDERING is restated: the check the walk ran used the model's pattern as
/// written, so a value that merely contains a match is still refused.
fn requoting_pattern(violation: &Violation) -> Violation {
    let ViolationKind::Pattern(pattern) = &violation.kind else {
        return violation.clone();
    };
    Violation {
        kind: ViolationKind::Pattern(::service_common::validation::whole_value_expression(
            pattern,
        )),
        ..violation.clone()
    }
}

/// State a request the framework refused before any handler ran the way this service
/// states it, or `None` to keep the framework's own wording.
///
/// A refusal of a MODELLED OPERATION's input never reaches here: it is answered in front of
/// the operation, in the modelled `ValidationException` with the `reason` and `fieldList`
/// members this envelope cannot carry ([`request_validation`]). What is left for this seam is
/// a refusal of a request no modelled operation serves.
///
/// The envelope (`N validation error(s) detected: `), the clause
/// `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>`, the
/// member paths and every requirement stay the framework's
/// (`aws_smithy_schema_server::envelope`), so this service cannot drift from them; the
/// one thing restated is how a `@pattern` requirement quotes its expression.
///
/// `service_common::aws_validation_refusal` is not used for the whole refusal because it
/// also drops the value half of a COLLECTION's `@length` clause, which this service
/// states with the framework's own summary of the collection; the `@pattern` rendering is
/// taken from that crate's shared home for it instead.
fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let restated: Vec<Violation> = violations.iter().map(requoting_pattern).collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: ::aws_smithy_schema_server::envelope(&restated)?,
    })
}

/// The `com-amazonaws-vpclattice-mercurycontrolplane` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with the responses IT renders naming their error shape as this
    /// service's `restJson1` wire names one
    /// ([`served_error_shape::ServedErrorShapeDefinition`]) — the other half of what
    /// [`Self::validation`] covers, so one envelope covers every answer.
    entry: served_error_shape::ServedErrorShapeDefinition<crate::ServiceDefinition<Eng>>,
    /// The shared engine, for the one request this service serves that names no modelled
    /// operation: a lattice service's own traffic ([`data_plane`]).
    engine: Arc<Eng>,
    /// That traffic's plane, mounted as the operation it is served by: this one serves a
    /// request that presents NO credential, which nothing authenticated (see [`data_plane`]).
    data_plane_unsigned: data_plane::DataPlane<Eng>,
    /// See [`Self::data_plane_unsigned`]: the mounting that serves a request presenting a
    /// SigV4 credential, whose signature the emulator verifies before the plane runs.
    data_plane_signed: data_plane::DataPlane<Eng>,
    /// This service's wire protocol: the model's own `restJson1`, rendering every
    /// `date-time` member at the width this control plane answers one in. Built ONCE here
    /// because [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
    /// Serves every modelled operation of this service, stating a refusal of its input in
    /// the modelled `ValidationException` ([`request_validation`]), reporting on a target
    /// group's own answer the configuration member the live wire carries beside the modelled
    /// ones ([`reported_dynamic_sni`]), and naming the error shape of whatever it answered the
    /// way this service's wire names one ([`served_error_shape`]). Built once here
    /// because [`Service::override_operation`] hands back a borrow of it.
    validation: served_error_shape::ServedErrorShape,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: served_error_shape::ServedErrorShapeDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
            ),
            data_plane_unsigned: data_plane::DataPlane::unsigned(Arc::clone(&engine)),
            data_plane_signed: data_plane::DataPlane::signed(Arc::clone(&engine)),
            protocol: ::service_common::date_time_json::DateTimeRestJson::milliseconds(),
            validation: served_error_shape::ServedErrorShape::new::<::engine::InMemoryEngine>(),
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
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) if key == self.entry.identity().signing_name() => true,
            // And a SERVICE's own traffic: a request addressed to a service this crate holds
            // a record for ([`data_plane::claims_parts`]). Such a request names no modelled
            // operation and carries no credential scope naming this service — its host is one
            // of the service's own, whose first label names no service of AWS, or the host
            // this control plane ANNOUNCED for clients to dial — so
            // the front door could resolve no target service for it and answered
            // `404 UnknownService`, for an address a client of the emulated network holds.
            //
            // The claim is narrowed to a service this crate HOLDS, read from the one shared
            // store, rather than to a host or a path shape alone, so one request keeps one
            // claimant; the announced-address reading, whose host is this emulator's own front
            // door, is narrowed further still ([`data_plane::claims_parts`]).
            _ => data_plane::claims_parts(&*self.engine, parts, &self.entry),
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
        // The one request served from here is a lattice SERVICE's own traffic, which names no
        // modelled operation by construction: no modelled operation is bound at a service's
        // own request path. It is decided by the SAME rule the claim above used
        // ([`data_plane::DataPlane::claims`]), so the claim and the serving cannot disagree,
        // and every other request resolves through the generated routing table.
        //
        // WHICH mounting serves it is the kind of caller the request is
        // ([`data_plane::DataPlane::serves`]): a request presenting a SigV4 credential is
        // served by the mounting that declares that scheme, so the emulator verifies it before
        // the plane runs, and one presenting none by the mounting that declares no scheme at
        // all. Naming the mounting is what keeps that verification in front of this plane.
        if self.data_plane_unsigned.claims(req, &self.entry) {
            for mounting in [&self.data_plane_signed, &self.data_plane_unsigned] {
                if mounting.serves(req) {
                    return Some(mounting as _);
                }
            }
        }
        // Every MODELLED operation is served through the input-validation layer, which states
        // a refused input in that operation's own `ValidationException` — with the `reason`
        // the model requires and the `fieldList` a client reads the offending member out of —
        // and hands a request it faults nothing in to the generated routing table untouched
        // ([`request_validation`]). Around it sits the one rewrite of a rendered SUCCESS body
        // this service needs: a target group's answer carries a configuration member this
        // model snapshot declares nowhere ([`reported_dynamic_sni`]). A request that addresses
        // no modelled operation is left to the framework, which answers it exactly as before.
        if self.validation.serves(&self.entry, req) {
            return Some(&self.validation as _);
        }
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. A refusal for a modelled input constraint is stated
        // with the `@pattern` requirement quoted as this service quotes one — the
        // expression without the whole-value anchors the model writes around it —
        // and with the framework's envelope, clauses and member paths otherwise
        // untouched. The code travels with the message: it stays the modelled
        // `ValidationException`, which is what the framework answers too.
        // An authentication refusal is not an input-constraint failure, so it
        // keeps the framework's 403 code and wording.
        stated_refusal(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. A lattice service's own traffic is served through
        // `override_operation` instead ([`data_plane::DataPlane`]), which is what hands that
        // plane the in-process transport a `forward` to a `LAMBDA` target group invokes the
        // function over.
        //
        // Anything else keeps the protocol-correct default for this service's envelope
        // (rest -> 501) by returning `None`.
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
        // Every timestamp member of this model targets `com.amazonaws.vpclattice#Timestamp`,
        // which carries `@timestampFormat("date-time")`
        // (`smithy_query(query="shape",shape="Timestamp")`), and the member docs say the
        // instant is reported "in ISO-8601 format". RFC 3339 leaves the fractional-second
        // component optional and its width to the writer, so the declared format alone does
        // not settle a member's text: this control plane answers every such member at
        // MILLISECOND precision — exactly three digits, an instant on the second included —
        // and that width belongs to the service, so it is supplied once here rather than by
        // each projection that builds an instant.
        //
        // Reading is unchanged: a date-time sent by a client is parsed at whatever precision
        // it carries.
        Some(&self.protocol)
    }
}
