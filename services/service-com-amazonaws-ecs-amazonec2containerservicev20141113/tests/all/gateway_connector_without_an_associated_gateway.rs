// SPDX-License-Identifier: CC0-1.0

//! What a request that declares `gatewayConnectors` in a cluster NO GATEWAY IS ASSOCIATED WITH
//! earns, driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: a gateway connector "attaches an Amazon ECS service to a gateway ingress
//! path", and the ingress paths a service's connector can be attached to are the ones its CLUSTER
//! is associated with ("After a cluster is associated with a gateway, services in that cluster
//! can use the gateway for ingress") — so a request declaring one in a cluster no gateway is
//! associated with is refused `InvalidParameterException` naming THE CLUSTER THE REQUEST
//! ADDRESSED, stores nothing, and is served unchanged once a gateway is associated with that
//! cluster.
//!
//! The rows differ along what the rule generalises over: HOW the request names the cluster (its
//! short name, its full ARN, and nothing at all — the default cluster the member documents), and
//! WHAT the connector filters (no `accessTypes` at all, and each of the two an ingress path
//! carries), since the filters select which of the cluster's paths a connector applies to and so
//! are no part of this condition. Each row is put to both calls that submit the member — the
//! create of a service and its update — and the only variable part of the sentence is the cluster
//! identifier, which a client reads back off the end of the message.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, refusal, service, string,
};
use crate::express_gateway_services::infrastructure_role;

/// The modelled error a `gatewayConnectors` request Amazon ECS will not serve is refused with:
/// `CreateService`/`UpdateService` both publish it, client error, HTTP 400.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence such a request earns. The fixed text states the member that was submitted
/// and the condition it ran into; the cluster identifier the request addressed is the ONE
/// variable part, which is why it closes the sentence.
pub(crate) fn no_gateway_refusal(cluster: &str) -> String {
    format!(
        "gatewayConnectors were specified but no gateways are associated with cluster {cluster}"
    )
}

/// The task-definition family every service below runs: one `awsvpc` revision whose container
/// publishes the NAMED ports a connector routes ingress traffic to.
const FAMILY: &str = "noga-family";

/// The named port mappings that revision declares.
const PORT_NAMES: [&str; 2] = ["http", "grpc"];

/// The cluster each row addresses, and the name of the cluster a request naming nothing addresses
/// — `CreateService$cluster`: "If you do not specify a cluster, the default cluster is assumed."
const CLUSTER_NAME: &str = "noga-cluster";
const DEFAULT_CLUSTER_NAME: &str = "default";

/// How one row's request names the cluster it addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reference {
    /// `cluster: <clusterName>`.
    Name,
    /// `cluster: <clusterArn>`.
    Arn,
    /// No `cluster` member at all, so the default cluster is assumed.
    Defaulted,
}

/// One row of the table: how the cluster is named, and what the connector filters.
struct Row {
    case: &'static str,
    reference: Reference,
    /// `GatewayConnectorFilters$accessTypes`, where the row states any.
    access_types: Option<&'static [&'static str]>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the cluster named by its short name, with an unfiltered connector",
        reference: Reference::Name,
        access_types: None,
    },
    Row {
        case: "the cluster named by its full ARN, with a connector filtered to private paths",
        reference: Reference::Arn,
        access_types: Some(&["PRIVATE"]),
    },
    Row {
        case: "no cluster named, so the default cluster, with a connector filtered to public paths",
        reference: Reference::Defaulted,
        access_types: Some(&["PUBLIC"]),
    },
];

/// The connector one row declares.
fn connector(port_name: &str, access_types: Option<&[&str]>) -> Value {
    let mut connector = json!({ "portName": port_name });
    if let Some(access_types) = access_types {
        connector["filters"] = json!({ "accessTypes": access_types });
    }
    connector
}

/// The `CreateService` request body of one row, with the cluster named the way the row names it
/// and the connectors the row declares.
fn create_request(reference: Option<&str>, name: &str, connectors: Option<Value>) -> Value {
    let mut request = json!({
        "serviceName": name,
        "taskDefinition": FAMILY,
        "desiredCount": 0,
        "launchType": "FARGATE",
        "networkConfiguration": awsvpc_network_configuration(),
    });
    if let Some(reference) = reference {
        request["cluster"] = json!(reference);
    }
    if let Some(connectors) = connectors {
        request["gatewayConnectors"] = connectors;
    }
    request
}

/// Register the revision the services deploy.
async fn register_family(router: &MultiServiceRouter, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": "web",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "essential": true,
                "portMappings": [
                    { "name": PORT_NAMES[0], "containerPort": 80, "protocol": "tcp" },
                    { "name": PORT_NAMES[1], "containerPort": 50051, "protocol": "tcp" },
                ],
            }],
        }),
        case,
    )
    .await;
}

/// The services the account holds under `name` in the cluster the row addresses, and the failures
/// the read reports for the ones it holds none of.
async fn describe(
    router: &MultiServiceRouter,
    reference: Option<&str>,
    name: &str,
    case: &str,
) -> (Vec<Value>, Vec<Value>) {
    let mut request = json!({ "services": [name] });
    if let Some(reference) = reference {
        request["cluster"] = json!(reference);
    }
    let read = ok(router, "DescribeServices", request, case).await;
    (
        list(&read, "services", case),
        list(&read, "failures", case),
    )
}

#[tokio::test]
async fn a_gateway_connector_in_a_cluster_no_gateway_is_associated_with_is_refused() {
    let case = "setup";
    let router = service();
    let cluster_arn = create_cluster(&router, CLUSTER_NAME, case).await;
    let default_arn = create_cluster(&router, DEFAULT_CLUSTER_NAME, case).await;
    register_family(&router, case).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // What this row's request puts in `cluster`, and the identifier the refusal must name:
        // the one the request addressed the call with.
        let (reference, named) = match row.reference {
            Reference::Name => (Some(CLUSTER_NAME.to_string()), CLUSTER_NAME.to_string()),
            Reference::Arn => (Some(cluster_arn.clone()), cluster_arn.clone()),
            // A request that names no cluster addressed the default one, which is the cluster the
            // sentence then names.
            Reference::Defaulted => (None, default_arn.clone()),
        };
        let reference = reference.as_deref();
        let connectors = json!([connector(PORT_NAMES[0], row.access_types)]);

        // The positive control: the identical request WITHOUT the member is served, so what the
        // refusal below turns on is the connector and not the cluster, the revision or the
        // network configuration.
        let plain = format!("noga-plain-{index}");
        ok(
            &router,
            "CreateService",
            create_request(reference, &plain, None),
            case,
        )
        .await;

        // The create that declares one is refused, in the sentence that names the cluster the
        // request addressed.
        let refused = format!("noga-refused-{index}");
        let (code, message) = refusal(
            &router,
            "CreateService",
            create_request(reference, &refused, Some(connectors.clone())),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, no_gateway_refusal(&named).as_str()),
            "case {case:?}: expected the create to be refused for the cluster it addressed, got \
             {code} with {message:?}"
        );
        // And the cluster a client reads back off the end of that sentence is the cluster it
        // created: the trailing token's last '/'-separated segment.
        let trailing = message.rsplit(' ').next().unwrap_or_default();
        let reported = trailing.rsplit('/').next().unwrap_or_default();
        let expected_name = match row.reference {
            Reference::Defaulted => DEFAULT_CLUSTER_NAME,
            _ => CLUSTER_NAME,
        };
        assert_eq!(
            reported, expected_name,
            "case {case:?}: expected the sentence to end with the cluster it was refused in, got \
             {message:?}"
        );

        // The refusal stored nothing: the account holds no service under that name, which the
        // read reports as the resource being MISSING.
        let (services, failures) = describe(&router, reference, &refused, case).await;
        assert!(
            services.is_empty(),
            "case {case:?}: expected the refused create to store no service, got {services:?}"
        );
        let reasons: Vec<String> = failures
            .iter()
            .map(|failure| string(failure, "reason", case))
            .collect();
        assert_eq!(
            reasons,
            vec!["MISSING".to_string()],
            "case {case:?}: expected one MISSING failure for the service nothing created, got \
             {failures:?}"
        );

        // The UPDATE that would leave a service holding such a connector is refused in the same
        // sentence: the rule is the member's, so it holds wherever the member is submitted.
        let mut update = json!({ "service": plain, "gatewayConnectors": connectors.clone() });
        if let Some(reference) = reference {
            update["cluster"] = json!(reference);
        }
        let (code, message) = refusal(&router, "UpdateService", update, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, no_gateway_refusal(&named).as_str()),
            "case {case:?}: expected the update to be refused for the cluster it addressed, got \
             {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn the_same_request_is_served_once_a_gateway_is_associated_with_the_cluster() {
    // The condition is the CLUSTER's associations and nothing about the request: the identical
    // create, with the identical connector, is served once a gateway is associated with the
    // cluster — and the connector it declares then holds a route.
    let case = "a connector in a cluster a gateway is associated with";
    let router = service();
    let cluster_arn = create_cluster(&router, CLUSTER_NAME, case).await;
    register_family(&router, case).await;

    let created = ok(
        &router,
        "CreateGateway",
        json!({
            "name": "noga-gateway",
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "scheme": "internal" } },
        }),
        case,
    )
    .await;
    let gateway_arn = string(&created, "gatewayArn", case);

    // Before the association, the create is refused; after it, the same body is served.
    let request = create_request(
        Some(CLUSTER_NAME),
        "noga-routed",
        Some(json!([connector(PORT_NAMES[0], Some(&["PRIVATE"]))])),
    );
    let (code, message) = refusal(&router, "CreateService", request.clone(), case).await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            INVALID_PARAMETER,
            no_gateway_refusal(CLUSTER_NAME).as_str()
        ),
        "case {case:?}: expected the create to be refused before the association, got {code} with \
         {message:?}"
    );

    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": gateway_arn, "cluster": cluster_arn }),
        case,
    )
    .await;
    let served = ok(&router, "CreateService", request, case).await;
    let service_arn = string(&served["service"], "serviceArn", case);

    // And the connector that create stored holds the route it attaches the service by, which is
    // what the refusal above says such a cluster has nowhere to put.
    let routes = poll_until(
        case,
        "the route the stored connector holds",
        || async {
            ok(
                &router,
                "ListGatewayRoutes",
                json!({ "cluster": CLUSTER_NAME }),
                case,
            )
            .await
        },
        |body| !list(body, "gatewayRoutes", case).is_empty(),
    )
    .await;
    let routed: Vec<String> = list(&routes, "gatewayRoutes", case)
        .iter()
        .map(|route| string(route, "serviceArn", case))
        .collect();
    assert_eq!(
        routed,
        vec![service_arn.clone()],
        "case {case:?}: expected the served create's connector to hold one route for \
         {service_arn}, got {routes}"
    );
}
