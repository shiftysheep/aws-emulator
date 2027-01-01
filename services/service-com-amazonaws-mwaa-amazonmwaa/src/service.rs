// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-mwaa-amazonmwaa` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE: not a re-route. The key and the handler stay the
//!   generated ones; the one operation that PROXIES the environment's own Apache Airflow
//!   REST API is served wrapped in that proxy ([`env_endpoint`]), which relays the refusal
//!   the endpoint it called answered.
//! - `override_refusal` — EDITED HERE: how this service words a request the framework
//!   refused before any handler ran. See the inline note on that method for the two
//!   rewordings it applies.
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
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

/// WHICH endpoint the model hosts each operation of this service on — the fact the
/// refusal wording of a name this service cannot resolve depends on.
pub mod endpoints;
/// The refusal contract of the ENVIRONMENT data endpoint: who words it, and the shape it
/// travels in on each of the operations hosted there.
pub mod env_endpoint;
/// The Apache Airflow CLI endpoint of an environment's own web server — the endpoint the
/// token `CreateCliToken` mints is FOR, which no Smithy model describes.
pub mod airflow_cli;
/// How a request this service refuses BEFORE any handler ran reaches this file's wording
/// WITH the request in hand — which is what lets a clause about a COLLECTION quote the
/// collection the caller sent, and a clause about a map's KEYS be stated at all.
pub mod submitted_collections;
/// How a request this service REFUSES before any handler ran is WORDED — the clause each
/// violation states and the envelope over them — in the one place both of its refusal paths
/// reach.
mod stated_refusals;
pub(crate) use stated_refusals::*;

/// The error code this service answers an input-constraint violation with: the modeled
/// `ValidationException`, which every operation that can be refused declares with
/// `@httpError 400`. It is also the framework's own default code for a refusal, restated
/// here because `override_refusal` replaces the code and the message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `com-amazonaws-mwaa-amazonmwaa` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The Apache Airflow proxy, which `override_operation` hands back for the one
    /// operation that relays another API's answer. Built once, because that seam returns a
    /// reference to it.
    airflow_proxy: env_endpoint::AirflowProxy,
    /// The one operation an environment's own Apache Airflow CLI endpoint is served as
    /// ([`airflow_cli::AirflowCliEndpoint`]), built from the same shared engine every
    /// modelled operation is built from and resolved by
    /// [`override_operation`](Service::override_operation).
    airflow_cli: airflow_cli::AirflowCliEndpoint<Eng>,
    /// The same modelled operations the generated table holds, each served behind the layer
    /// that words a refused request WITH the request in hand ([`submitted_collections`]).
    /// Keyed by the routing key the protocol resolves — the key the generated table uses — and
    /// built from the SAME shared engine, so a wrapped operation reads and writes the one
    /// store.
    stated: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            airflow_proxy: env_endpoint::AirflowProxy,
            stated: submitted_collections::quoting_submitted_collections(&engine),
            airflow_cli: airflow_cli::AirflowCliEndpoint::new(engine),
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
        if let Some(key) = smithy_server_runtime::resolve_route_key(parts) {
            if key == self.entry.identity().signing_name() {
                return true;
            }
        }
        // And a request to the Apache Airflow CLI endpoint of an environment's own web
        // server ([`airflow_cli`]). Such a request names no modelled operation and carries
        // no SigV4 credential scope — its credential is the bearer token `CreateCliToken`
        // minted — so the front door could resolve no target service for it and answered
        // `404 UnknownService`, for the one address that operation told the client to dial.
        airflow_cli::claims_parts(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The operation that PROXIES the environment's own Apache Airflow REST API is
        // served through that proxy: the generated routing table still names the operation
        // and the framework still owns its whole walk, and the wrapper relays the one
        // refusal the endpoint it called answers — a name that front door cannot resolve —
        // the way that endpoint sent it (see [`env_endpoint`]). Every other request, the
        // token operations and the control-plane lookups included, resolves through the
        // generated routing table untouched and keeps the protocol's error document.
        if env_endpoint::routes(&self.entry, req) {
            return Some(&self.airflow_proxy as _);
        }
        // A request to an environment's Apache Airflow CLI endpoint is served as the one
        // operation this service serves that endpoint with, resolved HERE — ahead of the
        // generated routing table, which names no operation under that path, and ahead of
        // authentication, which is what lets a request carrying a bearer token rather than
        // a SigV4 signature be answered at all. Only a request that PRESENTS that credential
        // resolves to it ([`airflow_cli::claims_credentialed_request`]); one presenting none
        // names no operation and is refused unauthenticated below, and a token no environment
        // of this emulator minted is refused by the endpoint itself.
        if airflow_cli::claims_credentialed_request(req) {
            return Some(&self.airflow_cli as _);
        }
        // Otherwise NOT a re-route: the key is the one the generated table's own protocol
        // resolves and the operation it names is the one served — wrapped, for the operations
        // whose refusals can carry a clause only the REQUEST can state, so that clause is
        // stated ([`submitted_collections`]). A key that layer does not serve, and one the
        // model does not name, resolves to `None` here exactly as it does in the generated
        // table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Two things are reworded here. A value whose syntax is not that of one of this
        // service's resource ARNs, on the `/tags/{ResourceArn}` surface, is refused the way
        // that surface refuses it — its own code and its own one-line reason, stating
        // nothing of the request (see [`resource_arn_refusal`]). Every other violation keeps
        // the framework's own rendering and the modeled `ValidationException` code, with one
        // change: a `@pattern` requirement quotes the expression the whole value must match,
        // which is how AWS advertises it. See [`constraint_clause`]. An authentication
        // refusal keeps the framework's wording: it is not an input-constraint failure.
        //
        // It is handed the violations ALONE — no request — so it cannot read back the
        // collection a clause about a collection member quotes, nor the map a clause about a
        // map's keys is about; [`submitted_collections`] answers those before this walk is
        // reached, with the request in hand. A refusal that gets here anyway is worded by the
        // SAME function ([`stated`]), so the two paths cannot differ in anything but what they
        // have to state from.
        match refusal {
            Refusal::Invalid(violations) => stated(violations),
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
        //
        // A request to an environment's Apache Airflow CLI endpoint presenting NO bearer
        // credential is one of those: the endpoint's operation is resolved only for a request
        // that presents one, so such a request names no operation and is refused here — with
        // that endpoint's own `401` and its challenge, which is the answer its web server
        // gives an anonymous caller ([`airflow_cli::unauthenticated`]).
        if airflow_cli::claims_request(req) {
            return Some(airflow_cli::unauthenticated());
        }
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
    use super::*;

    /// One violation of `path`, outside `pattern`, holding `value`.
    fn pattern_violation(path: &str, pattern: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(pattern.to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// A `@pattern` clause quotes the expression the WHOLE value must match: an expression
    /// the model anchors is quoted without the anchors that made the find total, and one the
    /// model leaves open at an end is quoted with a run of any characters at that end.
    ///
    /// Every modelled row is a `smithy.api#pattern` of this service's model
    /// (`smithy_query(query="shape", shape="AirflowVersion,WeeklyMaintenanceWindowStart,RelativePath,EnvironmentArn,IdentityCenterIdentityStoreId", model_path="services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json")`),
    /// covering each anchoring this model declares; the last row carries an anchoring no
    /// shape of this model declares — a trailing `$` that is ESCAPED and therefore a literal
    /// dollar inside the expression rather than the end anchor.
    #[test]
    fn a_pattern_clause_quotes_the_expression_the_whole_value_must_match() {
        for (case, modelled, advertised) in [
            // `AirflowVersion`: anchored at both ends, so the anchors go and nothing is added.
            ("anchored at both ends", r"^[0-9a-z.]+$", r"[0-9a-z.]+"),
            // `WeeklyMaintenanceWindowStart`: a find anchored at neither end, so BOTH ends
            // are opened with a run of any characters.
            (
                "anchored at neither end",
                r"(MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30)",
                r".*(MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30).*",
            ),
            // `RelativePath`: a find that already leaves both ends open, so nothing is added.
            ("already open at both ends", r".*", r".*"),
            // `EnvironmentArn`: anchored at the START only, so only the open end is opened.
            (
                "anchored at the start only",
                r"^arn:aws(-[a-z]+)?:airflow:[a-z0-9\-]+:\d{12}:environment/\w+",
                r"arn:aws(-[a-z]+)?:airflow:[a-z0-9\-]+:\d{12}:environment/\w+.*",
            ),
            // `IdentityCenterIdentityStoreId`: anchored INSIDE its own branches rather than
            // at either end, so each alternative pins itself and the expression stands as
            // declared.
            (
                "anchored inside its own branches",
                r"d-[0-9a-f]{10}$|^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
                r"d-[0-9a-f]{10}$|^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
            ),
            ("an escaped dollar at the close", r"^[a-z]+\$", r"[a-z]+\$.*"),
        ] {
            let clause = constraint_clause(&pattern_violation("member", modelled, "rejected"));
            let expected = format!(
                "Value 'rejected' at 'member' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: {advertised}"
            );
            assert_eq!(
                clause, expected,
                "case {case:?}: expected {expected:?}, got {clause:?}"
            );
        }
    }

    /// A clause about a COLLECTION member quotes the collection the request carried, never
    /// the size the framework counted for it: an EMPTY collection is quoted the way an empty
    /// collection renders — `[]` for a list, `{}` for a map — whichever bound of its own
    /// `@length` it broke.
    ///
    /// The bounds below are this model's own: `SubnetList` is `@length(2, 2)` and `TeamMap`
    /// `@length(1, 20)`
    /// (`smithy_query(query="shape", shape="SubnetList,TeamMap", model_path="services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json")`).
    /// A NON-EMPTY collection is not determined by its summary, so it is read back out of
    /// the request by the layer that has it (`submitted_collections`), which is where every
    /// operation whose input declares one is served — asserted end to end in
    /// `tests/all/collection_value_clause.rs`.
    #[test]
    fn a_collection_clause_quotes_the_collection_rather_than_the_size_counted() {
        for (case, path, kind, summarised, expected) in [
            (
                "an empty list below its minimum",
                "networkConfiguration.subnetIds",
                ViolationKind::MinLength(2),
                "0 items",
                "Value '[]' at 'networkConfiguration.subnetIds' failed to satisfy constraint: \
                 Member must have length greater than or equal to 2",
            ),
            (
                "an empty list past its maximum",
                "networkConfiguration.subnetIds",
                ViolationKind::MaxLength(2),
                "0 items",
                "Value '[]' at 'networkConfiguration.subnetIds' failed to satisfy constraint: \
                 Member must have length less than or equal to 2",
            ),
            (
                "an empty map below its minimum",
                "teams",
                ViolationKind::MinLength(1),
                "0 entries",
                "Value '{}' at 'teams' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
            ),
        ] {
            let clause = constraint_clause(&Violation {
                path: path.to_string(),
                kind,
                value: Some(summarised.to_string()),
                sensitive: false,
            });
            assert_eq!(
                clause, expected,
                "case {case:?}: expected {expected:?}, got {clause:?}"
            );
        }
    }

    /// The tagging surface's ARN member is refused by that surface when the value's SYNTAX
    /// is not an ARN's — and a violation of another member, of another class, or of an
    /// absent member is not.
    #[test]
    fn only_a_syntax_violation_of_the_tagging_arn_member_is_refused_by_that_surface() {
        let refused = resource_arn_refusal(&[pattern_violation(
            RESOURCE_ARN_PATH,
            r"^arn:",
            "not-an-mwaa-arn",
        )])
        .expect("the ARN member is refused by the tagging surface");
        assert_eq!(
            refused.code,
            crate::scaffolded::BAD_REQUEST_EXCEPTION,
            "expected the published code, got {:?}",
            refused.code
        );
        assert_eq!(
            refused.message,
            crate::state::INVALID_RESOURCE_ARN_MESSAGE,
            "expected the surface's own reason, got {:?}",
            refused.message
        );

        for (case, path) in [
            ("a name label", "name"),
            ("a body member", "sourceBucketArn"),
            ("a member whose name merely contains it", "myResourceArn"),
        ] {
            let answered = resource_arn_refusal(&[pattern_violation(path, r"^arn:", "rejected")]);
            assert!(
                answered.is_none(),
                "case {case:?}: must keep the framework's envelope, got {answered:?}"
            );
        }

        // Every other violation class of that same member is a different refusal: the
        // value satisfied the ARN grammar, so the surface read it and some OTHER bound
        // rejected it.
        for (case, kind) in [
            ("an absent member", ViolationKind::MissingRequiredMember),
            ("past the member's maximum", ViolationKind::MaxLength(1224)),
            ("short of its minimum", ViolationKind::MinLength(1)),
        ] {
            let answered = resource_arn_refusal(&[Violation {
                path: RESOURCE_ARN_PATH.to_string(),
                kind,
                value: Some("a value".to_string()),
                sensitive: false,
            }]);
            assert!(
                answered.is_none(),
                "case {case:?}: must keep the framework's envelope, got {answered:?}"
            );
        }
    }
}
