// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-mediaconnect-mediaconnect` service: how it claims requests and how it words the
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
//!   correctly. This service names ONE class here: a request that addressed a route of
//!   this service and which the REST router matched to no operation only because a
//!   `@required` query parameter of that route was absent (see
//!   `REQUIRED_QUERY_OPERATION_INPUTS` and
//!   `EmulatedService::operation_addressed_without_a_required_parameter`). Every request
//!   the model's routing key does name resolves through the generated routing table.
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
//! A sixth seam, `override_protocol`, is the one this service also takes: every timestamp
//! member of this model declares `@timestampFormat("date-time")`, so each instant it
//! reports is an RFC 3339 date-time STRING rather than the epoch-seconds number `restJson1`
//! defaults to (see [`EmulatedService::protocol`]).

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The modelled member name a violation path ends in: `sources.1.member.protocol` ->
/// `Protocol`.
///
/// A violation path spells each member in lowerCamel — "a member names itself in
/// lowerCamel. That casing belongs to the path, not to the model"
/// (`aws_smithy_schema_server::constraints::path::member`) — so the modelled member name is
/// the last segment with its initial capitalised, the exact inverse of that spelling for
/// the names this model uses. `None` for a path that ends in no member name at all (an
/// empty path, or one ending in the collection step), where there is nothing to name.
///
/// (`service-com-amazonaws-servicequotas-servicequotasv20190624`'s `service.rs` recovers
/// the same thing for ITS service by walking that operation's schema members instead; the
/// two stay per-service until there is a shared home for one of them, because neither
/// crate may add a module to the other.)
///
/// TOTAL for every `path`: [`wire_member_name`] is total and the re-casing walks `chars()`
/// rather than indexing or slicing bytes — so no byte offset, `unwrap`/`expect`, parse or
/// arithmetic is reachable, whatever the path holds (a caller-chosen map key is one of its
/// segments).
fn modelled_member_name(path: &str) -> Option<String> {
    let segment = wire_member_name(path)?;
    let mut name = String::with_capacity(segment.len());
    for (index, c) in segment.chars().enumerate() {
        if index == 0 {
            name.extend(c.to_uppercase());
        } else {
            name.push(c);
        }
    }
    Some(name)
}

/// The member a violation path ends in, spelled the way the REQUEST spells it:
/// `maxResults` for `maxResults`, `protocol` for `sources.1.member.protocol`.
///
/// A violation path is already in the wire's lowerCamel spelling
/// (`aws_smithy_schema_server::constraints::path::member`), so the member a client named is
/// the last segment as written. `None` for a path that ends in no member name at all (an
/// empty path, or one ending in the collection step), where there is nothing to name.
///
/// TOTAL for every `path`: `rsplit` always yields a first item and the filter rejects the
/// cases with nothing to name, with no byte offset, `unwrap`/`expect`, parse or arithmetic
/// reachable, whatever the path holds (a caller-chosen map key is one of its segments).
fn wire_member_name(path: &str) -> Option<&str> {
    path.rsplit('.').next().filter(|segment| {
        !segment.is_empty()
            && segment != &"member"
            && segment.starts_with(|c: char| c.is_ascii_alphabetic())
    })
}

/// The modelled minimum this service words a refusal of as a POSITIVITY requirement.
///
/// A member whose modelled minimum is one admits nothing smaller than one, which for an
/// integer is the requirement that its value be bigger than zero — the rule every page-size
/// member of this service declares — and that is the requirement the refusal states
/// ([`crate::state::positive_value_detail`]). A minimum that is not that requirement keeps
/// the framework's own sentence, which states the rule it broke.
const POSITIVITY_MINIMUM: &str = "1";

/// The union a violation path ENDS IN, when the path names one of this service's unions
/// rather than a structure member: `configuration.<SourceEndpointConfiguration>` ->
/// `SourceEndpointConfiguration`. `None` for every other path.
///
/// A union that selected no single member names ITSELF on the end of the path
/// (`crate::ops::types::wire_unions::union_arity_path_segment`), in a spelling no member name
/// can take, because a union is the one shape whose absent value cannot be named by a member:
/// any of its members would have satisfied it. Reading it back here is what lets a union's
/// refusal state the arity rule while an absent member keeps the absent-member sentence.
fn union_named(path: &str) -> Option<&str> {
    let segment = path.rsplit('.').next()?;
    crate::ops::types::wire_unions::union_of_path_segment(segment)
}

/// The refusal ONE violation the framework's constraint walk found states as MediaConnect's
/// own ARN validation, or `None` when that violation is about something else.
///
/// MediaConnect resolves the ARNs a request carries itself and reports one it cannot resolve
/// to a resource of the kind the member names as a semantic refusal of the request —
/// `BadRequestException` (400) whose message is `Bad request: Invalid ARN: <the value as
/// sent>` ([`crate::state::invalid_arn_message`]) — so a value that failed an ARN-typed
/// member's `@pattern` ([`crate::state::is_arn_member_pattern`]) is worded that way rather
/// than with the validation envelope and the pattern itself, which AWS never puts in a
/// response body. The value comes off the violation, so it is the one the request carried,
/// wherever in the request the member sat.
///
/// A violation carrying NO value is not one of these: the member was absent, and an absent
/// optional ARN names nothing to report as invalid. Neither is one carrying the EMPTY value —
/// a member supplied with no value at all names no ARN either, and keeps the sentence stating
/// the rule it broke.
fn invalid_arn_detail(violation: &Violation) -> Option<String> {
    match &violation.kind {
        ViolationKind::Pattern(pattern) if crate::state::is_arn_member_pattern(pattern) => {
            let value = violation.value.as_deref().filter(|value| !value.is_empty())?;
            Some(crate::state::invalid_arn_message(value))
        }
        _ => None,
    }
}

/// How this service states ONE violation the framework's constraint walk found, as the
/// detail of its `Validation failed:` envelope.
///
/// A value outside a modelled value set is stated the way MediaConnect states it — `Invalid
/// <Member>`, naming the member the request carried the value in and nothing else, which is
/// what independent recordings of this service show for an enum-typed member. The member
/// name comes from the violation's own path, so it is derived from the request: a value
/// outside `Protocol`'s set reads `Invalid Protocol` wherever in the request it sat.
///
/// A value below a modelled minimum of one ([`POSITIVITY_MINIMUM`]) is stated as the
/// positivity requirement that minimum is, naming the member the request carried the value
/// in and the value it carried ([`crate::state::positive_value_detail`]) — both read off the
/// violation itself, so the sentence is derived from the request wherever such a member
/// sits.
///
/// A union-typed member the request selected no single member of ([`union_named`]) is stated
/// as the arity rule that broke ([`crate::state::union_arity_detail`]) rather than as an
/// absent member: nothing was missing from the union, the body named no one value for it.
///
/// Every other violation kind keeps the framework's own sentence, which names the member,
/// the value and the rule it broke: MediaConnect's own wording for those is not known, and
/// a sentence that states the rule is more use to a caller than a guessed one.
///
/// TOTAL for every violation: `modelled_member_name` and `wire_member_name` are total,
/// `Violation::message` is the framework's own rendering (which elides the echoed value),
/// and the only other step is a `format!`.
fn violation_detail(violation: &Violation) -> String {
    match &violation.kind {
        ViolationKind::EnumValue(_) => match modelled_member_name(&violation.path) {
            Some(member) => format!("Invalid {member}"),
            None => violation.message(),
        },
        ViolationKind::MissingRequiredMember => match union_named(&violation.path) {
            Some(union) => crate::state::union_arity_detail(union),
            None => violation.message(),
        },
        // A `@sensitive` member's violation carries no value (`Violation::value` is `None`),
        // so there is nothing to state the rejected value with and the framework's sentence,
        // which names only the path, is what the refusal carries.
        ViolationKind::MinValue(minimum) if minimum == POSITIVITY_MINIMUM => {
            match (wire_member_name(&violation.path), violation.value.as_deref()) {
                (Some(member), Some(value)) => {
                    crate::state::positive_value_detail(member, value)
                }
                _ => violation.message(),
            }
        }
        _ => violation.message(),
    }
}

/// The operations of this service whose input binds a `@required` member to the query
/// string, each paired with the generated input schema that carries its `@httpQuery`
/// bindings.
///
/// Source: the seven such operations this model declares — `BatchGetDestinationEndpoint`,
/// `BatchGetRouterInput`, `BatchGetRouterNetworkInterface`, `BatchGetRouterOutput` and
/// `BatchGetSourceEndpoint` (each binding `Arns` to `arns`), and `UntagResource` and
/// `UntagGlobalResource` (each binding `TagKeys` to `tagKeys`), per
/// `smithy_query(query="operation",operation="BatchGetDestinationEndpoint,BatchGetRouterInput,\
/// BatchGetRouterNetworkInterface,BatchGetRouterOutput,BatchGetSourceEndpoint,UntagResource,\
/// UntagGlobalResource",\
/// model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/\
/// com-amazonaws-mediaconnect-mediaconnect.json")`. The model binds no member to a header
/// at all, so the query string is the whole of this class here.
///
/// Only the operation NAME — the key the generated routing table holds it under — is
/// written out: not a method, not a path, not one parameter name. Those come off that
/// operation's own input schema ([`aws_smithy_schema::Schema::members`]) and from the
/// router itself, so the model stays the one source of what a route is and which
/// parameters it binds. `@required` cannot be read back at runtime (codegen consumes the
/// trait), so WHICH members carry it is a model fact this crate's suite re-derives from
/// the model rather than one the type system holds — see
/// `tests/all/required_query_parameters.rs`, which walks the model and drives every
/// operation it finds.
const REQUIRED_QUERY_OPERATION_INPUTS: &[(&str, &::aws_smithy_schema::Schema)] = &[
    (
        "BatchGetDestinationEndpoint",
        crate::ops::types::BATCH_GET_DESTINATION_ENDPOINT_INPUT_SCHEMA,
    ),
    (
        "BatchGetRouterInput",
        crate::ops::types::BATCH_GET_ROUTER_INPUT_INPUT_SCHEMA,
    ),
    (
        "BatchGetRouterNetworkInterface",
        crate::ops::types::BATCH_GET_ROUTER_NETWORK_INTERFACE_INPUT_SCHEMA,
    ),
    (
        "BatchGetRouterOutput",
        crate::ops::types::BATCH_GET_ROUTER_OUTPUT_INPUT_SCHEMA,
    ),
    (
        "BatchGetSourceEndpoint",
        crate::ops::types::BATCH_GET_SOURCE_ENDPOINT_INPUT_SCHEMA,
    ),
    (
        "UntagGlobalResource",
        crate::ops::types::UNTAG_GLOBAL_RESOURCE_INPUT_SCHEMA,
    ),
    (
        "UntagResource",
        crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ),
];

/// `req` with every `@httpQuery` parameter `input` binds that `req` does not already carry
/// ADDED to its query string — or `None` when it carries them all, so there is nothing to
/// add, and when its target cannot be read as a URI.
///
/// The added parameters carry no value, because the router's required-binding check asks
/// only whether the parameter's NAME occurs on the query string (`required_binding_score`,
/// `vendor/smithy-schema-server/src/rest_xml.rs`, which reads raw `key[=value]` pairs and
/// compares names): a bare name is exactly "supplied" to it. Everything else about the
/// request — its method, its path, its headers — is carried over unchanged, so the route
/// this answers for is the route the request addressed.
///
/// The result is a PROBE, asked of the router and then dropped: it is never deserialized
/// and never served, so the values the added names do not carry are never read. The
/// request the operation is then run against is the caller's own, which still leaves its
/// required parameter out — and is refused for exactly that.
///
/// Parsed with `http::Uri` rather than by hand, so an absolute-form target, an
/// origin-form one, and the userinfo/port/fragment variants all yield the path and query
/// the router itself reads.
fn with_query_parameters_supplied(
    req: &aws_smithy_runtime_api::http::Request,
    input: &::aws_smithy_schema::Schema,
) -> Option<aws_smithy_runtime_api::http::Request> {
    let uri = req.uri().parse::<http::Uri>().ok()?;
    let path_and_query = uri.path_and_query()?;
    let carried = path_and_query.query().unwrap_or_default();
    // Split the way the router splits it: raw pairs, the name being everything before the
    // first `=`, so the two cannot disagree about what a request supplied.
    let supplied: Vec<&str> = carried
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name))
        .collect();

    let mut query = carried.to_string();
    let mut added = false;
    for member in input.members() {
        let Some(parameter) = member.http_query().map(|binding| binding.value()) else {
            continue;
        };
        if supplied.contains(&parameter) {
            continue;
        }
        if !query.is_empty() {
            query.push('&');
        }
        query.push_str(parameter);
        added = true;
    }
    if !added {
        return None;
    }

    let mut probe =
        aws_smithy_runtime_api::http::Request::new(::aws_smithy_types::body::SdkBody::empty());
    probe
        .set_uri(format!("{}?{query}", path_and_query.path()).as_str())
        .ok()?;
    probe.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        // `append`, not `insert`: a repeated or multi-valued header keeps every value, so a
        // route discriminated by a header reads the same on the probe as on `req`. The
        // append is FALLIBLE: a header the HTTP layer cannot represent is dropped rather
        // than turned into a panic on a request path.
        let _ = probe
            .headers_mut()
            .try_append(name.to_string(), value.to_string());
    }
    Some(probe)
}

/// The `com-amazonaws-mediaconnect-mediaconnect` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol: the model's own `restJson1`, carrying the timestamp
    /// form its model declares.
    ///
    /// EVERY timestamp member of this model declares `date-time` — the `CreatedAt` /
    /// `UpdatedAt` of a source endpoint, a destination endpoint, a router input, a router
    /// output and a router network interface (and of each one's list projection), the
    /// `Start` / `End` / `ScheduledTime` of a maintenance window, and the `Timestamp` of a
    /// source metadata report or a thumbnail — so each instant this service reports is an
    /// RFC 3339 STRING. The JSON codec reads a timestamp's wire form off the MEMBER schema
    /// and falls back to the protocol's epoch-seconds number when that schema reports no
    /// format, which is what a schema built from the model reports, so the declared form is
    /// supplied here instead. `tests/all/date_time_timestamp_members.rs` re-derives the
    /// census above from this service's own model, so a model that later declares another
    /// form on a timestamp member fails that suite rather than being silently restated
    /// here.
    ///
    /// Built ONCE, at construction: [`Service::override_protocol`] hands back a borrow of
    /// it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            protocol: ::service_common::date_time_json::DateTimeRestJson::new(),
        }
    }

    /// The operation a request that named NO modelled operation nevertheless ADDRESSED,
    /// when the only thing between it and that operation is a `@required` query parameter
    /// it left out — or `None` when it addressed no route of this service.
    ///
    /// The REST router matches a route only for a request carrying every `@required`
    /// header/query binding the operation declares, because that is how REST services tell
    /// apart operations overloaded on ONE method + URI template. That discrimination picks
    /// BETWEEN operations; it cannot un-name the only operation a route has. So a request
    /// that leaves such a parameter out resolves to NO operation, and the protocol default
    /// for that is 501 `NotImplemented` — which says nobody implemented the operation,
    /// when what actually happened is that the request left a required parameter out.
    ///
    /// Naming the operation here hands such a request to the operation it addressed, so
    /// the centralized walk's own boundary validator refuses it with this service's
    /// `BadRequestException` (400) naming the absent member — the same answer, through the
    /// same envelope (`override_refusal`), that a required member absent from a BODY
    /// already gets.
    ///
    /// Which route a request addressed is answered by the ROUTER rather than by matching
    /// paths here: each candidate is asked of `routing_key` with that candidate's own
    /// query parameters supplied ([`with_query_parameters_supplied`]), and a candidate
    /// counts only when the router then resolves the candidate itself — so the method, the
    /// path labels and the route precedence are all the router's own, and a request
    /// addressing nothing this service routes keeps the framework's answer.
    fn operation_addressed_without_a_required_parameter(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&'static str> {
        REQUIRED_QUERY_OPERATION_INPUTS
            .iter()
            .find_map(|(operation, input)| {
                let probe = with_query_parameters_supplied(req, input)?;
                let resolved = self.entry.protocol().routing_key(&probe).ok()?;
                (resolved == *operation).then_some(*operation)
            })
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl Service for EmulatedService<::engine::InMemoryEngine> {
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
        // ONE class of request is named here: the generated table resolved nothing for
        // it, yet it ADDRESSED a route of this service and the only thing in the way was
        // a `@required` query parameter it left out (see
        // [`EmulatedService::operation_addressed_without_a_required_parameter`]). Handing
        // it to the operation it addressed is what lets the centralized walk refuse it as
        // the client error it is — this service's `BadRequestException` (400) naming the
        // absent member — instead of the protocol's routing default claiming, with 501,
        // that the operation is not implemented.
        //
        // Every request the model's own routing key DOES name is left to the generated
        // table, so nothing that routes today routes differently.
        match self.entry.protocol().routing_key(req) {
            Ok(_) => None,
            Err(_) => {
                let operation = self.operation_addressed_without_a_required_parameter(req)?;
                self.entry.routing_table().get(operation)
            }
        }
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        match refusal {
            // MediaConnect declares no `ValidationException`. Its client-input error is
            // `BadRequestException` (HTTP 400) — "thrown if the request contains a
            // semantic error. The precise meaning depends on the API, and is documented
            // in the error message" — and every operation of this service lists it. So a
            // request the framework refuses before any handler runs (a required member
            // absent, a value outside a declared bound, a union-typed member the body
            // selected no member of) is worded with the code a MediaConnect client branches
            // on, and the message states each violation the framework found. A value that is
            // not an ARN of the kind the member it arrived in names is the one exception, and
            // carries this service's ARN-validation refusal instead ([`invalid_arn_detail`]).
            //
            // The message goes through `crate::state::validation_failed_message`, the one
            // envelope this service words a refused request in: a boundary refusal and a
            // refusal a handler raises itself must not reach a client in two different
            // forms, because the `Validation failed:` prefix is what a client and a
            // log-based alert tell a validation refusal from a semantic one by. Each
            // violation inside that envelope is stated by `violation_detail`.
            Refusal::Invalid(violations) => {
                // An ARN this service could not resolve is refused by its OWN ARN validation,
                // which runs ahead of the judgement on the request's content and answers the
                // semantic-refusal envelope naming that ARN ([`invalid_arn_detail`]) — so a
                // request carrying one is answered that way whatever else the walk found.
                if let Some(message) = violations.iter().find_map(invalid_arn_detail) {
                    return Some(Refused {
                        code: "BadRequestException".to_string(),
                        message,
                    });
                }
                let detail = violations
                    .iter()
                    .map(violation_detail)
                    .collect::<Vec<String>>()
                    .join("; ");
                let detail = if detail.is_empty() {
                    "The request contains a semantic error.".to_string()
                } else {
                    detail
                };
                Some(Refused {
                    code: "BadRequestException".to_string(),
                    message: crate::state::validation_failed_message(&detail),
                })
            }
            // An unauthenticated caller keeps the framework's 403 wording.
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own `restJson1`, with the `date-time` form every timestamp member of
        // this model declares supplied to the codec — see the field's own note.
        Some(&self.protocol)
    }
}
