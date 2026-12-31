// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-networkflowmonitor-networkflowmonitor` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE. It serves the operation the generated routing
//!   table names, under the layer that finishes every response of this service: one
//!   request id, reported in the header this protocol names a request in (see
//!   [`sdk_envelope`]), and in front of it the two refusals this service decides from the
//!   request LINE alone (see [`front_door`]). The routing decision itself is still the
//!   model's.
//! - `override_refusal` — EDITED HERE. How this service words a request the
//!   framework refused before any handler ran: AWS's own envelope and clauses, with
//!   an enum's admissible value set listed in the order the front door's own table of
//!   those values is walked, and a member's `@pattern` clause ahead of its other
//!   clauses. See [`as_this_service_states_them`] and the inline note on that method.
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
//! A sixth seam, `override_protocol`, is the one this service also takes, for the
//! members whose model declares the `date-time` form and whose generated schema dropped
//! it ([`date_time_members`]). Every OTHER timestamp of this model declares no format,
//! so it keeps the form `restJson1` gives it.

use service_common::query_error_envelope::RequestIdEnvelopeDefinition;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

pub mod date_time_members;
pub mod front_door;
pub mod quoted_values;
pub mod sdk_envelope;

/// `refusal` as this service states it: every enum requirement's value set listed in the order
/// the front door's own table of those values is walked, and a member's `@pattern` clause
/// stated ahead of that member's other clauses.
///
/// THE RULE has two halves, each about ORDER and nothing else:
///
/// * a constraint-validation message states the admissible set of an enumerated member in the
///   order the hash table those values are held in is walked — ascending bucket of each
///   value's own string hash — and not sorted, nor in the order the model happens to declare
///   the enum in. The order is derived from the values themselves, so it belongs to the
///   enumerated TYPE and holds for every enum this service declares — the monitor status a
///   listing filters on, the metric and destination category a query is started with, the
///   resource type a monitor's remote endpoint carries — rather than for the one member a
///   recording covers.
/// * where ONE member broke two constraints, the EXPRESSION it must match is reported before
///   every other requirement of that member, because the expression is the shape of the value
///   and every other requirement is a bound on it. The members themselves stay where the
///   validating walk found them.
///
/// Both happen BEFORE the clauses are rendered, so the envelope, the error count, the member
/// path, the echoed value and every other requirement still come from the one place that
/// writes them, and each order itself is the fleet's one home for it
/// (`service_common::validation_message::in_hashed_enum_order`,
/// `service_common::validation_message::in_pattern_first_order`).
///
/// A refusal that carries no violation (an unauthenticated caller) is handed back as it came:
/// there is nothing to re-order.
fn as_this_service_states_them(refusal: &Refusal) -> Refusal {
    match refusal {
        Refusal::Invalid(violations) => Refusal::Invalid(
            ::service_common::validation_message::in_pattern_first_order(violations)
                .into_iter()
                .map(::service_common::validation_message::in_hashed_enum_order)
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The `com-amazonaws-networkflowmonitor-networkflowmonitor` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with its three framework-level error renderers wrapped so a
    /// response no operation produced still names the request it answers. Identity, the
    /// protocol and the routing table are that entry's own, untouched.
    entry: RequestIdEnvelopeDefinition<crate::ServiceDefinition<Eng>>,
    /// The dispatch `override_operation` hands back: the operation the generated routing
    /// table names, under the layer that finishes every response this service's operations
    /// produce ([`sdk_envelope`]). Held on the service because that seam returns a borrow of
    /// `self`.
    served: sdk_envelope::SdkEnvelopeOperation,
    /// This service's wire protocol — the model's own `restJson1`, with the `date-time`
    /// form supplied for the members that declare it ([`date_time_members`]) — built ONCE
    /// here because [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The quoting layer is built from the SAME shared engine the generated entry is built
        // from, so a wrapped operation serves the one store and there is no second one.
        let served =
            sdk_envelope::SdkEnvelopeOperation::over(quoted_values::quoting_table(&engine));
        Self {
            // The SAME report for the responses an operation produced and the responses no
            // operation produced, so one request is named one way whichever layer answered.
            entry: RequestIdEnvelopeDefinition::reporting(
                crate::ServiceDefinition::new(engine),
                sdk_envelope::report,
            ),
            served,
            // Only the members whose model declares `date-time`: the instants this service
            // REPORTS declare no format at all, so they are written in the protocol's own
            // form, and the resolution they carry is the record's
            // (`crate::state::reported_instant`).
            protocol: ::service_common::date_time_json::DateTimeRestJson::for_members(
                date_time_members::DATE_TIME_MEMBERS,
            ),
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry: what is
        // handed back is the shared `RequestIdEnvelopeDefinition`, which reads identity,
        // protocol and the routing table straight off that entry and names the request each
        // of the three framework-level error renderers answers ([`sdk_envelope::report`]).
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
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
        // Serve the operation the generated routing table names, under the layer that
        // finishes the response ([`sdk_envelope`]). The routing DECISION is not overridden:
        // the key is resolved by the model's own protocol, and a request the table cannot
        // serve is declined here so the framework's routing-error path stays as it was.
        self.entry
            .routes(req)
            .then_some(&self.served as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // THE CODE is `ValidationException` — the modelled 400 for a bad request on
        // every operation of this service, and the code the shared AWS rendering
        // picks here, so what a client branches on is unchanged.
        //
        // THE MESSAGE is stated by the workspace's ONE renderer of an AWS
        // constraint refusal, `service_common::aws_validation_refusal`: it keeps the
        // framework's envelope, its member paths, its error count and every other
        // requirement, and restates only the renderings that are AWS's rather than the
        // framework's — a `@pattern` quoted WITHOUT the whole-value anchors a model
        // wraps the service's expression in (the check itself still uses the model's
        // expression as written), and a collection's `@length` clause stated without a
        // value half for a collection the shared walk could not render.
        //
        // The value a COLLECTION member's clause quotes is restored BEFORE this seam is
        // reached, by the layer that still has the request ([`quoted_values`]): a list and a
        // map have no scalar rendering, so the framework's walk stores its own size summary
        // for one and the renderer above drops that half — while AWS quotes the collection
        // itself.
        //
        // The one thing chosen here is the ORDER an enum's admissible value set is
        // listed in and the order one member's clauses are stated in
        // (`as_this_service_states_them`).
        //
        // An authentication refusal keeps the framework's wording and its 403: it is
        // not an input-constraint failure, and the renderer declines it.
        //
        // A boundary refusal also keeps the framework's SHAPE whole: it closes at the
        // constraint clause. The framework decides it at the request boundary, so nothing
        // is surfaced from the plane behind this front door and nothing follows that
        // clause — unlike the three conditions whose answer IS a surfaced call's own
        // (`crate::state::surfaced_refusal_message`).
        ::service_common::aws_validation_refusal(&as_this_service_states_them(refusal))
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it.
        //
        // ONE such request is answered by this service rather than by the entry: one whose
        // TARGET is longer than the front door serves ([`front_door`]). That length is
        // decided before any route is looked at, so the door cannot be shut for the routes
        // the model binds and open for a method it does not — and the answer is the one the
        // door gives a routed request, named by the id every answer of this service reports
        // ([`sdk_envelope::report`]).
        //
        // Everything else keeps `None`, which renders the protocol-correct default for this
        // service's envelope (query -> 400 InvalidAction text/xml, awsJson -> 404,
        // rpcv2Cbor -> 404, rest -> 501).
        front_door::over_long_request_target(req.uri())
            .then(|| sdk_envelope::report(front_door::uri_too_long_response()))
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
        // THE RULE: a timestamp member travels in the form its MODEL declares. The members
        // this service reads a query window from declare `@timestampFormat("date-time")`, so
        // they carry an RFC 3339 STRING — including the numeric-UTC-offset rendering a stock
        // client writes, which this codec reads and the library's `Z`-only reader refuses.
        // The members this service REPORTS an instant in declare no format (they target its
        // own `Iso8601Timestamp`, a bare `timestamp`), so they are left to the protocol's own
        // form: the epoch-seconds NUMBER `restJson1` writes a format-less timestamp as.
        Some(&self.protocol)
    }
}
