// SPDX-License-Identifier: CC0-1.0

//! The operation a request ADDRESSED when the REST route lookup matched it to no operation
//! at all, only because a `@required` query-bound member of that route is absent.
//!
//! RULE: a request whose method and path are the ones an operation of this service binds IS
//! that operation's request. A member that operation requires in the query string and the
//! request does not carry is a statement about the REQUEST — this service's modelled
//! `ValidationException` (HTTP 400) naming the absent member, exactly as a required member
//! absent from a BODY is already answered — and never a report that the operation is not
//! implemented.
//!
//! WHY it has to be answered here: every `@required` `@httpQuery` / `@httpHeader` member is
//! part of the ROUTE the framework matches, so a candidate route whose required binding the
//! request does not carry is not selected at all (`route_lookup`,
//! `vendor/smithy-schema-server/src/rest_xml.rs`, which this model's `restJson1` protocol
//! routes through). That rule exists to tell several operations apart on ONE method + URI
//! template by the shape of the request; it picks BETWEEN operations and cannot un-name the
//! only operation a route has. With no route selected the request falls to the
//! unknown-operation tail, which for a REST envelope is HTTP 501 `NotImplemented` — the
//! claim that nobody has written the operation yet ([`crate::scaffolded`], whose doc says
//! that claim must not answer a bad request), and a class an SDK retry policy keeps
//! retrying.
//!
//! Naming the operation from [`smithy_server_runtime::Service::override_operation`] hands
//! such a request to the operation it addressed, so the centralized request walk's own
//! boundary refuses it: the generated input carries the model's `@required` members as
//! non-optional fields, so the codec that cannot build one reports the member it stopped at
//! and this service words it in its own envelope (HTTP 400, `ValidationException`,
//! `1 validation error detected: Value at '<member>' failed to satisfy constraint: Member
//! must not be null` — see [`super::validation_message`]). The handler never runs, so a
//! refused request writes nothing.
//!
//! NOTHING about a route is written down here. Which requests an operation addresses is read
//! off that operation's own generated input schema — which carries its `@http` method and
//! URI pattern — by the shared reader every service with such a route uses
//! ([`::service_common::addresses_modeled_http_route`]), and the operation is then taken
//! from the generated routing table under its own `Operation::NAME`, so this layer and that
//! table cannot disagree about which requests the table already resolves.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::Schema;
use smithy_server_runtime::{ErasedOperation, ErasedServiceDefinition, Operation};

/// The operations of this service whose model binds a `@required` member to the query
/// string, as `(the operation's name, its generated input schema)`.
///
/// Source: the model. `smithy_query(query="operation",
/// operation="BatchGetAttributesMetadata,DeleteTimeSeriesDataPoints,GetTimeSeriesDataPoint,
/// ListDataSources,ListDomainUnitsForParent,ListEnvironments,ListNotebookRuns,ListNotebooks,
/// ListNotifications,ListPolicyGrants,ListTimeSeriesDataPoints,UntagResource")` reports a
/// member that is both `required` and carries `httpQuery` on each of them; no operation of
/// this model requires a header-bound member. The crate's own suite walks the model for this
/// class and fails on an operation missing from these rows, so the model is what keeps the
/// list whole. A member carrying a modelled `@default` is NOT `@required` and so is not in
/// this class: the request walk fills such a member in, and the route it belongs to resolves
/// without it already.
///
/// The row holds no method, no URI pattern and no parameter name: those come off the schema
/// and out of the routing table, so an entry cannot fall out of step with the model. An
/// operation the model adds to this class is one row.
const ROUTES_WITH_REQUIRED_QUERY: &[(&str, &Schema)] = &[
    (
        <crate::ops::batch_get_attributes_metadata::BatchGetAttributesMetadata<()> as Operation>::NAME,
        crate::ops::types::BATCH_GET_ATTRIBUTES_METADATA_INPUT_SCHEMA,
    ),
    (
        <crate::ops::delete_time_series_data_points::DeleteTimeSeriesDataPoints<()> as Operation>::NAME,
        crate::ops::types::DELETE_TIME_SERIES_DATA_POINTS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::get_time_series_data_point::GetTimeSeriesDataPoint<()> as Operation>::NAME,
        crate::ops::types::GET_TIME_SERIES_DATA_POINT_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_data_sources::ListDataSources<()> as Operation>::NAME,
        crate::ops::types::LIST_DATA_SOURCES_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_domain_units_for_parent::ListDomainUnitsForParent<()> as Operation>::NAME,
        crate::ops::types::LIST_DOMAIN_UNITS_FOR_PARENT_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_environments::ListEnvironments<()> as Operation>::NAME,
        crate::ops::types::LIST_ENVIRONMENTS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_notebook_runs::ListNotebookRuns<()> as Operation>::NAME,
        crate::ops::types::LIST_NOTEBOOK_RUNS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_notebooks::ListNotebooks<()> as Operation>::NAME,
        crate::ops::types::LIST_NOTEBOOKS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_notifications::ListNotifications<()> as Operation>::NAME,
        crate::ops::types::LIST_NOTIFICATIONS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_policy_grants::ListPolicyGrants<()> as Operation>::NAME,
        crate::ops::types::LIST_POLICY_GRANTS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_time_series_data_points::ListTimeSeriesDataPoints<()> as Operation>::NAME,
        crate::ops::types::LIST_TIME_SERIES_DATA_POINTS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::untag_resource::UntagResource<()> as Operation>::NAME,
        crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ),
];

/// The operation `req` addressed, taken from the generated routing table — or `None` for
/// every other request, which keeps the answer it already had.
///
/// Asked from [`smithy_server_runtime::Service::override_operation`]. The routing key is
/// consulted FIRST and a request it names an operation for is left alone, so nothing that
/// routes today routes differently: this reads only the requests that would otherwise be
/// answered as naming no operation at all. The operation comes out of the table, so it is
/// the same instance — over the same shared engine, declaring the same auth schemes — the
/// table would have served had the request carried the member.
///
/// That first check is made here as well as by the caller on purpose: it is the rule this
/// module states, so the module answers correctly whichever seam asks it, and it is reached
/// only on a request the caller already found no route for — never on one the table
/// resolves.
pub(crate) fn addressed_route<'a>(
    definition: &'a dyn ErasedServiceDefinition,
    req: &RtRequest,
) -> Option<&'a dyn ErasedOperation> {
    if definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .is_ok()
    {
        return None;
    }
    let (operation, _) = ROUTES_WITH_REQUIRED_QUERY
        .iter()
        .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))?;
    definition.routing_table().get(operation)
}

/// The operations [`addressed_route`] can name, for the suite that checks this list against
/// the model.
pub fn operations_with_required_query() -> impl Iterator<Item = &'static str> {
    ROUTES_WITH_REQUIRED_QUERY.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// Whether `req` addresses the route of one operation of the table — the question
    /// [`addressed_route`] asks once the routing key has named nothing.
    fn addresses_a_required_query_route(req: &RtRequest) -> bool {
        ROUTES_WITH_REQUIRED_QUERY
            .iter()
            .any(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))
    }

    /// RULE: the route is read off the model, so exactly the method and the path shape each
    /// `@http` trait binds are addressed — whatever the query string, and no other method,
    /// depth or path.
    #[test]
    fn only_the_modelled_method_and_path_of_a_route_are_addressed() {
        for (case, method, uri, expected) in [
            (
                "the data source listing with no query string",
                "GET",
                "/v2/domains/dzd_one/data-sources",
                true,
            ),
            (
                "the data source listing carrying its required parameter",
                "GET",
                "/v2/domains/dzd_one/data-sources?projectIdentifier=aproject",
                true,
            ),
            (
                "an absolute-form request target, the form an AWS SDK sends",
                "GET",
                "https://localhost:9297/v2/domains/dzd_one/data-sources",
                true,
            ),
            (
                "a route of another plane of this model",
                "GET",
                "/v2/domains/dzd_one/notebooks",
                true,
            ),
            (
                "a route whose path carries several labels",
                "GET",
                "/v2/domains/dzd_one/entities/ASSET/anasset/time-series-data-points",
                true,
            ),
            (
                "the deleter of that same path, a route of its own",
                "DELETE",
                "/v2/domains/dzd_one/entities/ASSET/anasset/time-series-data-points",
                true,
            ),
            ("a labelled route outside the domain plane", "DELETE", "/tags/an-arn", true),
            // Negative rows: a request that addresses no route of this class keeps the
            // answer it already had, so the rule cannot turn every unrouted request into a
            // refusal.
            (
                "the writer of the data source route's path",
                "POST",
                "/v2/domains/dzd_one/data-sources",
                false,
            ),
            (
                "a path no route of this model binds",
                "GET",
                "/v2/domains/dzd_one/data-source",
                false,
            ),
            (
                "a segment past the data source listing's path",
                "GET",
                "/v2/domains/dzd_one/data-sources/asource",
                false,
            ),
            ("the collection path with no label", "DELETE", "/tags", false),
            (
                "a route of this model that requires no query-bound member",
                "GET",
                "/v2/domains/dzd_one/projects",
                false,
            ),
        ] {
            let addressed = addresses_a_required_query_route(&request(method, uri));
            assert_eq!(
                addressed, expected,
                "case {case:?} ({method} {uri}): expected addressed={expected}, got {addressed}"
            );
        }
    }
}
