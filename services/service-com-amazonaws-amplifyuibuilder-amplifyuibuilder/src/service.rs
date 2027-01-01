// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-amplifyuibuilder-amplifyuibuilder` service: how it claims requests and how it words the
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
//!   generated routing table. Return `Some(op)` to route one yourself. THIS SERVICE
//!   uses it to serve every routable request through
//!   [`untyped_errors::UntypedErrorOperation`], which runs the operation the routing
//!   table names and then removes from the response the framework rendered the parts of
//!   the error-type discriminator this service does not answer, for the reason named in
//!   [`untyped_errors`]: AmplifyUIBuilder names no exception of its app-environment
//!   resource calls on the wire, so a client classifies such a refusal by status, while a
//!   refusal of the ARN-addressed tagging operations does name its shape in one header.
//!   That same wrapper is the single response path this service's responses
//!   leave through, so it is also where [`front_door`] finishes each one with the two
//!   headers AWS's fronting layer adds to every AmplifyUIBuilder response.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. THIS SERVICE words one here: a request that fails the
//!   model's own input rules is answered with the exception this service's model
//!   declares for an invalid input value, so a refusal caught at the boundary and one
//!   caught in a handler name the same shape — except for the classes the layer AHEAD
//!   of this service answers in its own voice ([`request_validation`]): a request BODY
//!   outside the value set the model declares for one of its members, an entity name
//!   submitted empty ([`entity_names`]), the tag parameters the resource-tagging layer
//!   weighs ([`tagging_layer_bounds`]) and the `appId` a codegen-job read resolves to an
//!   app ([`app_resolution`]) — and except for the `@length` and `@range` bounds of a
//!   value this endpoint does not apply at all ([`unapplied_value_bounds`]), which are
//!   served rather than refused. See the inline note on that method.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. THIS SERVICE keeps the framework's own rendering
//!   of that failure — the protocol-correct default, which for restJson1 is a 501 —
//!   and returns it from this seam rather than returning `None`, only so that it, too,
//!   is finished through [`front_door`]: a response that named no operation declares
//!   the same media type and carries the same kind of validator as one that did. See
//!   the inline note on that method. It also answers for the one plane this service
//!   serves outside the model — the artifact a settled codegen job published, claimed
//!   through `override_operation` (see [`codegen_artifacts`]) — when a request to such an
//!   address is not the presigned read that plane serves.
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

pub mod app_resolution;
pub mod codegen_artifacts;
pub mod entity_names;
pub mod front_door;
pub mod request_validation;
pub mod tagging_layer_bounds;
pub mod unapplied_value_bounds;
pub mod untyped_errors;

/// The exception this service's model declares for an input value its own rules refuse:
/// the one shape documented as "an invalid or out-of-range value was supplied for the
/// input parameter", and a common error of every operation
/// (`smithy_query(query="shape",shape="InvalidParameterException",model_path="services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json")`
/// — `errorKind` client, `httpError` 400, which is the status the framework already
/// answers a refusal with).
///
/// It is what [`EmulatedService::override_refusal`] names for a refusal the framework
/// found while reading or walking the request, so an out-of-bound value and a value a
/// handler checks itself are reported as one class. Which parts of the discriminator the
/// rendered response keeps is [`untyped_errors`]'s job, as for every other exception of
/// this service.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The `com-amazonaws-amplifyuibuilder-amplifyuibuilder` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The route serving the ARTIFACT a settled codegen job published. Claimed through
    /// [`Service::override_operation`], which hands it the requests it claims (see
    /// [`codegen_artifacts`]), and built once because that seam returns a borrow of it.
    codegen_artifacts: codegen_artifacts::CodegenArtifactRoute<Eng>,
    /// The wrapper `override_operation` hands back for every routable request,
    /// built once because that seam returns a reference to it. It holds the same
    /// modelled operations the generated table holds, each served behind the layer that
    /// validates a request's BODY against that operation's own input schema
    /// ([`request_validation`]).
    untyped: untyped_errors::UntypedErrorOperation,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            untyped: untyped_errors::UntypedErrorOperation::new(request_validation::table(&engine)),
            codegen_artifacts: codegen_artifacts::CodegenArtifactRoute::new(Arc::clone(&engine)),
            entry: crate::ServiceDefinition::new(engine),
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
        // A request that FOLLOWS the address a settled codegen job published is claimed by
        // this service: the address is presigned, so the request carries no `Authorization`
        // header for the route key to be read from, and its path binds no modelled
        // operation, so nothing modelled is diverted here. Whether it is SERVED — the
        // presigned presentation, the method, and whether the address names an artifact
        // this store holds — is decided after the framework has verified the signature
        // (see [`codegen_artifacts`]).
        if crate::state::parse_codegen_artifact_path(parts.uri.path()).is_some() {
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
        // The DOWNLOAD of the artifact a settled codegen job published, which the generated
        // table cannot serve: the model binds no operation to that path, because the
        // artifact is what a `CodegenJobAsset` member points at rather than an API call.
        // Claimed here so that the framework's own request authentication verifies the
        // presigned signature of the address before the route runs (see
        // [`codegen_artifacts`]).
        if self
            .codegen_artifacts
            .claims(req, self.entry.identity().signing_name())
            .is_some()
        {
            return Some(&self.codegen_artifacts as &dyn ErasedOperation);
        }
        // Every routable request is served through the wrapper: it runs the
        // operation its own routing key names, served behind the layer that validates
        // the request's BODY against that operation's input schema
        // ([`request_validation`]) — the framework still owns the whole walk and every
        // status, message and member it answers with — and then removes the error-type
        // discriminator from whatever it answered (see [`untyped_errors`]). NOT a
        // re-route: the key is the one the generated table's own protocol resolves, and
        // the wrapper's table is keyed by that same key, so a key this model does not
        // name resolves to `None` here exactly as it does in the generated table and the
        // router's routing-error path is unchanged.
        let routing_key = self.entry.protocol().routing_key(req).ok()?;
        self.untyped
            .serves(routing_key)
            .then_some(&self.untyped as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // A request that fails the model's own input rules is refused for the reason
        // [`INVALID_PARAMETER_EXCEPTION`] is declared for, so it is answered with that
        // shape rather than with the framework's `ValidationException` — a shape this
        // service's model does not declare. It covers the classes the framework reports
        // structurally — a required member that was absent, and a value outside a
        // declared `@length` / `@range` / `@pattern` / enum / uniqueness bound — because
        // to a caller each is an input parameter this service would not accept, and this
        // service declares no other 400 for one. All but the one class named at the
        // bottom of this comment, which the layer ahead of this service refuses before a
        // refusal ever reaches here.
        //
        // This seam is reached only for the refusals the framework can describe
        // structurally, so it is not what makes a refusal leave UNTYPED: a request the
        // framework could not read at all (a body that is not well-formed JSON, a member
        // carrying the wrong JSON type) reaches no seam and is worded by the framework
        // itself. Removing the name every one of them arrives with is
        // [`untyped_errors`]'s job, for every answer of this service alike.
        //
        // The MESSAGE is the one the framework renders for the same violations, so
        // only the code moves: `override_refusal` replaces the code and the message
        // together, so the message is restated rather than changed. `None` when there
        // is nothing to state, which keeps the framework's default wording.
        //
        // An authentication refusal is left alone: it is not an input-value failure,
        // and it is answered before this service's response path runs.
        //
        // One class of refusal is NOT this service's own and is not reworded here: a
        // value outside an enum's value set inside the request BODY is refused by the
        // fronting layer, ahead of the modelled error channel, in a document of its own.
        // Nor are the three the layer ahead of this service words for ONE operation each:
        // an entity name submitted empty, the tag parameters the resource-tagging layer
        // weighs, and the `appId` a codegen-job read resolves to an app. That layer is the
        // front door every operation is served behind ([`request_validation`]), which is
        // the only place those rules can live: this seam is handed the violations alone,
        // with no operation, so it cannot tell a body member from one bound to the URI, nor
        // which operation carried it.
        //
        // And one class never reaches this seam at all: a value outside the `@length` or
        // `@range` bound the model declares for it is ADMITTED by this endpoint, so such a
        // request is served rather than refused ([`unapplied_value_bounds`]). What reaches
        // here is the rest — an absent required member, a `@pattern`, a value set, a
        // repeated element — worded as above.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: INVALID_PARAMETER_EXCEPTION.to_string(),
                message: aws_smithy_schema_server::envelope(violations)?,
            }),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. The ENVELOPE is left to the framework: this is
        // the protocol-correct default rendering (rest -> 501), rendered here rather
        // than by returning `None` only so that it, too, leaves through this
        // service's front door — the media type and the `ETag` AWS's fronting layer
        // puts on every response it serves, including one that named no operation.
        // A request to an artifact address this route declined — a method other than the
        // read of a document, or a read stating no presigned authorization for the
        // location — is exactly this case by construction, so the plane answers for its
        // own addresses rather than leaving the modelled routing failure to speak for
        // them.
        if crate::state::parse_codegen_artifact_path(::service_common::request_path(req.uri()))
            .is_some()
        {
            return Some(codegen_artifacts::declined(req));
        }
        Some(front_door::served(self.entry.routing_error_response(req)))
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
        //
        // NOT finished through `front_door`, unlike every response this service's own
        // path renders: the default rendering is reached only by MOVING the error into
        // `framework_error_response`, and this seam holds a borrow of an error that is
        // not `Clone`, so there is nothing here to finish. A transport failure the
        // emulator detects before this service ran is the emulator's own signal rather
        // than an AmplifyUIBuilder response, so it is left to the framework whole.
        let _ = error;
        None
    }
}
