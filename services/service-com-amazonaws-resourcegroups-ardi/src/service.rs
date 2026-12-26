// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-resourcegroups-ardi` service: how it claims requests and how it words the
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
//!   but named no modeled operation. This service answers it itself: such a
//!   request names no action for the layer ahead of the service to authorize, so
//!   it is refused as an authorization failure rather than as an operation this
//!   emulator has yet to write (see that method, and `unauthorizable_request`).
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use aws_smithy_schema_server::{Violation, ViolationKind};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

mod error_message_member;
mod stated_error_bodies;
mod tag_map_clauses;
mod whole_value_patterns;

/// The `com-amazonaws-resourcegroups-ardi` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped so that the
    /// error bodies it answers with are the ones this service answers with
    /// ([`stated_error_bodies`]). Keyed by the routing key the protocol resolves — the key
    /// the generated table uses — and built from the SAME shared engine, so a wrapped
    /// operation reads and writes the one store.
    stated_error_bodies: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            stated_error_bodies: stated_error_bodies::stated_error_bodies(&engine),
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
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped so that every error body
        // reports its text in the member this model declares
        // ([`error_message_member`]). A key the model does not name resolves to `None`
        // here exactly as it does in the generated table, so the router's routing-error
        // path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated_error_bodies.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // Every constraint refusal of this service is worded in ONE place
        // ([`constraint_refusal`]), whichever layer found the violations: this seam, for the
        // ones the framework's own boundary walk reports, and
        // [`whole_value_patterns`], for a request whose values break an expression that walk
        // declares and applies differently from this service.
        //
        // An authentication refusal keeps the framework's wording: the emulator, not
        // this service, decides how a caller is refused.
        match refusal {
            Refusal::Invalid(violations) => Some(constraint_refusal(violations)),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated routing
        // table resolved it. The framework's default for a `rest` service is a 501
        // `NotImplemented`, which reads as "this emulator has not written that
        // operation yet"; for THIS endpoint that is the wrong claim, because the
        // request named no operation of the model AT ALL — a method on a path the
        // model binds to another method, or a path the model binds to nothing.
        //
        // Resource Groups authorizes a request before it dispatches it, and the action
        // it authorizes is derived from the request's method and URI: a request those
        // cannot place on one of the model's operations carries no action to authorize,
        // so the layer ahead of the service refuses it as that authorization failure
        // ([`unauthorizable_request`]) rather than reporting on what this emulator
        // implements. It is the SAME answer for every such request, whatever method and
        // path it carried, which is why nothing of `req` is read.
        //
        // This says nothing about an operation nobody has written: a request that DOES
        // name one is routed to it and answered by its handler.
        let _ = req;
        Some(unauthorizable_request())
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

/// How this service words a request that violates the model's own rules — an absent
/// required member, or a value outside a declared length, pattern or range.
///
/// The CODE is `BadRequestException`: "The request includes one or more parameters that
/// violate validation rules." (the model's own documentation of that error). The framework's
/// default code here is `ValidationException`, which this service never returns, so the code
/// is replaced.
///
/// The MESSAGE is the shared AWS wording of the constraint envelope — the framework's own
/// envelope, member paths and requirements, with the renderings AWS differs from the
/// framework in:
///
/// * a `@pattern` requirement is quoted as the expression the SERVICE publishes for the
///   member's shape ([`as_this_service_names_it`] for the two ARN segments it validates wider
///   than its published model spells them, [`as_this_service_publishes_it`] for the anchors):
///   the model's own text for the expressions this service publishes as declared, and
///   otherwise the text inside the whole-value pair the model wraps it in, with a top-level
///   alternation left grouped so the quoted expression still describes the whole value this
///   service matches against it;
/// * NO clause quotes the value the request carried ([`states_no_value`]);
/// * a constraint one of a tag MAP's VALUES broke is stated once at the map member over that
///   value shape's whole declared set ([`tag_map_clauses`]);
/// * the clauses about ONE member state its EXPRESSION requirement before the bounds on it —
///   the order this service's refusals state two clauses about one value in — with the
///   members themselves left where the walk that found them reported them
///   (`service_common::validation_message::in_pattern_first_order`), where the framework's
///   own walk emits a bound it checks first.
///
/// Nothing about the envelope, the paths or the other requirements is spelled here, so this
/// service cannot drift from the others stating the same sentence. It is the ONE wording of
/// a constraint refusal of this service, called from the service seam above for the
/// violations the framework's boundary walk reports and from [`whole_value_patterns`] for a
/// request that breaks an expression that walk applies differently — so a clause about one
/// member reads the same whichever layer found it, and a request breaking both classes is
/// one counted refusal.
///
/// It takes the violations rather than the refusal, so every caller has to have one of
/// those in hand: a refusal that is not a constraint refusal has no wording here at all, and
/// a layer that collected violations cannot end up with no refusal to answer with.
fn constraint_refusal(violations: &[Violation]) -> Refused {
    let stated = Refusal::Invalid(
        ::service_common::validation_message::in_pattern_first_order(violations)
            .into_iter()
            .map(as_this_service_names_it)
            .collect(),
    );
    Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message:
            ::service_common::validation_message::aws_validation_refusal_over_collections_withholding_violations(
                &stated,
                as_this_service_publishes_it,
                states_no_value,
                tag_map_clauses::tag_map_value_clause,
            )
            .map(|stated| stated.message)
            .unwrap_or_else(|| BAD_REQUEST_MESSAGE.to_string()),
    }
}

/// The MODELLED error this service answers a request that violates its input shape with:
/// `BadRequestException`, documented as "The request includes one or more parameters that
/// violate validation rules." — exactly this refusal class, and the code every operation of
/// this service declares for it.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// What this service says when the refusal carries no violation to state at all — the
/// modelled shape's own sentence, since there is no member to name.
const BAD_REQUEST_MESSAGE: &str =
    "The request includes one or more parameters that violate validation rules.";

/// Whether the clause for `violation` states no value: ALWAYS, for every constraint class
/// and every member.
///
/// This service's refusals report what a value had to satisfy and never the value that
/// missed it: a clause opens `Value at '<member>' …` whichever requirement it is about — the
/// expression a value had to match, the bound a number or a length had to respect, or the
/// presence a member the request did not carry had to have — where the framework's own
/// rendering splices the submitted value in after `Value ` (and the `null` token in its place
/// for an absent member).
///
/// It is asked about the VIOLATION rather than about a member path because withholding is a
/// property of this service's whole constraint envelope rather than of one member or one
/// class; the question is kept because that is the shape of the shared wording's seam
/// (`service_common::validation_message::aws_validation_refusal_over_collections_withholding_violations`),
/// which a service whose recordings quote no value anywhere answers `true` for every
/// violation.
fn states_no_value(_: &Violation) -> bool {
    true
}

/// The error code a request this endpoint cannot place on one of its operations is refused
/// with: the authorization layer in front of this service derives the action to authorize
/// from the request's method and URI, so a request it cannot place names no action and what
/// it answers is an authorization failure. That layer's own class — not one this model
/// declares, because the refusal is made before the request reaches the service at all — is
/// what a client reads out of `x-amzn-errortype`.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The whole sentence that refusal carries: fixed text, naming neither the method, the URI
/// nor any operation, because the layer got far enough to look for an action and no further.
const UNAUTHORIZABLE_REQUEST: &str = "Unable to determine service/operation name to be authorized";

/// The status it carries: the request was not authorized, so it is not a report that this
/// emulator has yet to implement something.
const UNAUTHORIZABLE_REQUEST_STATUS: u16 = 403;

/// The media type that refusal's body carries: this service speaks `restJson1`, and the
/// refusal is made ahead of any operation, so it is written here rather than through a
/// modelled error shape.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The refusal of a request that reached this service's endpoint but names no operation of
/// its model: HTTP 403 with the authorization layer's own class and fixed sentence.
///
/// The body carries the one `Message` member and nothing else: the text goes where every
/// other failure of this service carries it ([`error_message_member`]), and the SHAPE is the
/// authorization layer's rather than one this model declares, so there is no modelled
/// discriminator to name — `restJson1` resolves the class from the `x-amzn-errortype` header.
/// The sentence is a constant, so nothing of the request is echoed back into it.
fn unauthorizable_request() -> RtResponse {
    let mut document = ::serde_json::Map::new();
    document.insert(
        error_message_member::MODELLED_MESSAGE_MEMBER.to_string(),
        UNAUTHORIZABLE_REQUEST.into(),
    );
    let body = ::serde_json::Value::Object(document).to_string();
    let mut response = RtResponse::new(
        StatusCode::try_from(UNAUTHORIZABLE_REQUEST_STATUS)
            .expect("the status is a constant of this module"),
        SdkBody::from(body),
    );
    response.headers_mut().insert("content-type", JSON_MEDIA_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_EXCEPTION);
    response
}

/// The ARN segments this service's own validator writes WIDER than its published model
/// does, as (what the model declares, what the service names) pairs.
///
/// A Resource Groups ARN admits the service's non-production stages in its service segment
/// and a region prefix of up to four letters, neither of which the published model spells:
/// the model writes `resource-groups` and `[a-z]{2}` where the service validates
/// `resource-groups(-(test|beta|gamma))?` and `[a-z]{2,4}`. A refusal therefore quotes
/// those segments as the service names them.
///
/// A segment is a property of the EXPRESSION rather than of one shape, one member or one
/// request, so the rule holds for every ARN pattern of this model — `TagSyncTaskArn`,
/// `GroupArn`, `GroupArnV2`, `GroupStringV2`, `ApplicationArn` — and for every operation
/// that takes a member reaching one. The CHECK is unaffected: it is still the model's
/// pattern as written, so only the quoting changes.
const NAMED_BY_THE_SERVICE: [(&str, &str); 2] = [
    (":resource-groups:", ":resource-groups(-(test|beta|gamma))?:"),
    (r"[a-z]{2}(-[a-z]+)+-\d{1}", r"[a-z]{2,4}(-[a-z]+)+-\d{1}"),
];

/// The `@pattern`s of this model this service publishes EXACTLY as the model declares them,
/// anchors included.
///
/// A clause quotes the expression the service publishes for the member's SHAPE, and this one
/// API publishes both forms: the group-identifier and ARN expressions are published as the
/// text inside the whole-value `^`…`$` pair the model wraps them in (the recorded refusals of
/// `group` and `taskArn` quote them that way), while the character-class expression its
/// tag-style members share is published as the model writes it. Which of the two a shape
/// takes cannot be read off the text — both are spelled `^…$` in the model — so it is
/// reference data about the shape, keyed by the EXPRESSION.
///
/// Keyed by the expression, the row holds for every member targeting a shape that declares
/// it: `Owner`, `DisplayName`, `TagKey` and `TagValue`
/// (`smithy_query(query="shape",shape="Owner,DisplayName,TagKey,TagValue")`), on whatever
/// operation carries them — `CreateGroup`, `UpdateGroup`, `StartTagSyncTask`, `Tag` and
/// `Untag`. It is also the text the bracketed set stated about a tag VALUE already quotes
/// ([`tag_map_clauses`]), so one expression reads the same whichever clause states it.
const PUBLISHED_AS_DECLARED: [&str; 1] = [r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$"];

/// The expression a `@pattern` clause of this service quotes for the model text `regex`: the
/// model's own text for an expression this service publishes as declared
/// ([`PUBLISHED_AS_DECLARED`]), and the text inside the model's whole-value pair for every
/// other, with a top-level alternation left grouped.
///
/// Neither the drop nor the list lookup is written here: both are
/// `service_common::validation`'s one statement of them, so this service cannot word the
/// anchors of a requirement differently from any other service stating the same rule. The
/// CHECK is unaffected — a value is always held to the model's pattern as written.
fn as_this_service_publishes_it(regex: &str) -> String {
    ::service_common::validation::unanchored_grouping_alternation_unless_published_as_declared(
        regex,
        &PUBLISHED_AS_DECLARED,
    )
}

/// `violation` as this service states it: a `@pattern` requirement carrying the expression
/// the SERVICE validates against ([`NAMED_BY_THE_SERVICE`]), and every other violation
/// untouched.
///
/// Only the expression moves. The member path, the value half, the requirement's wording,
/// the anchor rendering and the envelope all stay with the one place that writes them, so
/// this service cannot word a requirement differently from any other.
fn as_this_service_names_it(violation: &Violation) -> Violation {
    let ViolationKind::Pattern(declared) = &violation.kind else {
        return violation.clone();
    };
    let mut stated = declared.clone();
    for (model_names, service_names) in NAMED_BY_THE_SERVICE {
        stated = stated.replace(model_names, service_names);
    }
    Violation {
        kind: ViolationKind::Pattern(stated),
        ..violation.clone()
    }
}
