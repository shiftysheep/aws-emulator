// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-oam-oamservice` service: how it claims requests and how it words the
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
//!   correctly. Every modelled operation of this service is served behind its FRONT DOOR
//!   ([`service_common::front_door::FrontDoorTable`]), which words a refused request BODY
//!   as the schema layer's own findings ([`schema_findings`]): a finding quotes the value
//!   the caller submitted, which the framework's own refusal channel cannot, because it
//!   elides a long echo before any wording sees it.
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

mod schema_findings;

use service_common::front_door::{FrontDoorTable, BAD_REQUEST_EXCEPTION};
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

/// Serve one `crate::ops::<module>::<Operation>` per line behind this service's front door,
/// keyed by its own modelled name — the routing key the protocol resolves and the generated
/// table is keyed by
/// ([`FrontDoorTable::serve`](service_common::front_door::FrontDoorTable::serve)).
///
/// Every operation of the service is listed, because the rule the door applies is the
/// service's own and not one operation's;
/// `every_modelled_operation_is_served_behind_the_front_door` holds this list to the model's
/// own operation set.
macro_rules! serve_behind_the_front_door {
    ($door:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $door.serve(crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)));
        )+
    };
}

/// The validation paths bound ONLY by the three tagging operations, whose modelled
/// client-input error is `ValidationException` rather than the two parameter errors
/// every other operation in this service declares.
///
/// `ResourceArn` is an `@httpLabel` on all three and `TagKeys` an `@httpQuery` on
/// `UntagResource`; no other operation binds either
/// (`smithy_query(query="digest")`). The paths are lowerCamel because that is the
/// casing the validation envelope uses.
///
/// `Tags` is deliberately NOT here: `TagResource` binds it, but so do `CreateSink`
/// and `CreateLink`, where the parameter errors ARE the modelled ones — and a
/// [`Refusal`] carries no operation id, so a violation on `tags` alone cannot be
/// attributed to one of them. Such a refusal therefore keeps the parameter wording,
/// which is right for the two creates and is the one case where a tagging operation
/// is worded with a code it does not declare. Narrowing it further needs an
/// operation-aware refusal seam in the framework, which this service cannot add. An
/// ABSENT `Tags` needs no attribution at all: `Tags` is a BODY property on all three,
/// and the front end answers one code and one finding for a body missing a required
/// property whichever operation it was sent to.
const TAGGING_ONLY_MEMBERS: &[&str] = &["resourceArn", "tagKeys"];

/// The body validator's finding for one violation, or `None` when the violation is not
/// a `@pattern` one.
///
/// The finding states the rule the value had to satisfy — the member's own regular
/// expression, which that layer evaluates as an ECMA-262 one — and the value that did not
/// satisfy it. Both come from this request: the pattern from the model member the value was
/// sent for, the string from the request itself (bounded by the framework, which elides a
/// long echoed value before it reaches here).
///
/// The SENTENCE is the workspace's one home for it, so this service cannot word the finding
/// differently from another handed the same violation. Only a value the request carries
/// OUTSIDE its body reaches here now: a body one is worded by the front door, which quotes
/// the value the caller submitted rather than the framework's elided echo
/// ([`schema_findings`]).
fn ecma_262_clause(violation: &Violation) -> Option<String> {
    let ViolationKind::Pattern(pattern) = &violation.kind else {
        return None;
    };
    let shown = violation.value.as_deref().unwrap_or_default();
    Some(::service_common::validation_message::pattern_mismatch(
        pattern, shown,
    ))
}

/// The `com-amazonaws-oam-oamservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each served behind this
    /// service's front door and built from the SAME shared engine, so a door and the operation
    /// behind it read and write the one store. Keyed by the routing key the protocol resolves,
    /// and held on the service because [`Service::override_operation`] hands back a borrow of
    /// `self`.
    front_door: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut front_door = FrontDoorTable::worded(schema_findings::body_findings);
        serve_behind_the_front_door!(
            front_door,
            engine,
            create_link::CreateLink,
            create_sink::CreateSink,
            delete_link::DeleteLink,
            delete_sink::DeleteSink,
            get_link::GetLink,
            get_sink::GetSink,
            get_sink_policy::GetSinkPolicy,
            list_attached_links::ListAttachedLinks,
            list_links::ListLinks,
            list_sinks::ListSinks,
            list_tags_for_resource::ListTagsForResource,
            put_sink_policy::PutSinkPolicy,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_link::UpdateLink,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            front_door: front_door.finish(),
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
        // Every modelled operation is served behind this service's front door, which refuses
        // a value its request carries in the BODY in the words of the layer that found it
        // ([`schema_findings`]) and hands every other request to the very operation the
        // generated table names. A request this table cannot serve is declined, so the router
        // answers it as the unroutable request it is.
        let operation = self.definition().protocol().routing_key(req).ok()?;
        self.front_door.get(operation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // Two layers answer a refused request, and they do not answer alike.
        //
        // The REST front end validates the request BODY against the model's
        // constraint traits, and every rule of that schema is refused there, before the
        // service sees the request at all: HTTP 400 `BadRequestException` (a code no
        // operation of this service declares, because the front end is not the service),
        // with that layer's own findings. A request whose BODY it refuses is answered by
        // this service's front door ([`schema_findings`]) and never reaches here; what
        // this seam words is the rest — a value the request carries OUTSIDE its body, and
        // a body finding the door declined to state.
        //
        // Everything else is the SERVICE's own wording, and OAM models its own two
        // client-input errors for it: a value outside a declared bound or uniqueness
        // rule is `InvalidParameterException` ("A parameter is specified incorrectly").
        // That is HTTP 400, which is the status this refusal already carries, so only
        // the code and the message change. A value outside a declared `@pattern` or
        // enum, and a required property the body does not carry at all, belong to the
        // front end above instead: all three are rules of the body itself.
        //
        // The three tagging operations are the exception: `ListTagsForResource`,
        // `TagResource` and `UntagResource` model `ValidationException` and neither of
        // the codes above, and they are the only operations that bind
        // `ResourceArn` and `TagKeys` — which are an `@httpLabel` and an `@httpQuery`,
        // so they are not part of a request BODY and the body validator above never
        // judges them. The tagging path has its own refusal for a `ResourceArn` whose
        // SYNTAX is not one of this service's ARNs (`BadRequestException` with the one
        // sentence it states for that, which echoes nothing); a violation on any other
        // of those members keeps the `ValidationException` the default already names.
        let violations = match refusal {
            Refusal::Invalid(violations) => violations,
            // An authentication refusal is the framework's 403 to word, not ours.
            _ => return None,
        };
        if violations.is_empty() {
            return None;
        }
        // A `ResourceArn` the modelled ARN pattern does not admit is the TAGGING front
        // end's own refusal, and it is about the ARN's syntax rather than about the
        // value: that layer judges the ARN before the service sees the request, with
        // its own code and its own fixed sentence.
        if violations.iter().any(|violation| {
            violation.path.split('.').next() == Some("resourceArn")
                && matches!(violation.kind, ViolationKind::Pattern(_))
        }) {
            return Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: crate::state::INVALID_TAGGING_ARN_MESSAGE.to_string(),
            });
        }
        if violations.iter().any(|violation| {
            // `Violation::path` is DOTTED (`tagKeys.1.member` for a list element),
            // so the member is the path's first segment, not the whole path.
            let member = violation.path.split('.').next().unwrap_or_default();
            TAGGING_ONLY_MEMBERS.contains(&member)
        }) {
            return None;
        }
        // A required property the body does not carry is that same front end's
        // refusal, and for the same reason: it is a rule of the body's SCHEMA rather
        // than a bound the service checks. Absence is found while READING the request,
        // before any value is judged, so this is asked before every other clause: the
        // body never reaches the layers that would report the rest.
        if let Some(refused) = crate::state::missing_properties_violation_rejection(violations) {
            return Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: refused.message,
            });
        }
        // A value the model's own regular expression does not admit is the front end's
        // refusal, whichever member and whichever operation carried it.
        let pattern_clauses: Vec<String> = violations
            .iter()
            .filter_map(ecma_262_clause)
            .collect();
        if !pattern_clauses.is_empty() {
            return Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: crate::state::invalid_request_body_message(&pattern_clauses),
            });
        }
        // So is an element outside a modelled enum — membership of an enum is a rule of
        // the request body, not a bound the service checks — but only when that is the
        // whole of what the body got wrong: a body that also breaks a rule the SERVICE
        // reports (a list's own length, its uniqueness) keeps that refusal, so one input
        // can never earn two codes depending on which clause is noticed first.
        if violations.iter().all(|violation| {
            matches!(violation.kind, ViolationKind::EnumValue(_))
        }) {
            if let Some(refused) = crate::state::unmodelled_enum_rejection(violations) {
                return Some(Refused {
                    code: BAD_REQUEST_EXCEPTION.to_string(),
                    message: refused.message,
                });
            }
        }
        // One absent member makes the whole request a missing-parameter refusal; the
        // caller has to supply it before any other complaint matters. This is NOT the
        // live path for an absent BODY property — the front end above answers every one
        // it can name a property for — so only a violation whose path names no property
        // at all (an empty path) is worded here.
        let code = if violations
            .iter()
            .any(|violation| violation.kind == ViolationKind::MissingRequiredMember)
        {
            "MissingRequiredParameterException"
        } else {
            "InvalidParameterException"
        };
        let message = violations
            .iter()
            .map(Violation::message)
            .collect::<Vec<String>>()
            .join("; ");
        Some(Refused {
            code: code.to_string(),
            message,
        })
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
    //! That the SURFACE this service's front door stands in front of is the model's own.

    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-oam-oamservice.json";

    /// How many operations this service's model declares.
    ///
    /// Stated so the test below is a statement of this service's surface: a model that grows
    /// or shrinks fails here rather than quietly leaving a new operation outside the door.
    const MODELLED_OPERATIONS: usize = 15;

    /// RULE applied to the whole surface: every operation the model declares is served behind
    /// this service's front door, under the same key the generated routing table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand-written list, so an
    /// operation added to the model and not to `serve_behind_the_front_door!` fails here
    /// instead of silently answering a body refusal in the framework's wording — and a key
    /// spelled differently from the generated table's fails here instead of silently never
    /// being reached by `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_behind_the_front_door() {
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
            MODELLED_OPERATIONS,
            "case the model's surface: expected this service's {MODELLED_OPERATIONS} \
             operations, got {}",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.front_door.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind the front door; \
                 this one is missing from serve_behind_the_front_door!, so a value its body \
                 carries outside a modelled constraint is refused in the framework's wording \
                 instead of this service's"
            );
        }
    }
}
