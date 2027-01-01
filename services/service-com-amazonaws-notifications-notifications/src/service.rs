// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-notifications-notifications` service: how it claims requests and how it words the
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
//!   before any handler ran. EDITED here: every constraint a PRESENT member broke is
//!   stated against the member and the requirement alone, without quoting the submitted
//!   value back; an enumerated type's value set is listed in the order this front door
//!   walks its table of the admissible values; a `@pattern` expression is quoted without
//!   the anchors the model wraps it in; a MAP member over its `@length` maximum is stated
//!   as the schema layer's property-count finding. See [`validation`].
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
//! ## How an answer that carries no content is framed
//!
//! This service's two tag mutations answer `204 No Content` (see `SUCCESS_STATUS` in
//! `src/ops/tag_resource.rs` and `src/ops/untag_resource.rs`). Both declare an output
//! STRUCTURE with no members rather than `smithy.api#Unit`
//! (`smithy_query(query="shape",shape="TagResourceResponse,UntagResourceResponse")`), and
//! the protocol's serializer renders such a structure as the empty JSON object `{}` — a
//! body on a response that has none, which RFC 9110 §15.3.5 gives a 204 no room for.
//!
//! [`Service::override_protocol`] below therefore serves a protocol that is the model's own
//! in every respect except one: a `204` this service answers carries no body, whatever the
//! serializer rendered for it, and states the length that body has — zero — so a client or
//! intermediary that frames a bodyless answer by its stated length rather than by the
//! status alone reads an explicitly empty message instead of one whose length it can only
//! learn from the connection closing. A response that carries content is left exactly as
//! the model's protocol renders it. It is done here, at the one place every response of
//! this service passes through, rather than per operation.
//!
//! That stated length is the last word only up to the transport: the HTTP/1.1 writer the
//! vendored listener is built on drops `content-length` from a `204` (RFC 9110 §8.6 forbids
//! it there), and that writer is a dependency of the vendored HTTP layer rather than
//! anything this crate decides — so a caller on the in-process front door (the
//! inter-service callback path and the SDK connector, which both serve `dispatch`'s
//! response unchanged) reads the stated length, while one on a socket reads the status and
//! the empty body alone. See `tests/all/no_content_framing.rs`, which pins both.

use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};

/// Whether IAM lets a request to this service perform the action it asks for — the
/// decision every operation of this service is served behind. See [`Gated`].
pub mod authorization;

/// Whether a request's path addresses a resource of this service at all — the stage of the
/// front door ahead of everything else, for the one route whose recorded answer it is. See
/// [`addressed_route`].
mod addressed_route;

/// How this service words a request the framework refused before any handler ran — the
/// one place its `ValidationException` sentences are chosen. See [`Service::override_refusal`].
mod validation;

/// The status whose answer carries NO content, whatever a renderer wrote for it. See the
/// module docs.
const NO_CONTENT_STATUS: u16 = 204;

/// The header an answer states the length of its body in.
const CONTENT_LENGTH: &str = "content-length";

/// The length an answer with no body states: it has no bytes.
const EMPTY_BODY_LENGTH: &str = "0";

/// How an answer that carries no content is framed: with no body at all, and with the
/// length of that nothing stated. See the module docs.
///
/// A response that carries content is untouched: it keeps the body the protocol rendered
/// and the framing that body already has, and a length a renderer already stated is left
/// alone so the one writer of it is whoever wrote it first. The insert is FALLIBLE: a
/// header value the HTTP layer cannot represent is dropped rather than turned into a
/// transport failure.
fn frame_empty_body(response: &mut WireResponse) {
    if response.status().as_u16() == NO_CONTENT_STATUS {
        // The empty JSON object the serializer renders for an output structure with no
        // members goes no further: this status has no content to carry it.
        *response.body_mut() = aws_smithy_types::body::SdkBody::empty();
        if response.headers().get(CONTENT_LENGTH).is_none() {
            let _ = response
                .headers_mut()
                .try_insert(CONTENT_LENGTH, EMPTY_BODY_LENGTH);
        }
    }
}

/// The `com-amazonaws-notifications-notifications` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// One [`Gated`] per modelled operation, keyed by the routing key the model names that
    /// operation by: the authorization decision AWS takes in front of a handler.
    gated: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            gated: gated_table::<::engine::InMemoryEngine>(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// The protocol this service answers modelled requests in: the model's own, with the one
/// framing correction the module docs state.
///
/// Implemented on the service itself because the model-derived protocol it delegates to is
/// owned by the generated entry and reached by reference (`self.entry.protocol()`), and
/// [`Service::override_protocol`] hands back a borrow of `&self` — so there is one protocol
/// instance, the generated one, and no second routing table to drift from the model.
impl<Eng: Send + Sync + 'static> ServerProtocol for EmulatedService<Eng> {
    type Request = WireRequest;
    type Response = WireResponse;

    fn protocol_id(&self) -> &aws_smithy_schema::ShapeId {
        self.entry.protocol().protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a WireRequest) -> Result<&'a str, ProtocolError> {
        self.entry.protocol().routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a WireRequest,
        input_schema: &Schema,
    ) -> Result<Box<dyn aws_smithy_schema::serde::ShapeDeserializer + 'a>, ProtocolError> {
        self.entry
            .protocol()
            .deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn aws_smithy_schema::serde::SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<WireResponse, ProtocolError> {
        let mut response = self.entry.protocol().serialize_output(
            output,
            output_schema,
            operation_name,
            success_status,
        )?;
        // The status and every other header are the protocol's: only an answer that
        // carries no content is emptied of the body rendered for it and framed.
        frame_empty_body(&mut response);
        Ok(response)
    }

    fn serialize_error(
        &self,
        error: &dyn aws_smithy_schema::serde::SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<WireResponse, ProtocolError> {
        let mut response = self
            .entry
            .protocol()
            .serialize_error(error, error_schema, error_code, http_status)?;
        // Every modelled failure of this service carries a JSON error envelope at a 4xx or
        // 5xx, so nothing here is emptied or reframed; the same call is made on both paths
        // rather than leaving one of them to answer differently.
        frame_empty_body(&mut response);
        Ok(response)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn aws_smithy_schema::serde::SerializableStruct,
        event_schema: &Schema,
    ) -> Result<WireResponse, ProtocolError> {
        self.entry.protocol().serialize_event_stream_message(
            event_type,
            is_exception,
            event,
            event_schema,
        )
    }
}

/// `ServerProtocol` requires `Debug`; the generated entry is not `Debug`, so this names the
/// protocol being served rather than the service's internals.
impl<Eng: Send + Sync + 'static> std::fmt::Debug for EmulatedService<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmulatedService")
            .field("protocol", &self.entry.protocol().protocol_id())
            .finish()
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
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every request this service serves is served behind the decision AWS takes in
        // front of a handler: whether IAM lets the caller perform the action, taken before
        // the operation reads or writes anything (see [`Gated`] and the `authorization`
        // module). Keyed on the routing key the model names each operation by, so a request
        // that names no modelled operation resolves exactly as it did before.
        let key = self.entry.protocol().routing_key(req).ok()?;
        // One route is served behind a stage AHEAD of that gate: a managed notification
        // event read whose path label is no identifier of such an event addresses no
        // resource to authorize at all, and the front door answers it rather than the
        // operation (see [`addressed_route`]). The answer is the fleet's shared statement of
        // that verdict, and nothing behind the door — the gate, the validating walk, the
        // handler — is reached.
        if key == <ManagedEventRead<Eng> as Operation>::NAME
            && addressed_route::addresses_nothing::<ManagedEventRead<Eng>>(self, req)
        {
            return Some(&::service_common::front_door::UnauthorizedTarget);
        }
        self.gated.get(key).map(|gated| &**gated)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Every choice about that sentence lives in [`validation`]:
        // the clause states the member that failed and the requirement it broke and
        // nothing of the value submitted there, and an enumerated type's value set is
        // listed in the order this front door walks its table of them. An authentication
        // refusal keeps the framework's wording, which is not an input-constraint failure
        // at all. The code stays the modelled `ValidationException` (HTTP 400), which is
        // what the framework would have answered; only the wording changes.
        validation::refused(refusal)
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every response a modelled operation of this service produces is serialized by
        // the protocol returned here. See the module docs: it is the model's own protocol,
        // with one correction — an answer that carries no content carries no body and
        // states `content-length: 0`, instead of an empty JSON object with no framing
        // header at all.
        Some(self)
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

/// One modelled operation, served behind the authorization decision AWS takes in front of a
/// handler.
///
/// AWS answers a request whose identity-based policies do not allow the action with
/// `AccessDeniedException` and performs nothing: no store of the service is read, no
/// resource is minted, and the caller is told nothing about the resource it named — not
/// even whether it exists. That is a property of the REQUEST (the credential it presented
/// and the ARN it addressed) rather than of any one operation's own error set, which is why
/// it is decided here, once, in front of every operation, instead of at the top of each of
/// this service's forty handlers.
///
/// A permitted request is delegated to the generated operation unchanged, so the
/// deserialize -> validate -> handle -> serialize sequence, every modelled constraint and
/// every modelled error stay exactly where the framework puts them.
struct Gated<Op, Eng> {
    /// The operation this one stands in front of, constructed from the same shared engine
    /// the generated routing table constructs its own copy from.
    operation: Op,
    /// The shared engine, which is where the IAM and STS stores the decision is read from
    /// live.
    engine: Arc<Eng>,
}

impl<Op: Operation + ErasedOperation, Eng: Send + Sync + 'static> ErasedOperation
    for Gated<Op, Eng>
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r WireRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, WireResponse> {
        Box::pin(async move {
            // The resource is the one the REQUEST addresses, read off the request line, the
            // query and the document — never one resolved from a stored record, so a
            // refused call cannot tell an unauthorized caller whether that resource exists.
            if let Some(refused) = refusal_for(&*self.engine, ctx, Op::NAME, req) {
                return refused;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed (or not) as the
        // MODEL says for the operation it names, so authentication is decided by the
        // modelled operation this wrapper stands in front of.
        self.operation.auth_schemes()
    }
}

/// The answer to a request IAM does not let the caller make, or `None` for one it permits.
///
/// Generic over the ENGINE alone and not over the operation — the operation travels as its
/// own name — so the gate is compiled once rather than once per operation: forty copies of
/// the decision would be forty copies of the same code in every binary this crate is linked
/// into. [`Gated::run`] keeps only the call and the delegation.
fn refusal_for<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    req: &WireRequest,
) -> Option<WireResponse> {
    let addressed = authorization::addressed(req);
    authorization::authorize(engine, ctx, operation, addressed.as_deref())
        .err()
        .map(|denial| authorization::refusal_response(&denial))
}

/// One [`Gated`] per modelled operation of this service, keyed by the routing key the model
/// names that operation by.
///
/// Every operation is listed, because IAM takes the decision for every one of them:
/// authorization is a property of the request rather than of the operation's own error set,
/// so no operation is left unjudged.
fn gated_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut wrappers: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    macro_rules! gate {
        ($($operation:ty),* $(,)?) => {
            $(
                wrappers.insert(
                    <$operation as Operation>::NAME,
                    Box::new(Gated {
                        operation: <$operation>::new(Arc::clone(engine)),
                        engine: Arc::clone(engine),
                    }) as Box<dyn ErasedOperation>,
                );
            )*
        };
    }
    gate!(
        crate::ops::associate_channel::AssociateChannel<Eng>,
        crate::ops::associate_managed_notification_account_contact::AssociateManagedNotificationAccountContact<Eng>,
        crate::ops::associate_managed_notification_additional_channel::AssociateManagedNotificationAdditionalChannel<Eng>,
        crate::ops::associate_organizational_unit::AssociateOrganizationalUnit<Eng>,
        crate::ops::create_event_rule::CreateEventRule<Eng>,
        crate::ops::create_notification_configuration::CreateNotificationConfiguration<Eng>,
        crate::ops::delete_event_rule::DeleteEventRule<Eng>,
        crate::ops::delete_notification_configuration::DeleteNotificationConfiguration<Eng>,
        crate::ops::deregister_notification_hub::DeregisterNotificationHub<Eng>,
        crate::ops::disable_notifications_access_for_organization::DisableNotificationsAccessForOrganization<Eng>,
        crate::ops::disassociate_channel::DisassociateChannel<Eng>,
        crate::ops::disassociate_managed_notification_account_contact::DisassociateManagedNotificationAccountContact<Eng>,
        crate::ops::disassociate_managed_notification_additional_channel::DisassociateManagedNotificationAdditionalChannel<Eng>,
        crate::ops::disassociate_organizational_unit::DisassociateOrganizationalUnit<Eng>,
        crate::ops::enable_notifications_access_for_organization::EnableNotificationsAccessForOrganization<Eng>,
        crate::ops::get_event_rule::GetEventRule<Eng>,
        crate::ops::get_managed_notification_child_event::GetManagedNotificationChildEvent<Eng>,
        crate::ops::get_managed_notification_configuration::GetManagedNotificationConfiguration<Eng>,
        crate::ops::get_managed_notification_event::GetManagedNotificationEvent<Eng>,
        crate::ops::get_notification_configuration::GetNotificationConfiguration<Eng>,
        crate::ops::get_notification_event::GetNotificationEvent<Eng>,
        crate::ops::get_notifications_access_for_organization::GetNotificationsAccessForOrganization<Eng>,
        crate::ops::list_channels::ListChannels<Eng>,
        crate::ops::list_event_rules::ListEventRules<Eng>,
        crate::ops::list_managed_notification_channel_associations::ListManagedNotificationChannelAssociations<Eng>,
        crate::ops::list_managed_notification_child_events::ListManagedNotificationChildEvents<Eng>,
        crate::ops::list_managed_notification_configurations::ListManagedNotificationConfigurations<Eng>,
        crate::ops::list_managed_notification_events::ListManagedNotificationEvents<Eng>,
        crate::ops::list_member_accounts::ListMemberAccounts<Eng>,
        crate::ops::list_notification_configurations::ListNotificationConfigurations<Eng>,
        crate::ops::list_notification_events::ListNotificationEvents<Eng>,
        crate::ops::list_notification_hubs::ListNotificationHubs<Eng>,
        crate::ops::list_organizational_units::ListOrganizationalUnits<Eng>,
        crate::ops::list_tags_for_resource::ListTagsForResource<Eng>,
        crate::ops::register_notification_hub::RegisterNotificationHub<Eng>,
        crate::ops::tag_resource::TagResource<Eng>,
        crate::ops::untag_resource::UntagResource<Eng>,
        crate::ops::update_event_rule::UpdateEventRule<Eng>,
        crate::ops::update_managed_notification_channel_association::UpdateManagedNotificationChannelAssociation<Eng>,
        crate::ops::update_notification_configuration::UpdateNotificationConfiguration<Eng>,
    );
    wrappers
}

/// The one route of this service served behind the front-door stage ahead of the
/// authorization gate: the read of ONE managed notification event, whose path label is the
/// whole identity of the event being read. See [`addressed_route`] and
/// [`Service::override_operation`].
type ManagedEventRead<Eng> =
    crate::ops::get_managed_notification_event::GetManagedNotificationEvent<Eng>;
