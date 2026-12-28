// SPDX-License-Identifier: CC0-1.0

//! The operation a request ADDRESSED when the REST route lookup matched it to no operation at
//! all, only because a query parameter that route's operation declares `@required` is absent.
//!
//! # The rule
//!
//! A request whose METHOD and PATH are the ones an operation of this service binds IS that
//! operation's request. A parameter that operation requires and the request does not carry is a
//! statement about the REQUEST — refused as this endpoint refuses any absent member, naming it
//! (`crate::state::sse_surface_refusal` for the SSE-connect surface, the clause envelope
//! elsewhere) — and never a report that the operation is not served at all. A caller told "this
//! operation is not implemented" concludes the API is unavailable instead of adding the parameter
//! it forgot.
//!
//! # Why it has to be answered here
//!
//! Every `@required` `@httpQuery` / `@httpHeader` member is part of the ROUTE the framework
//! matches, so a candidate route whose required binding the request does not carry is not selected
//! at all (`route_lookup`, `vendor/smithy-schema-server/src/rest_xml.rs`, which this model's
//! `restJson1` protocol routes through). That rule exists to tell SEVERAL operations apart on one
//! method and URI template by the shape of the request; this endpoint binds exactly one operation
//! per route, so for it the same rule can only ever SUBTRACT — and with no route selected the
//! request falls to the unknown-operation tail, which a REST envelope renders as HTTP 501, the
//! claim that nobody has written the operation yet ([`crate::scaffolded`], whose own doc says that
//! claim must not answer a bad request) and a class an SDK retry policy keeps retrying.
//!
//! [`addressed_route`] names the operation such a request addressed, so the centralized request
//! walk ahead of the handler states the refusal about the member. It is consulted ONLY where the
//! protocol's own routing key resolved nothing ([`super::named_operation`]), so every request that
//! routes today routes exactly as it did, and a path this endpoint binds no route for still gets
//! the framework's own routing failure.
//!
//! # Nothing about a route is written down here
//!
//! Which requests an operation addresses is read off that operation's own generated input schema —
//! which carries its `@http` method and URI pattern — by the shared reader every service with such
//! a route uses ([`::service_common::addresses_modeled_http_route`]), and the operation is then
//! taken from the generated routing table under its own `Operation::NAME`, so this layer and that
//! table cannot disagree about which requests the table already resolves.

use aws_smithy_schema::Schema;
use smithy_server_runtime::Operation;

/// The operations of this service whose model binds a `@required` member to the query string, as
/// `(the operation's name, its generated input schema)`.
///
/// Source: the model. `smithy_query(query="operation",
/// operation="DisassociateLink,ListContextChanges,ListSSERegions,UntagResource")` reports a member
/// that is both `required` and carries `httpQuery` on each of them — `deviceId` and `linkId`,
/// `fromVersionId`, `sseVendor` and `tagKeys` — and on no other operation of this model, which no
/// operation of it requires a header-bound member either. A member carrying a modelled `@default`
/// is NOT `@required` and so is not in this class: the request walk fills such a member in, and
/// the route it belongs to resolves without it already.
///
/// The row holds no method, no URI pattern and no parameter name: those come off the schema and
/// out of the routing table, so an entry cannot fall out of step with the model. An operation the
/// model adds to this class is one row.
const ROUTES_WITH_A_REQUIRED_PARAMETER: &[(&str, &Schema)] = &[
    (
        <crate::ops::disassociate_link::DisassociateLink<()> as Operation>::NAME,
        <crate::ops::disassociate_link::DisassociateLink<()> as Operation>::INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_context_changes::ListContextChanges<()> as Operation>::NAME,
        <crate::ops::list_context_changes::ListContextChanges<()> as Operation>::INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_sse_regions::ListSSERegions<()> as Operation>::NAME,
        <crate::ops::list_sse_regions::ListSSERegions<()> as Operation>::INPUT_SCHEMA,
    ),
    (
        <crate::ops::untag_resource::UntagResource<()> as Operation>::NAME,
        <crate::ops::untag_resource::UntagResource<()> as Operation>::INPUT_SCHEMA,
    ),
];

/// The name of the operation `req` addressed, for a route of
/// [`ROUTES_WITH_A_REQUIRED_PARAMETER`]; `None` for every other request, which keeps the answer it
/// already had.
///
/// The name, rather than the operation itself, because it is also the key the service's answer
/// seam resolves a listing's page-size front under ([`super::page_size_bounds`]): the caller takes
/// the operation from the generated routing table under it, so a request this names is served by
/// the same instance — over the same shared engine, declaring the same auth schemes — the table
/// would have served had the request carried the member.
pub(super) fn addressed_route(req: &aws_smithy_runtime_api::http::Request) -> Option<&'static str> {
    ROUTES_WITH_A_REQUIRED_PARAMETER
        .iter()
        .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))
        .map(|(operation, _)| *operation)
}

#[cfg(test)]
mod tests {
    use ::std::sync::Arc;

    use ::serde_json::Value;
    use ::smithy_server_runtime::MultiServiceRouter;
    use aws_smithy_runtime_api::http::Request as RtRequest;
    use aws_smithy_types::body::SdkBody;

    use super::*;

    /// The endpoint host, which is what routes a request to this service.
    const HOST: &str = "networkmanager.us-west-2.amazonaws.com";

    /// The status a refusal about an absent member is answered under: the one every client-input
    /// error of this service declares (`smithy_query(query="shape",shape="ValidationException")`).
    const REFUSED: u16 = 400;

    /// The status the framework answers a request it can place on NO operation of this endpoint
    /// with, which is what a request naming one of these routes must NOT be answered with.
    const UNROUTABLE: u16 = 501;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// RULE: the route is read off the model, so exactly the method and the path shape each
    /// `@http` trait binds are addressed — whatever the query string, and no other method, depth
    /// or path.
    ///
    /// The rows differ along what the rule generalises over: the route (a bare path, one path
    /// label, a label between two literals), the query string (absent, the required parameter
    /// present, another parameter alone), the method, the request-target form, and a path of the
    /// right shape that names another route.
    #[test]
    fn only_the_modelled_method_and_path_of_a_route_are_addressed() {
        // (case, method, uri, the operation expected)
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "the Region listing with no query string",
                "GET",
                "/sse-regions",
                Some("ListSSERegions"),
            ),
            (
                "the same listing carrying the vendor it requires",
                "GET",
                "/sse-regions?sseVendor=example",
                Some("ListSSERegions"),
            ),
            (
                "the same listing carrying only another parameter",
                "GET",
                "/sse-regions?maxResults=5",
                Some("ListSSERegions"),
            ),
            (
                "an absolute-form request target, the form an AWS SDK sends",
                "GET",
                "https://localhost:9297/sse-regions",
                Some("ListSSERegions"),
            ),
            (
                "a context store's changes, addressed by a label",
                "GET",
                "/context-stores/context-store-0123456789abcdef0/context-changes",
                Some("ListContextChanges"),
            ),
            (
                "a link association removal, addressed by a label",
                "DELETE",
                "/global-networks/global-network-0123456789abcdef0/link-associations",
                Some("DisassociateLink"),
            ),
            (
                "a tag removal, addressed by a label",
                "DELETE",
                "/tags/arn%3Aaws%3Anetworkmanager%3A%3A111122223333%3Aglobal-network",
                Some("UntagResource"),
            ),
            // Negative rows: a request that addresses no route of this class keeps the answer it
            // already had, so the rule cannot turn every unrouted request into a refusal.
            (
                "the Region listing's path under another method",
                "POST",
                "/sse-regions",
                None,
            ),
            (
                "a sibling route of this model that requires no parameter",
                "GET",
                "/sse-connects",
                None,
            ),
            (
                "a segment past the Region listing's path",
                "GET",
                "/sse-regions/example",
                None,
            ),
            (
                "the collection the tag route addresses one resource of",
                "DELETE",
                "/tags",
                None,
            ),
            (
                "a context store's contexts rather than its changes",
                "GET",
                "/context-stores/context-store-0123456789abcdef0/contexts",
                None,
            ),
        ];

        for (case, method, uri, expected) in rows {
            let named = addressed_route(&request(method, uri));
            assert_eq!(
                named, *expected,
                "case {case:?} ({method} {uri}): expected the operation {expected:?}, got {named:?}"
            );
        }
    }

    /// This service behind the production dispatch.
    fn router() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// What one call through the router answered: the status and the body.
    async fn call(router: &MultiServiceRouter, method: &str, uri: &str) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", HOST)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::new())
            .expect("the request must build");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The text `answered` states, under either member an error body of this endpoint carries it
    /// in.
    fn stated(answered: &Value) -> String {
        answered
            .get("Message")
            .or_else(|| answered.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// RULE: driven through the production dispatch, a request whose method and path name a route
    /// of this endpoint is refused about the PARAMETER it left out — the client-input status, with
    /// the refusal this endpoint words for an absent member of that operation — and never answered
    /// as a call this emulator does not serve.
    ///
    /// One row per operation of [`ROUTES_WITH_A_REQUIRED_PARAMETER`], so the rule is checked over
    /// the whole class rather than over the one route the recorded calls exercise: the rows differ
    /// along the method, the number of path labels, the number of parameters the route requires,
    /// and which surface words the refusal.
    #[tokio::test]
    async fn a_route_whose_required_parameter_is_absent_is_refused_about_the_member() {
        let router = router();
        // (case, method, uri, the sentences the refusal must state)
        let rows: &[(&str, &str, &str, &[&str])] = &[
            (
                "the Region listing, which requires the vendor it lists for",
                "GET",
                "/sse-regions",
                // The SSE-connect surface words its own refusal of an absent parameter.
                &["The request must include the SseVendor parameter. Add the required parameter \
                   and retry the request."],
            ),
            (
                "a context store's changes, which require the version to read from",
                "GET",
                "/context-stores/context-store-0123456789abcdef0/context-changes",
                // Every other surface keeps the clause envelope, whose count states that the walk
                // reports the ONE member it stopped at.
                &["1 validation error detected: Value null at 'fromVersionId' failed to satisfy \
                   constraint: Member must not be null"],
            ),
            (
                "a link association removal, which requires the device and the link",
                "DELETE",
                "/global-networks/global-network-0123456789abcdef0/link-associations",
                // Two parameters are required and neither was carried; the walk stops at the
                // first, so the one clause names it.
                &[
                    "1 validation error detected: Value null at 'deviceId' failed to satisfy \
                     constraint: Member must not be null",
                ],
            ),
            (
                "a tag removal, which requires the keys to remove",
                "DELETE",
                "/tags/arn%3Aaws%3Anetworkmanager%3A%3A111122223333%3Aglobal-network%2Fx",
                &["1 validation error detected: Value null at 'tagKeys' failed to satisfy \
                   constraint: Member must not be null"],
            ),
        ];

        for (case, method, uri, sentences) in rows {
            let (status, answered) = call(&router, method, uri).await;
            assert_ne!(
                status, UNROUTABLE,
                "case {case:?}: the request line names this route, so it must not be answered as \
                 an unserved call, got {answered}"
            );
            assert_eq!(
                status, REFUSED,
                "case {case:?}: expected HTTP {REFUSED} about the absent parameter, got {status} \
                 with {answered}"
            );
            let reported = stated(&answered);
            for sentence in *sentences {
                assert!(
                    reported.contains(sentence),
                    "case {case:?}: expected the refusal to state {sentence:?}, got {reported:?}"
                );
            }
        }
    }
}
