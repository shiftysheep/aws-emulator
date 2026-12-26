// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-macie2-macie2` service: how it claims requests and how it words the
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

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The ORDER this service lists an enumerated type's admissible values in when it
/// refuses a value outside that set, which is not the order the model declares
/// them in. Asked by [`Service::override_refusal`] below.
mod enum_value_sets;

/// This service's request-DESERIALIZATION layer: a body value whose JSON class
/// the modelled member it is bound to cannot be read from never becomes a value
/// at all, so it is refused in the protocol's own class — not as the modelled
/// `ValidationException` a value that WAS read and then broke a rule earns.
/// Asked by [`Service::override_operation`] below.
mod request_layer;

/// The in-process emulator every unit test of this crate drives, so no two of
/// them mount this service differently.
#[cfg(test)]
pub(crate) mod test_emulator;

/// How this service words a request the framework refused before any handler
/// ran, end to end.
#[cfg(test)]
mod tests;

/// What this service does with a value bound to the REQUEST LINE whose
/// documented form the model does not declare, end to end.
#[cfg(test)]
mod request_line_tests;

/// A route of this service whose operation declares a `@required`
/// `@httpQuery` parameter, and the input member that carries it.
///
/// The REST router tells the operations bound to one URI apart by the required
/// header and query parameters each model declares, so a request that leaves
/// one of these parameters out matches NO route at all — which is what brings
/// it to [`Service::override_routing_error`] below rather than to a handler.
struct RequiredQueryRoute {
    /// The method the route is bound to.
    method: &'static str,
    /// The route's URI as the model spells it, `{label}` segments included.
    uri: &'static str,
    /// The operation's generated input schema, which is where the parameter's
    /// WIRE name is read from rather than written out here, so the model stays
    /// the one source of it.
    input: &'static ::aws_smithy_schema::Schema,
    /// The member of that input the model marks `@required` and binds to the
    /// query string.
    member: &'static str,
}

/// Every route of this service whose operation requires a query parameter.
///
/// Read off the model — the operations whose input declares a member that is
/// both `required` and `httpQuery`-bound
/// (`smithy_query(query="operation",operation="<Op>",
/// model_path="services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json")`
/// for each, over the operation list `query="digest"` gives) — because the
/// router's own required-binding table is not reachable from here. Each of
/// these operations declares exactly ONE such member, so a refusal names one
/// parameter; none of these URIs carries a greedy (`{label+}`) segment, so a
/// route matches a path of exactly as many segments as its pattern.
static REQUIRED_QUERY_ROUTES: &[RequiredQueryRoute] = &[
    RequiredQueryRoute {
        method: "DELETE",
        uri: "/admin",
        input: crate::ops::types::DISABLE_ORGANIZATION_ADMIN_ACCOUNT_INPUT_SCHEMA,
        member: "adminAccountId",
    },
    RequiredQueryRoute {
        method: "GET",
        uri: "/resource-profiles",
        input: crate::ops::types::GET_RESOURCE_PROFILE_INPUT_SCHEMA,
        member: "resourceArn",
    },
    RequiredQueryRoute {
        method: "PATCH",
        uri: "/resource-profiles",
        input: crate::ops::types::UPDATE_RESOURCE_PROFILE_INPUT_SCHEMA,
        member: "resourceArn",
    },
    RequiredQueryRoute {
        method: "GET",
        uri: "/resource-profiles/artifacts",
        input: crate::ops::types::LIST_RESOURCE_PROFILE_ARTIFACTS_INPUT_SCHEMA,
        member: "resourceArn",
    },
    RequiredQueryRoute {
        method: "GET",
        uri: "/resource-profiles/detections",
        input: crate::ops::types::LIST_RESOURCE_PROFILE_DETECTIONS_INPUT_SCHEMA,
        member: "resourceArn",
    },
    RequiredQueryRoute {
        method: "PATCH",
        uri: "/resource-profiles/detections",
        input: crate::ops::types::UPDATE_RESOURCE_PROFILE_DETECTIONS_INPUT_SCHEMA,
        member: "resourceArn",
    },
    RequiredQueryRoute {
        method: "DELETE",
        uri: "/tags/{resourceArn}",
        input: crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
        member: "tagKeys",
    },
];

/// The WIRE name of `route`'s required query parameter, read off the generated
/// input schema, or `None` when that member binds no query parameter — which
/// would mean the model moved and this table is stale.
fn required_query_parameter(route: &RequiredQueryRoute) -> Option<&'static str> {
    for member in route.input.members() {
        if member.member_name() != Some(route.member) {
            continue;
        }
        return member.http_query().map(|query| query.value());
    }
    None
}

/// The segments of a path, as the router segments one: the leading and trailing
/// `/` are trimmed and the rest split on `/`, with an INTERIOR empty segment
/// kept — so a path the router matches to no route (`/tags//<arn>`, three
/// segments to it) is not read here as the two-segment tagging route either.
fn path_segments(path: &str) -> Vec<&str> {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed.split('/').collect()
}

/// Whether `segments` is a request path the route `uri` is bound to: one
/// segment per segment of the pattern, a literal matching itself and an
/// `@httpLabel` segment matching any one non-empty segment.
fn route_matches(uri: &str, segments: &[&str]) -> bool {
    let pattern = path_segments(uri);
    pattern.len() == segments.len()
        && pattern
            .iter()
            .zip(segments)
            .all(|(expected, actual)| match expected.strip_prefix('{') {
                Some(label) if label.ends_with('}') => !actual.is_empty(),
                _ => expected == actual,
            })
}

/// The required query parameter of the route `req` addresses that `req` leaves
/// out, as the violation the boundary validator would have raised for it and
/// the refusal this service words it with — or `None` when `req` addresses no
/// such route, or carries the parameter (in which case it failed to route for
/// some other reason and the framework's default stands).
///
/// A parameter counts as present when its NAME is on the query string, whatever
/// value it carries, which is precisely the test the router's own
/// required-binding check applies (`required_binding_score`,
/// `vendor/smithy-schema-server/src/rest_xml.rs`): it reads raw `key[=value]`
/// pairs and asks whether the name occurs. A parameter that IS present but
/// carries nothing usable is not this function's business — the route then
/// matches and the operation refuses the request itself.
fn absent_required_query_parameter(
    req: &aws_smithy_runtime_api::http::Request,
) -> Option<(Vec<Violation>, Refused)> {
    // Parsed with `http::Uri` rather than by hand, so an absolute-form URI, an
    // origin-form one, and the userinfo/port/fragment variants all yield the
    // same path and query the router reads. A URI that does not parse is no
    // route's.
    let uri: http::Uri = req.uri().parse().ok()?;
    let segments = path_segments(uri.path());
    let route = REQUIRED_QUERY_ROUTES
        .iter()
        .find(|route| route.method == req.method() && route_matches(route.uri, &segments))?;
    let parameter = required_query_parameter(route)?;

    let query = uri.query().unwrap_or_default();
    let supplied: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name))
        .collect();
    if supplied.contains(&parameter) {
        return None;
    }

    Some((
        vec![Violation {
            path: aws_smithy_schema_server::constraints::path::member(route.member),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }],
        Refused {
            code: VALIDATION_EXCEPTION_CODE.to_string(),
            message: crate::state::missing_parameter_message(parameter),
        },
    ))
}

/// The wire error code of the modelled error this service refuses invalid client
/// input with (`com.amazonaws.macie2#ValidationException`, `@httpError(400)`),
/// which is the code its handlers answer the same failure with.
pub(crate) const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// What separates the segments of the member path a violation is reported at.
const VIOLATION_PATH_SEPARATOR: char = '.';

/// The `com-amazonaws-macie2-macie2` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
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
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // ONE class of request is served here: a body carrying a value the modelled
        // member it is bound to cannot be READ from. Such a value never became a
        // value, so the request is refused by the protocol's own deserialization
        // layer ([`request_layer`]) before any handler runs — and before the refusal
        // seam below, which reports on members that WERE read and then broke a rule
        // the model declares. Asked of every modelled operation, because the rule
        // belongs to the wire protocol rather than to any one of them; WHICH value
        // that is comes from the model, off the input schema of the operation the
        // protocol's own routing key names.
        if request_layer::refuses(self.definition(), req) {
            return Some(&request_layer::UNREADABLE_BODY as &dyn ErasedOperation);
        }
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording.
        //
        // TWO classes are restated, and nothing else:
        //
        // 1. a request whose BODY does not carry a property the modelled input requires.
        //    The REST front door ahead of this service validates that body against the
        //    operation's input schema and states what its body-schema validator found, in
        //    brackets — the properties the request left out, named as the schema spells
        //    them — rather than the per-member constraint sentence the framework's own
        //    walk writes;
        // 2. a value outside an enumerated type's value set, which keeps the framework's
        //    whole clause except for the ORDER that type's admissible values are listed
        //    in ([`enum_value_sets`]).
        //
        // The code stays the modelled `ValidationException` the framework answers such a
        // refusal with, which is what a client of this service branches on; only the words
        // are the door's.
        //
        // Every other class keeps the framework's wording: this is the door's reading of
        // a BODY, and nothing else about a refused request is reworded here. A
        // `@required` member of this model that travels OUTSIDE the body never reaches
        // this seam at all — a path label is part of the route the request matched, and
        // a `@required` query parameter is settled by the router's required-binding
        // match, which `override_routing_error` below answers — so a missing required
        // member seen here is a body property.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        let mut absent: Vec<&str> = Vec::new();
        for violation in violations {
            if !matches!(violation.kind, ViolationKind::MissingRequiredMember) {
                continue;
            }
            // Named as the SCHEMA declares the property, which is the last segment of
            // the member path the walk reports it at: the door states which property an
            // object is missing, not where that object sits in the request.
            let property = violation
                .path
                .rsplit(VIOLATION_PATH_SEPARATOR)
                .next()
                .unwrap_or(violation.path.as_str());
            if !property.is_empty() && !absent.contains(&property) {
                absent.push(property);
            }
        }
        if !absent.is_empty() {
            return Some(Refused {
                code: VALIDATION_EXCEPTION_CODE.to_string(),
                message: ::service_common::validation_message::bracketed_findings(&[
                    ::service_common::validation_message::missing_required_properties(&absent),
                ]),
            });
        }
        // A value that IS present and outside an enumerated type's value set keeps the
        // framework's own clause, with one rendering restated: the front door lists that
        // type's admissible values in the order it walks its own table of them rather
        // than in the order the model declares them ([`enum_value_sets`]). Every other
        // class — a bound, a pattern, a length — keeps the framework's wording entirely.
        enum_value_sets::in_front_door_order(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501).
        //
        // ONE class of request lands here that this service DOES serve: the REST
        // router tells the operations bound to one URI apart by the required
        // header and query parameters each model declares, so a request that
        // leaves a required query parameter out — a
        // `DELETE /tags/{resourceArn}` carrying no `tagKeys`, a
        // `GET /resource-profiles` carrying no `resourceArn` — matches no route
        // at all, and the protocol default would answer 501 `NotImplemented`,
        // claiming nobody implemented the operation, when what happened is that
        // the request left a required parameter out. That discrimination exists
        // to pick BETWEEN operations bound to one route; it cannot un-name the
        // only operation a route has.
        //
        // Such a request is therefore stated as the refusal it is, wherever it
        // holds ([`REQUIRED_QUERY_ROUTES`]), in the words the REST front door
        // states for a parameter it finds missing, so one failure is worded one
        // way however the request spelled it. Anything else — another path,
        // another method — keeps the framework's protocol-correct default.
        let (absent, chosen) = absent_required_query_parameter(req)?;
        // Rendered through the generated entry, so this refusal lands in the same
        // envelope as one the boundary validator raises.
        Some(self.entry.refusal_response(
            aws_smithy_schema_server::ProtocolError::Invalid(absent),
            Some(chosen),
            req,
        ))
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
