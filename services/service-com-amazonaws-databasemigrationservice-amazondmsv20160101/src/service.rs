// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-databasemigrationservice-amazondmsv20160101` service: how it claims requests and how it words the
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
//!   generated routing table. This service DOES take it, and not to change which
//!   operation serves a request: every request the generated table can serve is served
//!   through the shared refusal wrapper, which delegates to that same table entry and
//!   puts the served operation and the request within reach of the refusal wording
//!   (see [`endpoint_settings`]).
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
//! A sixth seam, `override_protocol`, is one this service DOES take: the model declares
//! `@timestampFormat("date-time")` on one of its two timestamp shapes, so the members that
//! resolve to it travel as RFC 3339 strings while every other timestamp keeps the
//! `awsJson1_1` epoch-seconds form (see [`date_time_members`]).
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

/// The order DMS states an enum's value set in when it refuses a value outside it, which
/// is the service's own rather than the model's declaration order.
mod enum_value_sets;

/// How this service states a request its model's own rules refused before any handler ran.
mod refusals;

/// Which operations hold a request against the MODEL itself, and so which error code their
/// boundary refusals come back under.
mod model_validated;

/// How this service states a value an endpoint's engine-settings block does not admit.
mod endpoint_settings;

/// How an endpoint request's settings are READ, which is the front half of the wrapper every
/// request this service serves goes through.
mod endpoint_setting_spelling;

/// Which timestamp members of this model carry the `date-time` form it declares for them,
/// which the protocol this file serves supplies.
pub mod date_time_members;

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;

/// The error code DMS answers an argument it will not accept with — a VALUE outside what
/// the argument takes, and a request its model's own rules refused before any handler ran.
///
/// This service's model declares the shape nowhere (it is in no operation's `errors`), yet
/// DMS answers a rejected argument with it, so the code is named here rather than
/// taken from a modelled error. The handler-side path to the same code is
/// [`crate::scaffolded::Scaffolded::invalid_parameter_value`], so a value DMS rejects at
/// the request boundary and one a handler rejects carry the one code.
const INVALID_PARAMETER_VALUE_EXCEPTION: &str = "InvalidParameterValueException";

/// The `com-amazonaws-databasemigrationservice-amazondmsv20160101` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeAwsJson,
    /// The wrapper every request the routing table can serve is served through, held here
    /// because [`Service::override_operation`] hands back a borrow of it.
    refusals: endpoint_setting_spelling::EndpointSettingSpelling,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            protocol: ::service_common::date_time_json::DateTimeAwsJson::aws_json_1_1_for_members(
                date_time_members::DATE_TIME_MEMBERS,
            ),
            refusals: endpoint_setting_spelling::EndpointSettingSpelling::new(
                ::service_common::restated_refusal::RestatedRefusalOperation::new(
                    endpoint_settings::REFUSAL_RESTATEMENT,
                ),
            ),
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
        // Every request the generated routing table can serve is served through the refusal
        // wrapper, which delegates to that same table entry — so the routing stays the
        // model's and the framework keeps the whole walk — and then states the one sentence
        // of this service that can only be worded once the response exists (see
        // [`endpoint_settings`]). It is also what puts the served operation in scope for
        // [`refusals`], which the framework hands the violations alone. A request the table
        // cannot serve is declined here, so the router answers it as the unroutable request
        // it is.
        ::service_common::restated_refusal::routes(&self.entry, req)
            .then_some(&self.refusals as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // DMS answers a request its model's own rules refused as a PARAMETER-VALUE fault
        // rather than as a generic validation failure, whichever rule the argument broke —
        // an absent required member, a bound, a pattern, a value outside the set an enum
        // shape admits: the code is [`INVALID_PARAMETER_VALUE_EXCEPTION`] (HTTP 400, as the
        // framework already answers), which is also the code a handler of this service
        // refuses a rejected parameter value with, so a client branching on the code sees
        // one code for a refused argument. The operations that hold a request against the
        // MODEL itself keep the modelled-validation code instead ([`model_validated`]). The
        // words are [`refusals::stated`], over the workspace's shared wording for AWS's
        // constraint envelope.
        //
        // An authentication refusal keeps the framework's own code and wording: this
        // service has no recorded answer for it.
        match refusal {
            Refusal::Invalid(_) => refusals::stated(refusal),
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own `awsJson1_1` in every respect but one: a timestamp member whose
        // model declares the `date-time` form is read and written as that STRING rather than
        // as the protocol's epoch-seconds number, which is the form the model declares for
        // the members that declare no format. Which members those are is
        // [`date_time_members`]; the correction itself is the workspace's one reading of the
        // rule.
        Some(&self.protocol)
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
