// SPDX-License-Identifier: CC0-1.0

//! The operation a request ADDRESSED when the REST route lookup matched it to no operation at
//! all, only because a query parameter that route's operation declares `@required` is absent.
//!
//! # The rule
//!
//! A request whose METHOD and PATH are the ones an operation of this service binds IS that
//! operation's request. A parameter that operation requires and the request does not carry is a
//! statement about the REQUEST — refused as this service refuses any absent member, naming it
//! (`Value null at '<member>' …`, under the 400 its model declares) — and never a report that
//! the operation is not served at all. A caller told "this operation is not implemented"
//! concludes the API is unavailable instead of adding the parameter it forgot.
//!
//! # Why it has to be answered here
//!
//! Every `@required` `@httpQuery` / `@httpHeader` member is part of the ROUTE the framework
//! matches, so a candidate route whose required binding the request does not carry is not
//! selected at all (`route_lookup`, `vendor/smithy-schema-server/src/rest_xml.rs`, which this
//! model's `restJson1` protocol routes through). That rule exists to tell SEVERAL operations
//! apart on one method and URI template by the shape of the request; this service binds exactly
//! one operation per route, so for it the same rule can only ever SUBTRACT — and with no route
//! selected the request falls to the unknown-operation tail, which a REST envelope renders as
//! HTTP 501, the claim that nobody has written the operation yet ([`crate::scaffolded`]) and a
//! class an SDK retry policy keeps retrying.
//!
//! [`addressed_route`] names the operation such a request addressed, so the walk ahead of the
//! handler states the refusal about the member. It is consulted ONLY where the protocol's own
//! routing key resolved nothing ([`super::EmulatedService::override_operation`]), so every
//! request that routes today routes exactly as it did, and a path this service binds no route
//! for still gets the framework's own routing failure.
//!
//! # Nothing about a route is written down here
//!
//! Which requests an operation addresses is read off that operation's own generated input
//! schema — which carries its `@http` method and URI pattern — by the shared reader every
//! service with such a route uses ([`::service_common::addresses_modeled_http_route`]), and the
//! operation is then taken under its own `Operation::NAME`, so this layer and the table it is
//! taken from cannot disagree about which requests the table already resolves.

use aws_smithy_schema::Schema;
use smithy_server_runtime::Operation;

/// The operations of this service whose model binds a `@required` member to the query string,
/// as `(the operation's name, its generated input schema)`.
///
/// Source: the model. `smithy_query(query="shape",
/// shape="UntagResourceRequest,ListAccessPointsRequest")` reports a member that is both
/// `required` and carries `httpQuery` on each of them — `tagKeys` and `fileSystemId` — and
/// `smithy_query(query="digest")` none on any other operation of this model, no operation of
/// which requires a header-bound member either. A member carrying a modelled `@default` is NOT
/// `@required` and so is not in this class: the request walk fills such a member in, and the
/// route it belongs to resolves without it already.
///
/// The row holds no method, no URI pattern and no parameter name: those come off the schema and
/// out of the routing table, so an entry cannot fall out of step with the model. An operation
/// the model adds to this class is one row.
const ROUTES_WITH_A_REQUIRED_PARAMETER: &[(&str, &Schema)] = &[
    (
        <crate::ops::list_access_points::ListAccessPoints<()> as Operation>::NAME,
        <crate::ops::list_access_points::ListAccessPoints<()> as Operation>::INPUT_SCHEMA,
    ),
    (
        <crate::ops::untag_resource::UntagResource<()> as Operation>::NAME,
        <crate::ops::untag_resource::UntagResource<()> as Operation>::INPUT_SCHEMA,
    ),
];

/// The name of the operation `req` addressed, for a route of
/// [`ROUTES_WITH_A_REQUIRED_PARAMETER`]; `None` for every other request, which keeps the answer
/// it already had.
///
/// The name, rather than the operation itself, because the caller takes the operation from its
/// own table under it: a request this names is served by the same instance — over the same
/// shared engine, declaring the same auth schemes, wrapped in the same layer — the table would
/// have served had the request carried the member.
pub(super) fn addressed_route(req: &aws_smithy_runtime_api::http::Request) -> Option<&'static str> {
    ROUTES_WITH_A_REQUIRED_PARAMETER
        .iter()
        .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))
        .map(|(operation, _)| *operation)
}

#[cfg(test)]
mod tests {
    use aws_smithy_runtime_api::http::Request as RtRequest;
    use aws_smithy_types::body::SdkBody;

    use super::*;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// RULE: the route is read off the model, so exactly the method and the path shape each
    /// `@http` trait binds are addressed — whatever the query string, and no other method,
    /// depth or path.
    ///
    /// The rows differ along what the rule generalises over: the route (a bare path, one path
    /// label), the query string (absent, the required parameter present, another parameter
    /// alone), the method, the request-target form, and a path of the right shape that names
    /// another route.
    #[test]
    fn only_the_modelled_method_and_path_of_a_route_are_addressed() {
        // (case, method, uri, the operation expected)
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "the access-point listing with no query string",
                "GET",
                "/access-points",
                Some("ListAccessPoints"),
            ),
            (
                "the same listing carrying the file system it requires",
                "GET",
                "/access-points?fileSystemId=fs-0123456789abcdef0",
                Some("ListAccessPoints"),
            ),
            (
                "the same listing carrying only another parameter",
                "GET",
                "/access-points?maxResults=5",
                Some("ListAccessPoints"),
            ),
            (
                "an absolute-form request target, the form an AWS SDK sends",
                "GET",
                "https://s3files.eu-west-2.amazonaws.com/access-points",
                Some("ListAccessPoints"),
            ),
            (
                "a tag removal, addressed by a label",
                "DELETE",
                "/resource-tags/fs-0123456789abcdef0",
                Some("UntagResource"),
            ),
            (
                "a tag removal whose label is a percent-encoded ARN",
                "DELETE",
                "/resource-tags/arn%3Aaws%3As3files%3Aeu-west-2%3A000000000000%3Afile-system%2Ffs-0123456789abcdef0",
                Some("UntagResource"),
            ),
            // Negative rows: a request that addresses no route of this class keeps the answer
            // it already had, so the rule cannot turn every unrouted request into a refusal.
            (
                "the listing's path under another method",
                "PATCH",
                "/access-points",
                None,
            ),
            (
                "the tag route's path under another method",
                "PATCH",
                "/resource-tags/fs-0123456789abcdef0",
                None,
            ),
            (
                "a sibling route of this model that requires no parameter",
                "GET",
                "/file-systems",
                None,
            ),
            (
                "a segment past the tag route's path",
                "DELETE",
                "/resource-tags/fs-0123456789abcdef0/extra",
                None,
            ),
            (
                "the collection the tag route addresses one resource of",
                "DELETE",
                "/resource-tags",
                None,
            ),
            ("the root path", "GET", "/", None),
        ];

        for (case, method, uri, expected) in rows {
            let named = addressed_route(&request(method, uri));
            assert_eq!(
                named, *expected,
                "case {case:?} ({method} {uri}): expected the operation {expected:?}, got \
                 {named:?}"
            );
        }
    }
}
