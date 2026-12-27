// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-cloudcontrol-cloudapiservice` service: how it claims requests and how it words the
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

//! ## This service's edited seam: how a broken constraint is stated
//!
//! Five parts of a constraint refusal are this service's rather than the framework's: a
//! `@pattern` is quoted as the expression the value has to satisfy, without the `^` / `$`
//! the model writes around it to make the match total; a constraint a LIST's ELEMENTS break
//! is stated at the list member, quoting the list the request sent; the requirement an
//! expression this model writes a `.` in states is applied as the class it is, because the
//! engines behind the boundary read that `.` as reaching a line terminator
//! ([`applied_patterns`]); a member's clauses state the expression ahead of the bounds on
//! its length, each quoting the value the request carried however long it is; and the member
//! carrying the ROLE a resource operation is carried out under is stated a clause only for a
//! value that READS as an ARN — one that reads as none names no identity to state a form
//! clause about and is resolved by the role-authorization step the handler takes it to
//! ([`crate::state::failed_authorization`]). The wording of
//! all five is [`element_refusals`], over the tree's shared renderer, so it lives in one
//! place; all but the first need the REQUEST, which `override_refusal` is never handed, so the
//! operations whose input declares such a list, such a member or a member whose value can
//! outrun the framework's own echo ceiling are served through [`StatedPerOperation`].

mod applied_patterns;
mod element_refusals;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

/// One modelled operation, served so that a request refused before its handler runs is
/// stated the way this service states it — with the list a failed element belongs to in
/// hand, and with the requirement a member's own expression states applied, both of which
/// only the request carries.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery ([`element_refusals::stated_from_request`]), so this cannot refuse a
/// request the framework's own walk would accept. The one request it ACCEPTS that the walk
/// would refuse is one whose every violation is about the role the request hands over, which
/// is served past that walk for the reason [`element_refusals::only_the_role_member`] states.
/// The cost is that a request for a wrapped operation is read twice, once here and once in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation.
struct StatedPerOperation<O> {
    operation: O,
}

impl<O> StatedPerOperation<O> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O> ErasedOperation for StatedPerOperation<O>
where
    O: Operation + ErasedOperation,
{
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
            let refused = element_refusals::stated_from_request::<O>(
                svc.definition().protocol(),
                req,
            );
            if let Some((violations, stated)) = refused {
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    Some(stated),
                    req,
                );
            }
            // A request the walk refuses for the ROLE it hands this service and nothing else is
            // served PAST that walk, so the value reaches the role-authorization step the
            // handler takes it to rather than being answered by a constraint report this
            // service states no clause of ([`element_refusals`]). Every other request runs the
            // operation's own sequence, that walk included.
            let past_the_walk =
                element_refusals::only_the_role_member::<O>(svc.definition().protocol(), req);
            if past_the_walk {
                if let Some(answered) = ::service_common::past_the_walk::served_past_the_walk::<O>(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    return answered;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`StatedPerOperation`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                Box::new(StatedPerOperation::new(
                    crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                )) as Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// The `com-amazonaws-cloudcontrol-cloudapiservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The operations whose refusals this service states from the REQUEST, each wrapped in
    /// [`StatedPerOperation`] and keyed by the routing key the protocol resolves — the key
    /// the generated table uses — and built from the SAME shared engine, so a wrapped
    /// operation reads and writes the one store.
    stated: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        let mut stated = OperationRoutingTable::new();
        // The operations whose input carries a member this service judges from the REQUEST:
        // `ListResourceRequests`, the ONE operation whose input declares a list of scalar
        // values (the two criteria `ResourceRequestStatusFilter` carries, so a constraint a
        // list's elements break can arise in no other operation this model declares), every
        // operation declaring a member whose expression writes a `.`
        // ([`applied_patterns`]) — an `Identifier`, a resource listing's `NextToken` or a
        // `RoleArn` — and every one declaring a member whose value can outrun the echo
        // ceiling the framework's own walk elides at, which is every member the model declares
        // a `@length` maximum above that ceiling on. The two that declare none of the three
        // (`CancelResourceRequest` and `GetResourceRequestStatus`, whose only text member is a
        // `RequestToken`, declared at most 128 characters) are served by the generated table
        // alone, so no request of theirs is read twice for a clause that cannot differ in it.
        // An operation this model grows such a member in is added here as well.
        wrap_operations!(
            stated,
            engine,
            create_resource::CreateResource,
            delete_resource::DeleteResource,
            get_resource::GetResource,
            list_resource_requests::ListResourceRequests,
            list_resources::ListResources,
            update_resource::UpdateResource,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            stated,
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

    fn override_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in [`StatedPerOperation`] so
        // a refused request is worded the way this service words it. Every other key, and a
        // key the model does not name, resolves to `None` here and is served by the
        // generated table exactly as before.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent required
        // member, or a value outside a declared bound) to let this service reword it — with
        // the violations ALONE, no request, so a clause stated at a list member has no list
        // to quote here. A wrapped operation's refusal is stated before this walk is
        // reached, with that list in hand; one that gets here anyway is stated by the SAME
        // module, so the wording cannot differ between the two paths.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        match refusal {
            Refusal::Invalid(violations) => {
                element_refusals::stated(violations, &HashMap::new())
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
