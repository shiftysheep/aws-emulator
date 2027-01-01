// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-pricing-awspricelistservice` service: how it claims requests and how it words the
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
//! Beside those seams, [`authorization`] holds the IAM decision every operation of this
//! service takes before it reads the catalog: whether the calling principal's identity-based
//! policies allow `pricing:<OperationName>`. It lives here, once, rather than in the
//! handlers — each of them only asks it — because authorization is a property of the REQUEST
//! rather than of any one operation.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

pub mod authorization;
mod enum_value_set;
mod error_message_member;
pub mod price_list_file;
mod stated_error_bodies;

pub use enum_value_set::enumerated_value_refusal;

/// The error code this service answers an input-constraint violation with.
///
/// The Price List API models `InvalidParameterException` (HTTP 400, "One or more
/// parameters had an invalid value") as a common error on every operation and models
/// NO `ValidationException` shape at all, so that is the only code a client written
/// against this API can catch for a bad input. Restated here because
/// `override_refusal` replaces the code and the message together.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The `com-amazonaws-pricing-awspricelistservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The surface that answers at the addresses `GetPriceListFileUrl` publishes: the
    /// published offer-file tree, served at this service's own endpoint
    /// ([`price_list_file`]). An operation rather than a routing-error answer, so the
    /// framework is told it is served unsigned and its render runs off the async runtime.
    price_list_files: price_list_file::PriceListFileDownload,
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
            price_list_files: price_list_file::PriceListFileDownload::new(Arc::clone(&engine)),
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
        if let Some(key) = smithy_server_runtime::resolve_route_key(parts) {
            if key == self.entry.identity().signing_name() {
                return true;
            }
        }
        // And a fetch of the published offer-file tree, which is where the Price List API
        // serves the files `GetPriceListFileUrl` hands out the addresses of. Such a fetch
        // carries no credential and names no modelled operation — it is made by whatever
        // client, browser or probe holds the URL — so no routing key of this awsJson
        // service resolves for it, and without this claim the router answers
        // `404 UnknownService` for an address this very service published. See
        // [`price_list_file`].
        price_list_file::claimed(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The one address this service serves that no modelled operation describes: a
        // price-list FILE of the published offer-file tree, whose URL `GetPriceListFileUrl`
        // hands its caller. Served here, as an operation, rather than out of the
        // routing-error seam, for two reasons: the framework is TOLD the surface is served
        // unsigned (`auth_schemes` answers the empty set, which is how AWS serves these bulk
        // files) instead of being bypassed, and an operation's `run` is async, so the render
        // runs on a blocking worker rather than on the async runtime. Only a path the catalog
        // PUBLISHES is accepted, and a target carrying a dot segment is refused, both decided
        // before the request is routed here ([`price_list_file`]).
        if self.price_list_files.serves(req) {
            return Some(&self.price_list_files);
        }
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped so that every error body
        // reports its text in the member this model declares ([`error_message_member`]).
        // A key the model does not name resolves to `None` here exactly as it does in the
        // generated table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated_error_bodies.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Every input-constraint violation this API refuses is an
        // `InvalidParameterException` (HTTP 400 — the status the framework would
        // also have answered, so only the code and the wording change): the
        // service models that shape as a common error on every operation and
        // models no `ValidationException` at all, so answering the framework's
        // generic code would hand a client an error its own model cannot name.
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        //
        // The MESSAGE itself is the shared one
        // (`service_common::validation_message::aws_validation_refusal`): the same
        // `<N> validation error(s) detected: ` envelope over the same clauses, with the
        // rendering AWS words differently from the framework applied — a `@pattern`
        // requirement quoted WITHOUT the pair of anchors a whole-value pattern wraps it
        // in. The CHECK still runs the model's pattern as written; only the quoting
        // changes. Only the CODE is this service's, so the two cannot drift. That one call
        // also decides WHICH refusals are restated — it answers `None` for anything that is
        // not a constraint refusal — so the only guard spelled here is the destructuring the
        // restatement below needs, which declines exactly what that call declines.
        //
        // The VALUE half of a clause is restored before this seam is reached, around the
        // operation ([`super::stated_error_bodies`]), so the value a clause carries is the one
        // the request sent — which is what lets the enumerated screen below tell the service's
        // own validator's refusal from the API's. What cannot be recovered here is what that
        // restoration does not reach: a collection the framework summarised by its SIZE.
        //
        // The one refusal NOT worded through that call is the second screen an ENUMERATED
        // member carries: a value the service's own request validator ADMITS and the API does
        // not publish is refused by the API's own parameter validation, in its own sentence
        // rather than in a constraint clause ([`enum_value_set`], which holds both sets and
        // the parameter the API names the member by). A value outside the stated set is the
        // boundary's own refusal and keeps the envelope below, with that stated set quoted in
        // it. Answered first, because it replaces the whole sentence rather than a clause
        // inside it.
        //
        // The ORDER the clauses of ONE member are stated in is this service's as well, and
        // it is not the order the walk collected them in: the EXPRESSION a value had to
        // match is stated ahead of every other requirement of the same member, because the
        // expression is the shape of the value and a length bound is a bound ON that shape.
        // Members stay where the walk found them. That derivation is the shared one
        // (`service_common::validation_message::in_pattern_first_order`); only the choice of
        // it is this service's, and nothing but the order changes — each clause, its member
        // path and its requirement stay the framework's.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        if let Some(stated) = violations.iter().find_map(enum_value_set::stated_refusal) {
            return Some(Refused {
                code: INVALID_PARAMETER_EXCEPTION.to_string(),
                message: stated,
            });
        }
        let restated: Vec<smithy_server_runtime::Violation> = violations
            .iter()
            .map(enum_value_set::as_this_service_states_it)
            .collect();
        let stated = Refusal::Invalid(
            ::service_common::validation_message::in_pattern_first_order(&restated)
                .into_iter()
                .cloned()
                .collect(),
        );
        let stated = ::service_common::validation_message::aws_validation_refusal(&stated)?;
        Some(Refused {
            code: INVALID_PARAMETER_EXCEPTION.to_string(),
            message: stated.message,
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
        //
        // A fetch of the published offer-file tree that names no file the catalog publishes
        // reaches here, because `override_operation` accepts only a published path: it is a
        // 404 for that path and nothing else, read with no state touched beyond the
        // published-set check that already declined it ([`price_list_file::refusal`]). Every
        // request that addresses no part of that tree is answered `None`, which keeps the
        // protocol-correct default for this service's envelope.
        self.price_list_files.refusal(req)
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
    use crate::state::OFFER_FILE_TREE_SEGMENT;

    /// This service, over its own seeded catalog.
    fn service() -> EmulatedService<::engine::InMemoryEngine> {
        EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()))
    }

    /// One fetch, as a client holding a published URL sends one: no credential, no target
    /// header, no modelled operation named.
    fn fetch(method: &str, path: &str) -> aws_smithy_runtime_api::http::Request {
        let mut req = aws_smithy_runtime_api::http::Request::new(
            ::aws_smithy_types::body::SdkBody::empty(),
        );
        req.set_uri(path.to_string()).expect("the test URI is valid");
        req.set_method(method).expect("the test method is valid");
        req
    }

    /// One published path of the seeded catalog.
    fn a_published_path() -> String {
        let state = ::engine::InMemoryEngine::new().state::<crate::state::PricingState>();
        let path = state
            .lock()
            .price_lists
            .values()
            .find_map(|record| record.file_paths.values().next().cloned());
        path.expect("the seeded catalog publishes price-list files")
    }

    /// RULE: at THIS boundary — the seams the router actually calls — a fetch is routed to
    /// the file surface only when it names a price-list file the catalog PUBLISHES, and
    /// every other target inside the published tree is refused with 404 rather than served.
    ///
    /// The rows span what the rule generalises over: a published file and the absolute-form
    /// target an HTTP/2 or SDK-built request carries it in, a target carrying a parent
    /// segment, an identifier the catalog publishes nothing for, the tree's own root, and the
    /// modelled control-plane route this awsJson service is called on.
    #[test]
    fn only_a_published_price_list_file_is_routed_to_the_file_surface() {
        let service = service();
        let published = a_published_path();
        // (case, method, target, routed to the file surface, the refusal's status if any)
        let rows: &[(&str, &str, String, bool, Option<u16>)] = &[
            ("a published file", "GET", published.clone(), true, None),
            (
                "a published file, asked what is there",
                "HEAD",
                published.clone(),
                true,
                None,
            ),
            (
                "the published target in absolute form",
                "GET",
                format!("https://127.0.0.1:9297{published}"),
                true,
                None,
            ),
            (
                "a parent segment reaching the published file",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/..{published}"),
                false,
                None,
            ),
            (
                "an identifier the catalog publishes nothing for",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/aws/AmazonEC2/nope/us-east-1/index.json"),
                false,
                Some(404),
            ),
            (
                "the tree's own root",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}"),
                false,
                Some(404),
            ),
            (
                "a published file, written to",
                "PUT",
                published.clone(),
                false,
                None,
            ),
            ("the modelled control-plane route", "POST", "/".to_string(), false, None),
        ];
        for (case, method, target, routed, refusal_status) in rows {
            let request = fetch(method, target);
            let served = Service::override_operation(&service, &request).is_some();
            assert_eq!(
                served, *routed,
                "case {case:?}: expected {method} {target} to be routed to the file \
                 surface: {routed:?}, got {served:?}"
            );
            let refused = Service::override_routing_error(&service, &request)
                .map(|response| response.status().as_u16());
            assert_eq!(
                refused, *refusal_status,
                "case {case:?}: expected the refusal {refusal_status:?}, got {refused:?}"
            );
        }
    }

    /// RULE: the file surface is the one surface of this service served unsigned, which is
    /// how AWS serves the price-list bulk files; every modelled operation keeps the auth
    /// schemes its model declares, so the claim cannot leak to the control plane.
    #[test]
    fn only_the_file_surface_is_served_unsigned() {
        let service = service();
        let published = a_published_path();
        let file = Service::override_operation(&service, &fetch("GET", &published))
            .expect("a published file is routed to the file surface");
        assert_eq!(
            file.auth_schemes(),
            Some(&[] as &[&str]),
            "the published file surface must declare itself served unsigned"
        );
        // A modelled call of this service, resolved through the very same seam.
        let mut call = aws_smithy_runtime_api::http::Request::new(
            ::aws_smithy_types::body::SdkBody::from("{}"),
        );
        call.set_uri("/").expect("the test URI is valid");
        call.set_method("POST").expect("the test method is valid");
        call.headers_mut()
            .insert("x-amz-target", "AWSPriceListService.DescribeServices");
        let modelled = Service::override_operation(&service, &call)
            .expect("a modelled target resolves to its operation");
        assert_ne!(
            modelled.auth_schemes(),
            Some(&[] as &[&str]),
            "a modelled operation must not declare itself served unsigned: the framework \
             skips authentication only for the EMPTY set, so a wrapper answering `None` \
             (deferring to the schemes its model declares) is the correct non-unsigned answer \
             and the empty set is the only wrong one"
        );
    }
}
