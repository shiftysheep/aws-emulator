// SPDX-License-Identifier: CC0-1.0

//! The GATEWAY ROUTES an ECS service holds over a gateway, driven end to end over HTTP: the
//! `CreateService`/`UpdateService` that declares the service's gateway CONNECTOR, the
//! `AssociateGatewayWithCluster` that puts the gateway in front of its cluster, and the
//! `ListGatewayRoutes` that reads what they wrote back.
//!
//! The rule under test: a gateway route is not a resource a call of its own creates — it is the
//! relation between a service's gateway connector and a gateway its cluster is associated with
//! (`GatewayRoute`: "the association between a service and a gateway and the service-specific
//! infrastructure that the gateway manages"), so one exists for every
//! `(gateway whose ingress path the connector applies to, service, connector port name)` triple
//! the state holds, and for no other, and `ListGatewayRoutes` reports exactly those — filtered by
//! each member it documents and cut into pages.
//!
//! The cases:
//!
//! 1. The routes the state owes exist, each reporting the gateway, the cluster, the service and
//!    the port it relates, and each reaching the status a created route settles in
//!    (`GatewayRouteStatus$ACTIVE`: "The gateway route is active and routing traffic"). A
//!    connector that filters the ingress paths it applies to
//!    (`GatewayConnectorFilters$accessTypes`) holds routes on those gateways only, a service that
//!    declares no connector holds none, and a service whose cluster is associated with no gateway
//!    holds none either. The connector itself is read back through `DescribeServiceRevisions`.
//! 2. The listing filters by gateway, cluster, service, `serviceContainerPortName` and status —
//!    each reference in both documented forms, since "a service name isn't necessarily unique and
//!    can match multiple services" while a service ARN names one.
//! 3. The listing pages: `maxResults` 1 walks every route one at a time and the token of the last
//!    page is absent.
//! 4. A route goes when what it is derived from goes: the connector taken off a service, and the
//!    disassociation of the gateway from the cluster.
//! 5. A request this listing cannot act on is refused with the modelled error of its class: a
//!    gateway filter naming a gateway this account holds none of, a page size outside the range
//!    the member documents, and a cursor this listing never minted.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so nothing reaches into the state struct and a response that is not computed from
//! persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, refusal, service, string,
    ACCOUNT, SIGNED_REGION,
};
use crate::express_gateway_services::infrastructure_role;

/// The two `AccessType` values a gateway's ingress path carries, as `Gateway$accessType` reports
/// one: the value is derived from the gateway's scheme, so an `internet-facing` gateway is
/// `PUBLIC` and an `internal` one is `PRIVATE`.
const PUBLIC: &str = "PUBLIC";
const PRIVATE: &str = "PRIVATE";

/// `GatewayRouteStatus` of a route that is there and carrying traffic, and the status a route the
/// gateway is still creating is in — `GatewayRouteStatus$CREATE_IN_PROGRESS`: "The gateway route
/// is being created."
const ACTIVE: &str = "ACTIVE";
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// A `GatewayRouteStatus` the model publishes that nothing in this emulator puts a route into, so
/// a filter naming it selects no route at all.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The sentences and classes this listing refuses with.
const PAGE_SIZE_OUT_OF_RANGE: &str = "maxResults must be between 1 and 100";
const INVALID_NEXT_TOKEN: &str = "Invalid nextToken";
const CLIENT_EXCEPTION: &str = "ClientException";
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The refusal this surface publishes for a `gateway` reference it resolves no gateway of the
/// account for: one sentence covering both a caller that may not act on the gateway and a gateway
/// that is not there, so a caller cannot probe for gateways it cannot see by spelling names.
const ACCESS_DENIED: &str = "AccessDeniedException";
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";

/// The whole sentence a `service` filter that names several services earns: this listing is of
/// the ACCOUNT, and "because services can span clusters, a service name isn't necessarily
/// unique and can match multiple services", so a bare name singles out none of them.
const AMBIGUOUS_SERVICE_FILTER: &str = "The service identifier is ambiguous; supply a full \
                                        service ARN or a service name together with its cluster";

/// How many characters the id this service mints for a gateway ROUTE carries: the hyphenated form
/// an identifier of this kind is spelled in, which a route's ARN ends with.
const ROUTE_ID_WIDTH: usize = 36;

/// The ARN of one route as the listing reported it, asserted to be of the form this service hands
/// one out in — the ARN of the gateway it is on with the resource type swapped and the route's own
/// id after it, `arn:aws:ecs:<region>:<account>:gateway-route/<gatewayName>/<gatewayId>/<id>` — and
/// handed back whole, so a case compares against the value the service reported rather than one it
/// built.
fn route_arn_of(route: &Value, gateway_arn: &str, case: &str) -> String {
    let arn = string(route, "gatewayRouteArn", case);
    let prefix = format!("{}/", gateway_arn.replace(":gateway/", ":gateway-route/"));
    let id = arn.strip_prefix(&prefix).unwrap_or_default();
    assert!(
        id.len() == ROUTE_ID_WIDTH
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-'),
        "case {case:?}: expected a gateway route ARN of the form {prefix}<{ROUTE_ID_WIDTH}-\
         character id>, got {arn:?}"
    );
    arn
}

/// Create one gateway of `scheme` and answer its ARN.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    scheme: &str,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "scheme": scheme } },
        }),
        case,
    )
    .await;
    string(&created, "gatewayArn", case)
}

/// The second cluster of the environment, as its create names it: a service of that cluster
/// carries the same NAME as one of the main cluster's, so a name alone names neither.
const SECOND_CLUSTER_NAME: &str = "routes-second";

/// The task-definition family every service of these suites runs: one Fargate-capable `awsvpc`
/// revision, so a service may be created under either launch type.
const FAMILY: &str = "routes-family";

/// Register that revision. Its container publishes the ports the connectors below route
/// ingress traffic to: `GatewayConnector$portName` is "the name of the service port that the
/// gateway routes ingress traffic to", and a port is named by a `portMappings` entry of the
/// revision the service deploys.
async fn register_family(router: &MultiServiceRouter, case: &str) {
    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container["portMappings"] = json!([
        { "name": "http", "containerPort": 80, "protocol": "tcp" },
        { "name": "grpc", "containerPort": 50051, "protocol": "tcp" },
    ]);
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
}

/// The connector a service declares: the port the gateway routes ingress traffic to, and the
/// ingress paths it applies to when the row names some.
fn connector(port_name: &str, access_types: Option<&[&str]>) -> Value {
    let mut connector = json!({ "portName": port_name });
    if let Some(access_types) = access_types {
        connector["filters"] = json!({ "accessTypes": access_types });
    }
    connector
}

/// Create one service in `cluster`, with the gateway connectors the row names, and answer its
/// ARN. `desiredCount` is zero, so the create needs no capacity to place anything on: a route is
/// derived from the service's CONFIGURATION rather than from its tasks.
async fn create_service(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    connectors: Option<Value>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": cluster,
        "serviceName": name,
        "taskDefinition": FAMILY,
        "desiredCount": 0,
        "networkConfiguration": awsvpc_network_configuration(),
    });
    if let Some(connectors) = connectors {
        request["gatewayConnectors"] = connectors;
    }
    let created = ok(router, "CreateService", request, case).await;
    string(&created["service"], "serviceArn", case)
}

/// The routes `request` selects, as the listing reports them.
async fn list_routes(router: &MultiServiceRouter, request: Value, case: &str) -> Vec<Value> {
    let body = ok(router, "ListGatewayRoutes", request, case).await;
    list(&body, "gatewayRoutes", case)
}

/// WHICH route one reported entry is, as a case states it: the gateway it is on, the service it
/// routes traffic to and the port it targets — the three facts that identify the relation a route
/// IS, and all a case needs to say which routes it expects.
type RouteTriple = (String, String, String);

/// The `(gatewayArn, serviceArn, serviceContainerPortName)` triple of each reported route, sorted,
/// so a case states the set it expects rather than an order the listing is not asked to hold.
fn triples_of(routes: &[Value], case: &str) -> Vec<RouteTriple> {
    let mut triples: Vec<RouteTriple> = routes
        .iter()
        .map(|route| {
            (
                string(route, "gatewayArn", case),
                string(route, "serviceArn", case),
                string(route, "serviceContainerPortName", case),
            )
        })
        .collect();
    triples.sort();
    triples
}

/// The same triples, built from what the setup created — the ARNs the calls returned rather than
/// values a case assembled.
fn expected<Gateway: AsRef<str>, Service: AsRef<str>>(
    rows: &[(Gateway, Service, &str)],
) -> Vec<RouteTriple> {
    let mut triples: Vec<RouteTriple> = rows
        .iter()
        .map(|(gateway, service, port)| {
            (
                gateway.as_ref().to_string(),
                service.as_ref().to_string(),
                (*port).to_string(),
            )
        })
        .collect();
    triples.sort();
    triples
}

/// The state every case reads: two gateways of opposite access types, three clusters, and the
/// services whose connectors — and whose clusters' associations — decide which routes exist.
struct Environment {
    router: MultiServiceRouter,
    public_gateway: String,
    private_gateway: String,
    cluster: String,
    second_cluster: String,
    idle_cluster: String,
    web: String,
    api: String,
    second_web: String,
}

/// The clusters, gateways and services of [`Environment`], with the associations in place.
///
/// Each cluster is put behind its gateways BEFORE the services that use them are created: a
/// service may only declare a gateway connector in a cluster a gateway whose ingress path the
/// connector applies to is already associated with ("After a cluster is associated with a
/// gateway, services in that cluster can use the gateway for ingress"), which the create of such
/// a service is held to.
async fn environment(case: &str) -> Environment {
    let router = service();
    let cluster = create_cluster(&router, "routes-main", case).await;
    let second_cluster = create_cluster(&router, SECOND_CLUSTER_NAME, case).await;
    let idle_cluster = create_cluster(&router, "routes-idle", case).await;
    let public_gateway = create_gateway(&router, "routes-public", "internet-facing", case).await;
    let private_gateway = create_gateway(&router, "routes-private", "internal", case).await;
    register_family(&router, case).await;

    // The main cluster is behind both gateways; the idle cluster is behind none.
    for gateway in [&public_gateway, &private_gateway] {
        ok(
            &router,
            "AssociateGatewayWithCluster",
            json!({ "gateway": gateway, "cluster": cluster }),
            case,
        )
        .await;
    }

    let web = create_service(
        &router,
        &cluster,
        "web",
        Some(json!([connector("http", None)])),
        case,
    )
    .await;
    let api = create_service(
        &router,
        &cluster,
        "api",
        Some(json!([connector("grpc", Some(&[PRIVATE]))])),
        case,
    )
    .await;
    // A service that declares no connector uses no gateway, however many its cluster is
    // associated with.
    create_service(&router, &cluster, "plain", None, case).await;
    // The same service NAME in another cluster, which is another service with routes of its own
    // — created once that cluster is behind the public gateway.
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": public_gateway, "cluster": second_cluster }),
        case,
    )
    .await;
    let second_web = create_service(
        &router,
        &second_cluster,
        "web",
        Some(json!([connector("http", None)])),
        case,
    )
    .await;
    // And a service in a cluster no gateway is associated with, which declares no connector:
    // there is no ingress path for one to attach to, and a create that declares one there is
    // refused (pinned by the case below).
    create_service(&router, &idle_cluster, "edge", None, case).await;

    Environment {
        router,
        public_gateway,
        private_gateway,
        cluster,
        second_cluster,
        idle_cluster,
        web,
        api,
        second_web,
    }
}

/// Every route the environment owes, as the triples a case compares against.
fn all_routes(env: &Environment) -> Vec<RouteTriple> {
    expected(&[
        (&env.public_gateway, &env.web, "http"),
        (&env.private_gateway, &env.web, "http"),
        (&env.private_gateway, &env.api, "grpc"),
        (&env.public_gateway, &env.second_web, "http"),
    ])
}

/// Wait until every route the listing reports is `ACTIVE`, and answer the routes.
///
/// The gateway creates a route's infrastructure, so a route begins `CREATE_IN_PROGRESS` and
/// reaches `ACTIVE` on the CLOCK: a case waits for that condition rather than for a span
/// ([`poll_until`]).
async fn settled_routes(router: &MultiServiceRouter, request: Value, case: &str) -> Vec<Value> {
    let body = poll_until(
        case,
        "every gateway route to report ACTIVE",
        || ok(router, "ListGatewayRoutes", request.clone(), case),
        |answered| {
            let routes = answered["gatewayRoutes"].as_array().cloned().unwrap_or_default();
            !routes.is_empty()
                && routes
                    .iter()
                    .all(|route| route["status"].as_str() == Some(ACTIVE))
        },
    )
    .await;
    list(&body, "gatewayRoutes", case)
}

#[tokio::test]
async fn a_route_exists_for_each_connector_and_association_and_for_nothing_else() {
    let case = "the routes a connector and an association owe";
    let env = environment(case).await;

    let routes = settled_routes(&env.router, json!({}), case).await;
    assert_eq!(
        triples_of(&routes, case),
        all_routes(&env),
        "case {case:?}: expected one route per connector and covering gateway, got {routes:?}"
    );

    // Each route is a resource of its own, named under the gateway whose ingress path it is on,
    // and every status this listing reports is one the enum publishes.
    let mut route_arns: Vec<String> = Vec::new();
    for route in &routes {
        let gateway = string(route, "gatewayArn", case);
        route_arns.push(route_arn_of(route, &gateway, case));
        let status = string(route, "status", case);
        assert!(
            [ACTIVE, CREATE_IN_PROGRESS].contains(&status.as_str()),
            "case {case:?}: expected a created route to report {ACTIVE} or \
             {CREATE_IN_PROGRESS}, got {status:?} in {route}"
        );
    }
    route_arns.sort();
    route_arns.dedup();
    assert_eq!(
        route_arns.len(),
        routes.len(),
        "case {case:?}: expected every route to carry an ARN of its own, got {routes:?}"
    );

    // The cluster each route records is the cluster of the service it routes traffic to.
    for route in &routes {
        let service_arn = string(route, "serviceArn", case);
        let expected_cluster = if service_arn == env.second_web {
            &env.second_cluster
        } else {
            &env.cluster
        };
        assert_eq!(
            &string(route, "clusterArn", case),
            expected_cluster,
            "case {case:?}: expected the route of {service_arn} to report its own cluster, got \
             {route}"
        );
    }

    // A cluster no gateway is associated with holds no route, whatever its services declare —
    // and a service that would declare a connector there is refused, since the connector would
    // attach the service to no ingress path at all.
    let idle = list_routes(
        &env.router,
        json!({ "cluster": env.idle_cluster }),
        "a connector with no association",
    )
    .await;
    assert!(
        idle.is_empty(),
        "case {case:?}: expected no route in a cluster associated with no gateway, got {idle:?}"
    );
    let row = "a connector in a cluster no gateway is associated with";
    let (code, message) = refusal(
        &env.router,
        "CreateService",
        json!({
            "cluster": env.idle_cluster,
            "serviceName": "unroutable",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "networkConfiguration": awsvpc_network_configuration(),
            "gatewayConnectors": [connector("http", None)],
        }),
        row,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            "InvalidParameterException",
            "Cannot use a gateway connector in a cluster with no active gateway association. \
             Associate a gateway with the cluster first."
        ),
        "case {row:?}: expected the create to refuse a connector with no ingress path, got {code} \
         with {message:?}"
    );
    // The rule is the member's, so the UPDATE that would leave a service holding such a connector
    // is refused too, and the service keeps the connectors it had.
    let row = "a connector added by an update in that same cluster";
    let (code, message) = refusal(
        &env.router,
        "UpdateService",
        json!({
            "cluster": env.idle_cluster,
            "service": "edge",
            "gatewayConnectors": [connector("http", None)],
        }),
        row,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            "InvalidParameterException",
            "Cannot use a gateway connector in a cluster with no active gateway association. \
             Associate a gateway with the cluster first."
        ),
        "case {row:?}: expected the update to refuse a connector with no ingress path, got {code} \
         with {message:?}"
    );

    // And the connector itself is the service's own configuration, read back through the revision
    // the create released.
    let revisions = ok(
        &env.router,
        "DescribeServiceRevisions",
        json!({ "serviceRevisionArns": [service_revision_arn(&env, case).await] }),
        case,
    )
    .await;
    let revision = list(&revisions, "serviceRevisions", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the revision back, got {revisions}"));
    let connectors = list(&revision, "gatewayConnectors", case);
    assert_eq!(
        connectors.len(),
        1,
        "case {case:?}: expected the one connector the create declared, got {revision}"
    );
    assert_eq!(
        string(&connectors[0], "portName", case),
        "http",
        "case {case:?}: expected the connector's own port name back, got {revision}"
    );
}

/// The ARN of the current service revision of the `web` service of the main cluster.
async fn service_revision_arn(env: &Environment, case: &str) -> String {
    let described = ok(
        &env.router,
        "DescribeServices",
        json!({ "cluster": env.cluster, "services": ["web"] }),
        case,
    )
    .await;
    let service = list(&described, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {described}"));
    let revisions = list(&service, "currentServiceRevisions", case);
    // `ServiceCurrentRevisionSummary$arn`: "The ARN of the service revision."
    string(
        revisions
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected a current revision, got {service}")),
        "arn",
        case,
    )
}

#[tokio::test]
async fn the_route_listing_filters_by_every_member_it_documents() {
    let case = "the filters of the route listing";
    let env = environment(case).await;
    settled_routes(&env.router, json!({}), case).await;

    let public_name = env.public_gateway.rsplit('/').nth(1).unwrap_or_default();

    // The rows differ along WHICH member filters, the FORM the reference is spelled in (a name or
    // an ARN), the number of routes the filter selects, and whether two filters are combined.
    let rows: [(&str, Value, Vec<RouteTriple>); 10] = [
        ("no filter at all", json!({}), all_routes(&env)),
        (
            "by gateway name",
            json!({ "gateway": public_name }),
            expected(&[
                (&env.public_gateway, &env.web, "http"),
                (&env.public_gateway, &env.second_web, "http"),
            ]),
        ),
        (
            "by gateway ARN",
            json!({ "gateway": env.private_gateway }),
            expected(&[
                (&env.private_gateway, &env.web, "http"),
                (&env.private_gateway, &env.api, "grpc"),
            ]),
        ),
        (
            "by cluster name",
            json!({ "cluster": SECOND_CLUSTER_NAME }),
            expected(&[(&env.public_gateway, &env.second_web, "http")]),
        ),
        (
            "by cluster ARN",
            json!({ "cluster": env.cluster }),
            expected(&[
                (&env.public_gateway, &env.web, "http"),
                (&env.private_gateway, &env.web, "http"),
                (&env.private_gateway, &env.api, "grpc"),
            ]),
        ),
        (
            // "Because services can span clusters, a service name isn't necessarily unique and
            // can match multiple services" — so a name selects a service only beside the cluster
            // it is to be read in, which is one of the two identifiers that name ONE service.
            "by service name beside the cluster that holds it",
            json!({ "service": "web", "cluster": SECOND_CLUSTER_NAME }),
            expected(&[(&env.public_gateway, &env.second_web, "http")]),
        ),
        (
            "by service ARN, which names one of them",
            json!({ "service": env.second_web }),
            expected(&[(&env.public_gateway, &env.second_web, "http")]),
        ),
        (
            "by the container port name the route targets",
            json!({ "serviceContainerPortName": "grpc" }),
            expected(&[(&env.private_gateway, &env.api, "grpc")]),
        ),
        (
            "by a status no route of this store is in",
            json!({ "status": [CREATE_FAILED] }),
            Vec::new(),
        ),
        (
            "by a gateway and a port together",
            json!({ "gateway": env.public_gateway, "serviceContainerPortName": "http" }),
            expected(&[
                (&env.public_gateway, &env.web, "http"),
                (&env.public_gateway, &env.second_web, "http"),
            ]),
        ),
    ];

    for (row, request, wanted) in rows {
        let routes = list_routes(&env.router, request, row).await;
        assert_eq!(
            triples_of(&routes, row),
            wanted,
            "case {row:?}: expected {} route(s), got {routes:?}",
            wanted.len()
        );
    }

    // And the status every settled route IS selects all of them, which is the same filter read
    // the other way round.
    let active = list_routes(&env.router, json!({ "status": [ACTIVE] }), "by the ACTIVE status")
        .await;
    assert_eq!(
        triples_of(&active, case),
        all_routes(&env),
        "case {case:?}: expected the settled routes to match an ACTIVE filter, got {active:?}"
    );
}

#[tokio::test]
async fn the_route_listing_pages_the_routes_one_at_a_time() {
    let case = "one route at a time";
    let env = environment(case).await;
    let all = settled_routes(&env.router, json!({}), case).await;
    let total = all.len();

    // The rows differ along the page size: one route at a time, two at a time, and a page larger
    // than the set.
    for (row, page_size) in [("one at a time", 1), ("two at a time", 2), ("all at once", 100)] {
        let mut walked: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({ "maxResults": page_size });
            if let Some(token) = &token {
                request["nextToken"] = json!(token);
            }
            let body = ok(&env.router, "ListGatewayRoutes", request, row).await;
            let page = list(&body, "gatewayRoutes", row);
            pages += 1;
            assert!(
                page.len() <= page_size,
                "case {row:?}: expected at most {page_size} route(s) in a page, got {page:?}"
            );
            walked.extend(page);
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                pages <= total + 1,
                "case {row:?}: expected the walk to end within {total} page(s), got {pages}"
            );
        }
        let wanted_pages = total.div_ceil(page_size);
        assert_eq!(
            pages, wanted_pages,
            "case {row:?}: expected {wanted_pages} page(s) of {page_size}, got {pages}"
        );
        assert_eq!(
            triples_of(&walked, row),
            all_routes(&env),
            "case {row:?}: expected the walk to report every route exactly once, got {walked:?}"
        );
    }
}

#[tokio::test]
async fn a_route_goes_when_the_connector_or_the_association_does() {
    let case = "what takes a route away";
    let env = environment(case).await;
    settled_routes(&env.router, json!({}), case).await;

    // "The updated set of gateway connectors that connect the service to a gateway ingress path":
    // an update carrying none detaches the service, and the routes it held go with the connector.
    ok(
        &env.router,
        "UpdateService",
        json!({
            "cluster": env.cluster,
            "service": "api",
            "gatewayConnectors": [],
        }),
        case,
    )
    .await;
    let after_update = list_routes(&env.router, json!({ "service": env.api }), case).await;
    assert!(
        after_update.is_empty(),
        "case {case:?}: expected the connector's routes to go with it, got {after_update:?}"
    );

    // And the disassociation takes the routes of the pair with it, leaving every other route of
    // the service in place.
    ok(
        &env.router,
        "DisassociateGatewayFromCluster",
        json!({ "gateway": env.private_gateway, "cluster": env.cluster }),
        case,
    )
    .await;
    let remaining = list_routes(&env.router, json!({}), case).await;
    assert_eq!(
        triples_of(&remaining, case),
        expected(&[
            (&env.public_gateway, &env.web, "http"),
            (&env.public_gateway, &env.second_web, "http"),
        ]),
        "case {case:?}: expected only the public gateway's routes to remain, got {remaining:?}"
    );

    // A connector put back on the service brings a route back into being, as a resource of its
    // own: a new ARN rather than the one the detached route carried.
    ok(
        &env.router,
        "UpdateService",
        json!({
            "cluster": env.cluster,
            "service": "api",
            "gatewayConnectors": [connector("grpc", Some(&[PUBLIC]))],
        }),
        case,
    )
    .await;
    let reattached = list_routes(&env.router, json!({ "service": env.api }), case).await;
    assert_eq!(
        triples_of(&reattached, case),
        expected(&[(&env.public_gateway, &env.api, "grpc")]),
        "case {case:?}: expected the re-declared connector to hold a route on the public \
         gateway, got {reattached:?}"
    );

    // And the delete of the service takes its routes away: the service is no longer there to
    // carry ingress traffic to.
    ok(
        &env.router,
        "DeleteService",
        json!({ "cluster": env.cluster, "service": "api", "force": true }),
        case,
    )
    .await;
    let after_delete = poll_until(
        case,
        "the deleted service's routes to go",
        || {
            ok(
                &env.router,
                "ListGatewayRoutes",
                json!({ "service": env.api }),
                case,
            )
        },
        |answered| {
            answered["gatewayRoutes"]
                .as_array()
                .is_some_and(|routes| routes.is_empty())
        },
    )
    .await;
    assert!(
        list(&after_delete, "gatewayRoutes", case).is_empty(),
        "case {case:?}: expected a deleted service to hold no route, got {after_delete}"
    );
}

#[tokio::test]
async fn a_service_filter_either_names_one_service_or_is_refused_as_ambiguous() {
    let case = "the service filter of the route listing";
    let env = environment(case).await;
    settled_routes(&env.router, json!({}), case).await;

    // The identifiers that name ONE service, which the listing is served for: a full service
    // ARN, which carries the cluster that hosts the service, and a service NAME beside the
    // cluster it is to be read in — in either form that cluster reference takes. The last row
    // names a service the cluster does not hold, which is a listing of no routes rather than a
    // refusal: the rule is about the identifier, not about what the account holds.
    let rows: [(&str, Value, Vec<RouteTriple>); 4] = [
        (
            "a full service ARN",
            json!({ "service": env.second_web }),
            expected(&[(&env.public_gateway, &env.second_web, "http")]),
        ),
        (
            "a service name beside its cluster's name",
            json!({ "service": "web", "cluster": SECOND_CLUSTER_NAME }),
            expected(&[(&env.public_gateway, &env.second_web, "http")]),
        ),
        (
            "a service name beside its cluster's ARN",
            json!({ "service": "web", "cluster": env.cluster }),
            expected(&[
                (&env.public_gateway, &env.web, "http"),
                (&env.private_gateway, &env.web, "http"),
            ]),
        ),
        (
            "a service name that cluster holds no service under",
            json!({ "service": "never-made", "cluster": env.cluster }),
            Vec::new(),
        ),
    ];
    for (row, request, wanted) in rows {
        let routes = list_routes(&env.router, request, row).await;
        assert_eq!(
            triples_of(&routes, row),
            wanted,
            "case {row:?}: expected {} route(s), got {routes:?}",
            wanted.len()
        );
    }

    // And the identifiers that leave several services in scope, which it refuses: a name with no
    // cluster to read it in, whether or not the account holds a service of that name, the older
    // single-segment service ARN form, which carries no cluster either, and a name beside a
    // cluster filter that spells nothing.
    for (row, reference, cluster) in [
        ("a bare service name two clusters hold", "web".to_string(), None),
        (
            "a bare service name nothing holds",
            "never-made".to_string(),
            None,
        ),
        (
            "a service ARN whose resource part names no cluster",
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/web"),
            None,
        ),
        (
            "a service name beside a cluster that spells nothing",
            "web".to_string(),
            Some(String::new()),
        ),
    ] {
        let mut request = json!({ "service": reference });
        if let Some(cluster) = cluster {
            request["cluster"] = json!(cluster);
        }
        let (code, message) = refusal(&env.router, "ListGatewayRoutes", request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, AMBIGUOUS_SERVICE_FILTER),
            "case {row:?}: expected {reference:?} to be refused as an identifier naming several \
             services, got {code}: {message}"
        );
    }

    // Nothing the refusals touched moved: every route the environment owes is still reported.
    let routes = list_routes(&env.router, json!({}), "after the refusals").await;
    assert_eq!(
        triples_of(&routes, case),
        all_routes(&env),
        "case {case:?}: expected the account's routes to be reported still, got {routes:?}"
    );
}

#[tokio::test]
async fn the_route_listing_refuses_what_it_cannot_act_on() {
    let case = "the refusals of the route listing";
    let env = environment(case).await;

    // A page size outside the range the member documents ("The maximum number of results that the
    // operation returns in a single page. The default is 100") names no page this listing serves,
    // at either end.
    for (row, max_results) in [("below the range", 0), ("above the range", 101)] {
        let (code, message) = refusal(
            &env.router,
            "ListGatewayRoutes",
            json!({ "maxResults": max_results }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, PAGE_SIZE_OUT_OF_RANGE),
            "case {row:?}: expected the whole range in the refusal, got {code}: {message}"
        );
    }

    // A cursor this listing never minted names no page at all, whichever form it is spelled in.
    for (row, token) in [
        ("a value a caller assembled", "not-a-token".to_string()),
        ("a resource ARN", env.public_gateway.clone()),
    ] {
        let (code, message) = refusal(
            &env.router,
            "ListGatewayRoutes",
            json!({ "nextToken": token }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, INVALID_NEXT_TOKEN),
            "case {row:?}: expected an unminted cursor to name no page, got {code}: {message}"
        );
    }

    // A `gateway` filter spelled as a NAME has to name a gateway this account holds. WHICH refusal
    // states that follows from what the reference left Amazon ECS to resolve: a name this account
    // merely holds no gateway under resolves among the gateways the caller may see, and the miss
    // is not disclosed — it earns the ONE refusal this surface publishes for a gateway it will not
    // act on. An ARN already identifies one gateway of one account and Region, so it is read as the
    // filter it is: the routes it selects are reported, none of them where the account holds no
    // such gateway (RECORDED behaviour — a listing filtered by the ARN of a gateway the account
    // does not hold answers an empty listing).
    let row = "a name this account holds no gateway under";
    let reference = "routes-absent";
    let (code, message) = refusal(
        &env.router,
        "ListGatewayRoutes",
        json!({ "gateway": reference }),
        row,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (ACCESS_DENIED, REFERENCE_DENIED),
        "case {row:?}: expected this surface's refusal of a name it resolves nothing for, got \
         {code}: {message}"
    );
    let row = "an ARN of a gateway that is not there";
    let absent = format!(
        "arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:gateway/routes-absent/\
         00000000-0000-0000-0000-000000000000"
    );
    let body = ok(
        &env.router,
        "ListGatewayRoutes",
        json!({ "gateway": absent }),
        row,
    )
    .await;
    assert!(
        list(&body, "gatewayRoutes", row).is_empty(),
        "case {row:?}: expected the ARN filter to select no route, got {body}"
    );

    // And a token minted for ONE scope of this listing names no page in another: the filters the
    // walk was started with are part of what the cursor resumes.
    let paged = ok(
        &env.router,
        "ListGatewayRoutes",
        json!({ "gateway": env.public_gateway, "maxResults": 1 }),
        case,
    )
    .await;
    let token = string(&paged, "nextToken", case);
    let (code, message) = refusal(
        &env.router,
        "ListGatewayRoutes",
        json!({ "gateway": env.private_gateway, "nextToken": token }),
        "a token of another listing scope",
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (CLIENT_EXCEPTION, INVALID_NEXT_TOKEN),
        "case {case:?}: expected a token of another scope to name no page, got {code}: {message}"
    );
}
