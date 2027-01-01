// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-codeguruprofiler-codeguruprofiler` service: how it claims requests and how it words the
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
//! ## This service's edited seam: how a broken constraint is stated
//!
//! CodeGuru Profiler words a constraint refusal from the REQUEST — the member path, the
//! value as submitted, and the requirement as the service itself states it (a `@pattern`
//! without the `^` / `$` anchors a model spells the whole-string match with, an enum value
//! set as this service's own enum declares it). Two parts of that sentence the framework
//! cannot produce on its own:
//!
//! * the value a clause echoes. The framework's constraint walk stores it ELIDED (a
//!   256-byte prefix plus `... [<n> bytes]`, a marker AWS never emits), because a clause
//!   interpolates whatever is stored and a caller controls the length. The unelided value
//!   is only recoverable from the built input, which [`Service::override_refusal`] is never
//!   handed — it is given the violations alone.
//! * the value a clause states at a LIST member when one of its ELEMENTS failed. AWS
//!   reports such a failure at the list and echoes the whole list; the violation carries
//!   the one element.
//!
//! [`StatedPerOperation`] is where both come from: each modelled operation is served
//! wrapped in it, the wrapper asks `service_common::validation` for the framework's OWN
//! violations against that operation's input schema — echoes restored — together with the
//! request's own lists, and [`validation`] turns them into the sentence.
//! `override_refusal` states a refusal that reaches the centralized walk anyway through
//! that same module, so the wording lives in ONE place.
//!
//! The refusals a HANDLER words — a profiling group that is not there, a name already
//! taken, a range holding no profile — are not here: they are built by the shared helpers
//! in [`crate::state`] so every operation states them one way.
//!
//! ## The audit leg every modelled call is served through
//!
//! Each control-plane call of this service's API is a management event of the account,
//! recorded where CloudTrail's `LookupEvents` reads it. That is a property of SERVING a call
//! rather than of any one operation, so it is not written per handler: the entry below routes
//! through the AUDITED operations ([`management_events`]), each of them served behind the
//! refusal wording above. The agent data-plane calls are served from that same table and
//! recorded nowhere, for the reason that module states.
//!
//! ## Who may make an agent call
//!
//! The permissions a profiling group's resource-based policy grants are the agent's
//! (`PutPermission`: the action group "grants permission to perform actions required by the
//! profiling agent, ConfigureAgent and PostAgentProfile permissions"), and that policy is a
//! document about ONE group. So those two operations decide the caller against the policy of
//! the group the request addresses before they touch it — [`authorization`], which holds that
//! decision, the stores it is read from and the sentence a refusal carries.

pub mod management_events;
pub mod authorization;
mod validation;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    Refusal, Refused, ServerHttpProtocol, Service, Violation,
};
use std::sync::Arc;

/// The `com-amazonaws-codeguruprofiler-codeguruprofiler` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, routing through this service's AUDITED operations: every
    /// control-plane call it serves is a management event of the account, recorded where
    /// CloudTrail's `LookupEvents` reads it (see [`management_events`]). The wrapper answers
    /// the audited routing table and hands back everything else — identity, the protocol, the
    /// framework-level error renderers — from the generated definition untouched, so every
    /// layer that resolves an operation for a request reaches the recorded one. Each row of
    /// that table is the generated operation wrapped in [`StatedPerOperation`], so a refused
    /// request is still worded the way this service words it, and built from the SAME shared
    /// engine, so a wrapped operation reads and writes the one store.
    entry: ::service_common::audited_operation::AuditedDefinition<crate::ServiceDefinition<Eng>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: ::service_common::audited_operation::AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                // EVERY modelled operation (23 of them, one per file in `src/ops/`), because
                // both rules are the service's and not one operation's: an operation whose
                // input declares no constraint simply never has a violation to state, and a
                // call is a management event because this service served it. A
                // still-scaffolded operation is served there too — the framework refuses a
                // bad request before any handler runs, so its refusals are this service's
                // words even while its success path is a 501.
                management_events::audited_table(&engine),
            ),
        }
    }
}

/// One modelled operation, served so that a refused request is stated the way this service
/// states it: the value as submitted, and a list-element failure reported at its list.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery ([`stated_refusal`]), so this cannot refuse a request the framework's own
/// walk would accept, nor accept one it would refuse. The cost is that a request this
/// wrapper does not refuse is read twice, once here and once in the operation's own
/// sequence, because the framework hands no already-built input to an operation. The
/// structurally right place for the collecting half is the frozen crate — handing a
/// handler, or `override_refusal`, the input it already built — which
/// `services/common/src/validation.rs` records as the core seam this re-read exists only
/// until.
/// How ONE operation's refusal is read from the request, held as the one function pointer
/// that is per operation.
///
/// The wrapper below is NOT generic over the operation: the deciding in its `run` is the
/// SERVICE's, identical for every operation it serves, so it is one compiled body holding
/// this pointer rather than a copy per operation — a binary that links every service of this
/// workspace carries one copy of each generic body per operation of every service.
type StateRefusal =
    fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<(Vec<Violation>, Refused)>;

struct StatedPerOperation {
    operation: Box<dyn ErasedOperation>,
    state: StateRefusal,
}

impl StatedPerOperation {
    /// Wrap one operation, already constructed from the shared engine, beside the statement
    /// of a refusal read against its own input.
    ///
    /// `pub(super)` for [`management_events`], which wraps each AUDITED operation in this
    /// layer as it files it: the wording is this service's whichever table serves the
    /// request, and the audited call stays inside so a record reports the operation's own
    /// input and outcome.
    pub(super) fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            operation: Box::new(operation),
            state: stated_refusal::<O>,
        }
    }
}

/// This service's answer to every modelled constraint `req` breaks, for the operation `O`:
/// the violations the framework's own walk finds, and the wording [`validation`] gives
/// them. `None` when the request breaks none — and for a failure that is NOT a refusal (a
/// body the codec cannot read at all, a member of the wrong type), which the framework's
/// own walk answers in its own envelope.
///
/// The collecting half is the tree's shared one,
/// `service_common::validation::refusing_violations_with_lists`: one read of the request
/// yields the framework's own violations (the protocol's deserializer for an absent
/// `@required` member, `constraints::validate` over the built input) with each value echo
/// restored to the bytes the caller sent, plus the request's own lists — the value a clause
/// stated at a LIST member needs and no violation carries. Nothing is re-checked here, and
/// no second copy of that walk lives in this crate: both halves are bounded where those
/// bounds are stated.
fn stated_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let (violations, lists) =
        service_common::validation::refusing_violations_with_lists::<O>(protocol, req);
    let stated = validation::refusal(&violations, &|| lists.clone())?;
    Some((violations, stated))
}

impl ErasedOperation for StatedPerOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = (self.state)(svc.definition().protocol(), req);
            if let Some((violations, stated)) = refused {
                return svc
                    .definition()
                    .refusal_response(ProtocolError::Invalid(violations), Some(stated), req);
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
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
        _req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Nothing to re-route: the entry itself answers the AUDITED table
        // ([`management_events::audited_table`]), whose rows are the generated operations
        // wrapped in `StatedPerOperation`, so the router already resolves this service's own
        // recorded, refusal-wording operation for every request the model names. Kept as an
        // explicit `None` rather than left to the trait default so this file still shows,
        // beside the other four seams, that the routing one is deliberately unused.
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent required
        // member, or a value outside a declared bound) to let this service reword it. It is
        // handed the violations ALONE — no request — so it can neither echo the value the
        // caller submitted (the walk stores it elided) nor state the list a failed element
        // belongs to; `StatedPerOperation` answers a modelled operation's refusals before
        // this walk is reached, with both of those in hand. A refusal that gets here anyway
        // is still stated by this service, through the SAME module, so the wording cannot
        // differ between the two paths — it just has only the violations to state from.
        //
        // An authentication refusal (HTTP 403) is not an input-constraint failure and keeps
        // the framework's wording.
        match refusal {
            Refusal::Invalid(violations) => {
                validation::refusal(violations, &std::collections::HashMap::new)
            }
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

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained operation list [`management_events::audited_table`] holds is the
    //! WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-codeguruprofiler-codeguruprofiler.json"
    );

    /// RULE applied to the whole surface: every operation the model declares is served from
    /// the table this service's definition routes from, under the same key the generated
    /// routing table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to the audited table fails here instead of silently
    /// answering no request at all — and a key spelled differently from the generated
    /// table's fails here instead of silently never being resolved.
    #[test]
    fn every_modelled_operation_is_served_with_this_services_refusal_wording() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert_eq!(
            operations.len(),
            23,
            "case the model's surface: expected this service's 23 operations, got \
             {operations:?}"
        );

        let engine = Arc::new(engine::InMemoryEngine::new());
        let service = EmulatedService::new(Arc::clone(&engine));
        // The GENERATED table, built beside the service: the keys the protocol resolves are
        // its, so a row the audited table files under another spelling would never be
        // reached by a request.
        let generated = crate::ServiceDefinition::new(Arc::clone(&engine));
        for operation in operations {
            assert!(
                generated.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape \
                 name; this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: every modelled operation is served from the table this \
                 service routes from, each row behind StatedPerOperation; this one is \
                 missing, so it answers no request at all"
            );
        }
    }
}
