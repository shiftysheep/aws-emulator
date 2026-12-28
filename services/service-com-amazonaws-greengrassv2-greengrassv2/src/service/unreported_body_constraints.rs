// SPDX-License-Identifier: CC0-1.0

//! A value of a LEGACY Greengrass request BODY that no modelled bound admits, which that
//! surface reports as a body it could not read rather than as a bound.
//!
//! # The rule
//!
//! The routes the elder Greengrass API co-hosts answer a client error in the elder envelope
//! ([`crate::state`]): one sentence in a `Message` member, naming no error shape. That
//! envelope has no place to state a member path, a rejected value or a limit, and the elder
//! API declares no member-level bound on these routes at all — so a value its body carries
//! that the service cannot bind into the member the body names is reported as the request
//! BODY being unreadable ([`crate::state::UNREADABLE_REQUEST_BODY_MESSAGE`]), with nothing
//! of the request interpolated into it: not the member, not the value, not the bound.
//!
//! The 2020-11-30 model DOES declare bounds on those same bodies, and the framework's
//! validating walk refuses a value outside one with the AWS constraint clause naming the
//! member path, the rejected value and the requirement — the sentence this service's own
//! refusal seam renders for every OTHER route of this model, which is the 2020-11-30
//! surface's own and stays exactly as it is. On a legacy route that clause reports a
//! member-level check the elder API neither performs nor publishes, so the request is
//! answered here instead.
//!
//! What the bound still decides is WHICH requests this layer answers: the value is outside
//! the model's own declared range, length or expression, found by the framework's own
//! deserializer and constraint walk
//! ([`service_common::validation::refusing_violations`], the shared collector), so nothing
//! about any bound is written down here and this layer and the walk behind it cannot
//! disagree about which requests they concern.
//!
//! # What is NOT this class
//!
//! * A member the request never NAMED. Absence is found while the request is READ, not by
//!   any bound, and is a different condition with a different answer: the operation's own
//!   modelled `ValidationException` for a `@required` member nothing arrived under
//!   (`tests/all/connectivity_info_request_contract.rs` pins it). A violation of that kind
//!   leaves the request to the framework's own sequence.
//! * A value bound to the REQUEST rather than carried in the body — a URI label, the query
//!   string, a header. The refusal this layer answers is about the request body, which a
//!   value the route itself carries is no part of, so a bound on such a member keeps the
//!   clause the framework states for it. Read off each member's own binding traits
//!   ([`bound_to_the_request`]), so the model decides which is which.
//! * A request earning BOTH at once. Every violation the walk found has to be one of this
//!   class, or the framework's own refusal stands — the fail-safe direction, since a
//!   sentence naming nothing of the request must not stand in for one that names a value
//!   the caller has to correct elsewhere.
//! * A body no codec can read at all, which yields no violation and so reaches the
//!   framework's own sequence, and a parameter NAMING a value its modelled type cannot be
//!   read from, which [`super::unparsable_parameters`] answers before this layer is
//!   consulted (that refusal names the parameter; this one names nothing).
//!
//! # Why a layer in front of dispatch
//!
//! The walk that holds a request to the model's declared bounds runs inside the framework's
//! own deserialize -> validate -> handle sequence, before any handler is reached, so no
//! handler can reword its refusal. The layer that can is the one in FRONT of that sequence
//! — the door this service already takes its pre-dispatch decisions at
//! ([`smithy_server_runtime::Service::override_operation`]) — and the sentence it answers,
//! the status, the `Message` member and the absence of an error shape are the ones
//! [`crate::state::LegacyRefusal`] states for every refusal of this surface, so an operation
//! that reaches the same decision in its handler and this layer answer one response.

use aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, ViolationKind};
use aws_smithy_schema_server::Violation;
use service_common::validation::{refusing_violations, MAX_VIOLATIONS};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
};

/// The one engine every crate that mounts this service names, which the operation whose
/// request this layer reads is built for.
type Eng = ::engine::InMemoryEngine;

/// The legacy-surface route whose request body carries a value a modelled bound can reject.
///
/// One route: of the five operations this service binds to a route the elder model binds too
/// (`service_common::greengrass`), three carry no request body at all and the service-role
/// write carries one member the model declares no bound on
/// (`smithy_query(query="operation",operation="AssociateServiceRoleToAccount")`: `roleArn`
/// targets `String`), so a request for it earns no such violation to answer. The
/// connectivity-info write is the one whose body a bound reaches
/// (`smithy_query(query="shape",shape="ConnectivityInfo")`: `portNumber` targets
/// `PortNumberInt`, `range 0..65535`), and the route is matched off that operation's own
/// input schema rather than spelled here.
type LegacyBodyRoute = crate::ops::update_connectivity_info::UpdateConnectivityInfo<Eng>;

/// The input schema of the route above: the `@http` method and URI a request is matched
/// against, and the members a violation's path starts at.
fn legacy_body_route() -> &'static Schema {
    <LegacyBodyRoute as Operation>::INPUT_SCHEMA
}

/// Whether this layer answers `req`: the walk refuses it, and every violation it found is
/// about a value its BODY carried that no modelled bound admits.
///
/// A walk that filled its collecting bound may have stopped before a violation of another
/// class, so a set at that bound is left to the framework — the fail-safe direction, the
/// same one `service_common::past_the_walk` takes for the same reason.
pub(super) fn refuses(protocol: &dyn ServerHttpProtocol, req: &WireRequest) -> bool {
    // The route is matched FIRST, off the operation's own input schema, so a request for any
    // other operation of this service — whose bounds this layer has nothing to say about —
    // is never read at all.
    if !service_common::addresses_modeled_http_route(req, legacy_body_route()) {
        return false;
    }
    let violations = refusing_violations::<LegacyBodyRoute>(protocol, req);
    !violations.is_empty()
        && violations.len() < MAX_VIOLATIONS
        && violations.iter().all(about_a_body_value)
}

/// Whether one violation is about a value the request carried in its BODY that a modelled
/// bound rejected.
///
/// The member it is about is the first segment of the reported path — the member of the
/// route's input the traversal started at, spelled as a path spells one
/// ([`path::member`]) — and whether that member travels in the body is read off its own
/// binding traits. A path naming no member of this input decides nothing, so it is not this
/// class.
fn about_a_body_value(violation: &Violation) -> bool {
    if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
        return false;
    }
    let named = violation.path.split('.').next().unwrap_or_default();
    legacy_body_route().members().iter().any(|member| {
        member.member_name().map(path::member).as_deref() == Some(named)
            && !bound_to_the_request(member)
    })
}

/// Whether a member's value comes from the request itself — a URI label, the query string, a
/// header or the raw payload — rather than from the JSON body.
///
/// Read off the member's own binding traits, so the model decides; the members of a nested
/// shape declare no binding and are placed by the member they hang off, which is the member
/// a reported path starts at.
fn bound_to_the_request(member: &Schema) -> bool {
    member.http_label().is_some()
        || member.http_query().is_some()
        || member.http_query_params().is_some()
        || member.http_header().is_some()
        || member.http_prefix_headers().is_some()
        || member.http_payload().is_some()
}

/// The operation this service serves for a request whose body carries a value no modelled
/// bound admits on a legacy route.
///
/// An [`ErasedOperation`] rather than a response built in
/// [`smithy_server_runtime::Service::override_operation`], because that seam hands the router
/// a BORROWED operation. It holds no state: the refusal is re-derived from the same request
/// the router passes back into [`ErasedOperation::run`], so one value serves every such
/// request.
pub(super) struct UnreportedBodyConstraints;

/// The one value of [`UnreportedBodyConstraints`] this service hands back.
pub(super) static UNREPORTED_BODY_CONSTRAINTS: UnreportedBodyConstraints =
    UnreportedBodyConstraints;

impl ErasedOperation for UnreportedBodyConstraints {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r WireRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, WireResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            // The same decision `override_operation` made, re-derived from the same request:
            // this operation is reached only when it answered `Some`, so the refusal is found
            // again. Were it somehow not, the request is served exactly as the generated
            // routing table serves it rather than refused in words nothing decided.
            if !refuses(definition.protocol(), req) {
                return match definition
                    .protocol()
                    .routing_key(req)
                    .ok()
                    .and_then(|key| definition.routing_table().get(key))
                {
                    Some(op) => op.run(svc, req, ctx).await,
                    None => definition.routing_error_response(req),
                };
            }

            // The legacy surface's own refusal about the request body, rendered the one way
            // every refusal of this surface is rendered — so it carries the same status, the
            // same `Message` member and the same absence of an error shape as the one the
            // handler words for a list it DID read.
            crate::state::LegacyRefusal::bad_request(crate::state::UNREADABLE_REQUEST_BODY_MESSAGE)
                .answered(svc, req)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request
        // this layer refuses is authenticated exactly as the operation it addressed is: a
        // value outside a bound is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    //! Which violations this layer answers, as a pure judgement over violations: the
    //! end-to-end half — which request earns which sentence, and that a refused write
    //! publishes nothing — is `tests/all/connectivity_info_request_contract.rs`.

    use super::*;

    /// One violation at `path`, as the framework's walk records one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("65536".to_string()),
            sensitive: false,
        }
    }

    /// RULE: a bound broken by a value the BODY carried is this class, wherever under that
    /// body member it sits and whichever bound it is; a bound on a value the ROUTE carries,
    /// a member the request never named, and a path naming no member of this input are not.
    #[test]
    fn only_a_bound_on_a_body_value_is_answered_about_the_body() {
        // (case, violation, answered about the request body)
        let rows: [(&str, Violation, bool); 8] = [
            (
                "a port above the modelled range",
                violation(
                    "connectivityInfo.1.member.portNumber",
                    ViolationKind::MaxValue("65535".to_string()),
                ),
                true,
            ),
            (
                "a port below the modelled range",
                violation(
                    "connectivityInfo.1.member.portNumber",
                    ViolationKind::MinValue("0".to_string()),
                ),
                true,
            ),
            (
                "the same member several endpoints along",
                violation(
                    "connectivityInfo.7.member.portNumber",
                    ViolationKind::MaxValue("65535".to_string()),
                ),
                true,
            ),
            (
                "a length bound on the endpoint list itself",
                violation("connectivityInfo", ViolationKind::MaxLength(100)),
                true,
            ),
            (
                "an expression on a member of an endpoint",
                violation(
                    "connectivityInfo.1.member.hostAddress",
                    ViolationKind::Pattern("^[a-z]+$".to_string()),
                ),
                true,
            ),
            (
                "the thing name the route carries, past its modelled length",
                violation("thingName", ViolationKind::MaxLength(128)),
                false,
            ),
            (
                "the endpoint list the request never named",
                violation("connectivityInfo", ViolationKind::MissingRequiredMember),
                false,
            ),
            (
                "a path naming no member of this input",
                violation("components.1.member.version", ViolationKind::MaxLength(64)),
                false,
            ),
        ];

        for (case, violation, expected) in rows {
            let actual = about_a_body_value(&violation);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {violation:?}"
            );
        }
    }

    /// The route this layer reads a request for is matched off its own input schema, which
    /// therefore has to carry the `@http` method and URI, and declares the body member every
    /// row above names.
    #[test]
    fn the_route_is_matched_off_the_models_own_binding() {
        let input = legacy_body_route();
        assert!(
            input.http().is_some(),
            "case \"the legacy body route\": a request is matched on the `@http` method and \
             URI its input schema carries, and this one carries none"
        );
        let body_members: Vec<String> = input
            .members()
            .iter()
            .filter(|member| !bound_to_the_request(member))
            .filter_map(|member| member.member_name())
            .map(path::member)
            .collect();
        assert_eq!(
            body_members,
            vec!["connectivityInfo".to_string()],
            "case \"the legacy body route\": expected the endpoint list as the one member \
             this route carries in its body, got {body_members:?}"
        );
    }
}
