// SPDX-License-Identifier: CC0-1.0

//! The INFRASTRUCTURE an Express service stands on, driven end to end over HTTP: the ECS
//! service Amazon ECS creates for it and the entry point that service is published at.
//!
//! RULE: `CreateExpressGatewayService` creates an Express service "with managed Amazon Web
//! Services infrastructure", and `Service$resourceManagementType` — "Identifies whether an ECS
//! Service is an Express Service managed by ECS, or managed by the customer" — says what the
//! result is: an ECS service of the cluster that every service read answers for, managed by
//! `ECS` rather than by the `CUSTOMER`, deploying under the `CANARY` strategy an Express
//! service releases with, as against the `ROLLING` a service created through `CreateService`
//! takes. An update rolls the revision it creates out as a new deployment of that service, and
//! the delete drains it to `INACTIVE`.
//!
//! RULE: `ExpressGatewayServiceConfiguration$ingressPaths` is "the entry point into this
//! service revision" — one `IngressPathSummary` per entry point, each carrying the `accessType`
//! it is reachable at and the `endpoint` itself. An Express service publishes exactly one, and
//! `AccessType` follows the network the service stands in: `PUBLIC` ("publicly accessible from
//! the internet") for subnets whose route table carries internet-bound traffic to an internet
//! gateway, `PRIVATE` ("reachable only from within the VPC") otherwise.
//!
//! The rows span what the rule generalises over: the two ways a service states what it runs (a
//! primary container Amazon ECS renders a revision for, and a revision the caller manages), the
//! task counts a scaling target states, and the three kinds of placement an endpoint's access
//! type is read from (public subnets, private subnets, and no network configuration at all).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2, ec2_element, emulator_with_ec2, list, ok, poll_until, service, string,
    SIGNED_REGION,
};
use crate::express_gateway_services::{
    create_express, infrastructure_role, register_express_definition,
};

/// `AccessType`'s two values (smithy_query query="shape" shape="AccessType": PUBLIC, PRIVATE).
const ACCESS_PUBLIC: &str = "PUBLIC";
const ACCESS_PRIVATE: &str = "PRIVATE";

/// The deployment strategy an Express service releases under, and the one a service a client
/// created takes by default (smithy_query query="shape" shape="DeploymentStrategy": ROLLING,
/// BLUE_GREEN, LINEAR, CANARY).
const STRATEGY_CANARY: &str = "CANARY";
const STRATEGY_ROLLING: &str = "ROLLING";

/// `ResourceManagementType`'s two values (smithy_query query="shape"
/// shape="ResourceManagementType": CUSTOMER, ECS).
const MANAGED_BY_ECS: &str = "ECS";
const MANAGED_BY_CUSTOMER: &str = "CUSTOMER";

/// The address range a `0.0.0.0/0` route carries, as the Amazon VPC User Guide spells the
/// default route a public subnet's table holds.
const DEFAULT_ROUTE: &str = "0.0.0.0/0";

/// One ECS service, as `DescribeServices` reports it.
async fn describe_service(
    router: &MultiServiceRouter,
    cluster: &str,
    service_name: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service_name] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected {service_name} back, got {body}"))
}

/// The ARNs `ListServices` reports for one cluster, narrowed to `resource_management_type`
/// where the case names one.
async fn list_services(
    router: &MultiServiceRouter,
    cluster: &str,
    resource_management_type: Option<&str>,
    case: &str,
) -> Vec<String> {
    let mut request = json!({ "cluster": cluster });
    if let Some(kind) = resource_management_type {
        request["resourceManagementType"] = json!(kind);
    }
    let body = ok(router, "ListServices", request, case).await;
    list(&body, "serviceArns", case)
        .iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .collect()
}

/// One row of the backing-service table: how the Express service states what it runs and what
/// task counts it asks for.
struct BackingRow {
    case: &'static str,
    cluster: &'static str,
    service_name: &'static str,
    /// Whether the request hands Amazon ECS a revision of its own rather than a container for
    /// Amazon ECS to render one from.
    caller_managed_revision: bool,
    /// The `scalingTarget` member the request carries, and `Value::Null` for a request that
    /// states none.
    scaling_target: Value,
    /// The task count the service is expected to run, which is the minimum its scaling target
    /// asks for.
    desired_count: i64,
}

#[tokio::test]
async fn an_express_service_is_an_ecs_managed_service_of_its_cluster() {
    let rows = [
        BackingRow {
            case: "a container Amazon ECS renders a revision for, with no scaling target",
            cluster: "backing-rendered",
            service_name: "storefront",
            caller_managed_revision: false,
            scaling_target: Value::Null,
            desired_count: 1,
        },
        BackingRow {
            case: "a scaling target that asks for no task until demand arrives",
            cluster: "backing-scaled",
            service_name: "checkout",
            caller_managed_revision: false,
            scaling_target: json!({ "minTaskCount": 0, "maxTaskCount": 2 }),
            desired_count: 0,
        },
        BackingRow {
            case: "a revision the caller manages, running two tasks",
            cluster: "backing-owned",
            service_name: "catalog",
            caller_managed_revision: true,
            scaling_target: json!({ "minTaskCount": 2, "maxTaskCount": 6 }),
            desired_count: 2,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = service();
        create_cluster(&router, row.cluster, case).await;
        let mut request = json!({
            "cluster": row.cluster,
            "serviceName": row.service_name,
            "infrastructureRoleArn": infrastructure_role(),
        });
        if row.caller_managed_revision {
            request["taskDefinitionArn"] = json!(
                register_express_definition(&router, &format!("{}-family", row.cluster), case).await
            );
        } else {
            request["primaryContainer"] = json!({ "image": "public.ecr.aws/nginx/nginx:latest" });
        }
        if !row.scaling_target.is_null() {
            request["scalingTarget"] = row.scaling_target.clone();
        }
        let created = create_express(&router, request, case).await;
        let express_arn = string(&created, "serviceArn", case);
        let configuration = created["activeConfigurations"][0].clone();
        let task_definition = string(&configuration, "taskDefinitionArn", case);

        // The ECS service that serves it, which `DescribeServices` answers for.
        let described = describe_service(&router, row.cluster, row.service_name, case).await;
        assert_eq!(
            string(&described, "serviceArn", case),
            express_arn,
            "case {case:?}: expected the Express service's own ARN, got {described}"
        );
        for (member, want) in [
            ("resourceManagementType", json!(MANAGED_BY_ECS)),
            ("status", json!("ACTIVE")),
            ("launchType", json!("FARGATE")),
            ("desiredCount", json!(row.desired_count)),
            ("taskDefinition", json!(task_definition.clone())),
        ] {
            assert_eq!(
                described[member], want,
                "case {case:?}: expected {member} {want}, got {described}"
            );
        }
        assert_eq!(
            described["deploymentConfiguration"]["strategy"],
            json!(STRATEGY_CANARY),
            "case {case:?}: expected an Express service to deploy under {STRATEGY_CANARY}, got \
             {described}"
        );
        let deployments = list(&described, "deployments", case);
        assert_eq!(
            deployments.len(),
            1,
            "case {case:?}: expected the create's one deployment, got {deployments:?}"
        );
        assert_eq!(
            deployments[0]["taskDefinition"],
            json!(task_definition),
            "case {case:?}: expected the deployment to roll out the configuration's revision, \
             got {:?}",
            deployments[0]
        );
        assert_eq!(
            deployments[0]["desiredCount"],
            json!(row.desired_count),
            "case {case:?}: expected the deployment to want the service's count, got {:?}",
            deployments[0]
        );

        // And `ListServices` lists it, under the management type it carries and not the other.
        assert_eq!(
            list_services(&router, row.cluster, None, case).await,
            vec![express_arn.clone()],
            "case {case:?}: expected the cluster to list the Express service"
        );
        assert_eq!(
            list_services(&router, row.cluster, Some(MANAGED_BY_ECS), case).await,
            vec![express_arn.clone()],
            "case {case:?}: expected the ECS-managed filter to find it"
        );
        assert!(
            list_services(&router, row.cluster, Some(MANAGED_BY_CUSTOMER), case)
                .await
                .is_empty(),
            "case {case:?}: expected the customer-managed filter to find none"
        );
    }
}

#[tokio::test]
async fn a_service_a_client_created_stays_customer_managed_and_rolling() {
    // The other direction of the same rule, in one cluster: a service created through
    // `CreateService` beside an Express service of the same cluster.
    let case = "plain-beside-express";
    let router = service();
    let cluster = "beside-express";
    create_cluster(&router, cluster, case).await;
    let family = register_express_definition(&router, "beside-family", case).await;
    let created = create_express(
        &router,
        json!({
            "cluster": cluster,
            "serviceName": "expressone",
            "infrastructureRoleArn": infrastructure_role(),
            "taskDefinitionArn": family.clone(),
        }),
        case,
    )
    .await;
    let express_arn = string(&created, "serviceArn", case);
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": "plainone",
            "taskDefinition": family,
            "desiredCount": 0,
            "launchType": "FARGATE",
            "networkConfiguration": crate::ecs_wire::awsvpc_network_configuration(),
        }),
        case,
    )
    .await;

    let plain = describe_service(&router, cluster, "plainone", case).await;
    assert_eq!(
        plain["resourceManagementType"],
        json!(MANAGED_BY_CUSTOMER),
        "case {case:?}: expected a service a client created to be the customer's, got {plain}"
    );
    assert_eq!(
        plain["deploymentConfiguration"]["strategy"],
        json!(STRATEGY_ROLLING),
        "case {case:?}: expected a plain service to deploy under {STRATEGY_ROLLING}, got {plain}"
    );
    let mut listed = list_services(&router, cluster, None, case).await;
    listed.sort();
    let mut wanted = vec![
        express_arn,
        format!("arn:aws:ecs:{SIGNED_REGION}:000000000000:service/{cluster}/plainone"),
    ];
    wanted.sort();
    assert_eq!(
        listed, wanted,
        "case {case:?}: expected the cluster to list both services"
    );
}

#[tokio::test]
async fn an_express_update_rolls_a_canary_deployment_of_the_new_revision() {
    let case = "canary-rollout";
    let router = service();
    let cluster = "express-rollout";
    create_cluster(&router, cluster, case).await;
    let first = register_express_definition(&router, "rollout-family", case).await;
    let created = create_express(
        &router,
        json!({
            "cluster": cluster,
            "serviceName": "rollingsvc",
            "infrastructureRoleArn": infrastructure_role(),
            "taskDefinitionArn": first.clone(),
            "scalingTarget": { "minTaskCount": 1, "maxTaskCount": 3 },
        }),
        case,
    )
    .await;
    let arn = string(&created, "serviceArn", case);
    // A SECOND revision of the same family, which the update moves the service onto.
    let second = register_express_definition(&router, "rollout-family", case).await;
    assert_ne!(
        first, second,
        "case {case:?}: expected the second registration to be a new revision"
    );
    ok(
        &router,
        "UpdateExpressGatewayService",
        json!({ "serviceArn": arn.clone(), "taskDefinitionArn": second.clone() }),
        case,
    )
    .await;

    // The rollout happens on the ECS service: a deployment of the new revision, under the
    // CANARY strategy. The deployment the clock has not replaced yet stands beside it, so the
    // read waits for the new one to appear rather than for a span.
    let described = poll_until(
        case,
        "a deployment of the updated revision",
        || describe_service(&router, cluster, "rollingsvc", case),
        |service| {
            service["deployments"]
                .as_array()
                .is_some_and(|deployments| {
                    deployments
                        .iter()
                        .any(|deployment| deployment["taskDefinition"] == json!(second))
                })
        },
    )
    .await;
    assert_eq!(
        described["deploymentConfiguration"]["strategy"],
        json!(STRATEGY_CANARY),
        "case {case:?}: expected the rollout to deploy under {STRATEGY_CANARY}, got {described}"
    );
    assert_eq!(
        described["taskDefinition"],
        json!(second),
        "case {case:?}: expected the service to run the updated revision, got {described}"
    );

    // And the Express service reports the revision among its active configurations.
    let body = ok(
        &router,
        "DescribeExpressGatewayService",
        json!({ "serviceArn": arn }),
        case,
    )
    .await;
    let configurations = list(&body["service"], "activeConfigurations", case);
    assert!(
        configurations
            .iter()
            .any(|configuration| configuration["taskDefinitionArn"] == json!(second)),
        "case {case:?}: expected the updated revision among the active configurations, got \
         {configurations:?}"
    );
}

#[tokio::test]
async fn deleting_an_express_service_drains_the_service_behind_it() {
    let case = "drain-the-backing-service";
    let router = service();
    let cluster = "express-drain";
    create_cluster(&router, cluster, case).await;
    let created = create_express(
        &router,
        json!({
            "cluster": cluster,
            "serviceName": "drained",
            "infrastructureRoleArn": infrastructure_role(),
            "primaryContainer": { "image": "public.ecr.aws/nginx/nginx:latest" },
        }),
        case,
    )
    .await;
    let arn = string(&created, "serviceArn", case);
    ok(
        &router,
        "DeleteExpressGatewayService",
        json!({ "serviceArn": arn }),
        case,
    )
    .await;

    // "the service status moves from ACTIVE to DRAINING ... After all tasks have transitioned
    // to either STOPPING or STOPPED status, the service status moves from DRAINING to
    // INACTIVE": the terminal status is the CLOCK's, so the read waits for it.
    let drained = poll_until(
        case,
        "the service behind it to reach INACTIVE",
        || describe_service(&router, cluster, "drained", case),
        |service| service["status"] == json!("INACTIVE"),
    )
    .await;
    assert_eq!(
        drained["desiredCount"],
        json!(0),
        "case {case:?}: expected a drained service to want no task, got {drained}"
    );
}

#[tokio::test]
async fn an_express_scaling_target_past_what_this_emulator_runs_is_refused() {
    // The emulator's own ceiling on the tasks one Express service may be asked to run
    // (`state`'s `MAX_EXPRESS_TASK_COUNT`): a target past it is refused before anything is
    // created, so no request can ask the scheduler for an unbounded placement. The rows span
    // each bound, the ceiling itself and one task past it.
    let ceiling = i64::from(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::MAX_EXPRESS_TASK_COUNT,
    );
    let rows = [
        (
            "the minimum one task past the ceiling",
            json!({ "minTaskCount": ceiling + 1, "maxTaskCount": ceiling + 1 }),
            true,
        ),
        (
            "the maximum one task past the ceiling",
            json!({ "minTaskCount": 1, "maxTaskCount": ceiling + 1 }),
            true,
        ),
        (
            "both bounds at the ceiling itself",
            json!({ "minTaskCount": 0, "maxTaskCount": ceiling }),
            false,
        ),
    ];

    let router = service();
    let cluster = "express-ceiling";
    create_cluster(&router, cluster, "ceiling").await;
    for (index, (case, scaling_target, refused)) in rows.into_iter().enumerate() {
        let name = format!("ceiling{index}");
        let request = json!({
            "cluster": cluster,
            "serviceName": name,
            "infrastructureRoleArn": infrastructure_role(),
            "primaryContainer": { "image": "public.ecr.aws/nginx/nginx:latest" },
            "scalingTarget": scaling_target,
        });
        if refused {
            let (code, message) =
                crate::ecs_wire::refusal(&router, "CreateExpressGatewayService", request, case)
                    .await;
            assert_eq!(
                code, "ClientException",
                "case {case:?}: expected the ceiling refusal, got {code:?}: {message:?}"
            );
            // And nothing was created for it: the cluster lists no service of that name.
            assert!(
                !list_services(&router, cluster, None, case)
                    .await
                    .iter()
                    .any(|arn| arn.ends_with(&format!("/{name}"))),
                "case {case:?}: expected a refused create to leave no service behind"
            );
        } else {
            let created = create_express(&router, request, case).await;
            assert_eq!(
                describe_service(&router, cluster, &name, case).await["desiredCount"],
                json!(0),
                "case {case:?}: expected the accepted service to run its stated minimum, got \
                 {created}"
            );
        }
    }
}

/// One row of the entry-point table: the placement a service is created on and the access type
/// its published endpoint carries.
struct IngressRow {
    case: &'static str,
    service_name: &'static str,
    /// Whether the subnets the service stands on carry internet-bound traffic to an internet
    /// gateway.
    internet_facing: bool,
    /// Whether the request states a network configuration at all.
    states_a_network: bool,
    expected_access: &'static str,
}

#[tokio::test]
async fn an_express_service_publishes_one_entry_point_for_the_network_it_stands_in() {
    let rows = [
        IngressRow {
            case: "subnets with a default route to an internet gateway",
            service_name: "publicsvc",
            internet_facing: true,
            states_a_network: true,
            expected_access: ACCESS_PUBLIC,
        },
        IngressRow {
            case: "subnets with no route out of the VPC",
            service_name: "privatesvc",
            internet_facing: false,
            states_a_network: true,
            expected_access: ACCESS_PRIVATE,
        },
        IngressRow {
            case: "a request that states no network at all",
            service_name: "defaultsvc",
            internet_facing: false,
            states_a_network: false,
            expected_access: ACCESS_PRIVATE,
        },
    ];

    for row in rows {
        let case = row.case;
        // Amazon EC2 is mounted beside Amazon ECS: the subnets an access type is read from are
        // that service's own resources, created through its own API.
        let router = emulator_with_ec2();
        let cluster = "express-ingress";
        create_cluster(&router, cluster, case).await;
        let mut request = json!({
            "cluster": cluster,
            "serviceName": row.service_name,
            "infrastructureRoleArn": infrastructure_role(),
            "primaryContainer": { "image": "public.ecr.aws/nginx/nginx:latest" },
        });
        if row.states_a_network {
            let subnet = subnet(&router, row.internet_facing, case).await;
            request["networkConfiguration"] = json!({ "subnets": [subnet] });
        }
        let created = create_express(&router, request, case).await;
        let configuration = created["activeConfigurations"][0].clone();
        let paths = list(&configuration, "ingressPaths", case);
        assert_eq!(
            paths.len(),
            1,
            "case {case:?}: expected exactly one entry point, got {paths:?}"
        );
        assert_eq!(
            paths[0]["accessType"],
            json!(row.expected_access),
            "case {case:?}: expected the endpoint to be {}, got {:?}",
            row.expected_access,
            paths[0]
        );
        let endpoint = string(&paths[0], "endpoint", case);
        let host = endpoint
            .strip_prefix("https://")
            .unwrap_or_else(|| panic!("case {case:?}: expected an https endpoint, got {endpoint}"));
        let labels: Vec<&str> = host.split('.').collect();
        assert_eq!(
            labels.get(1..3),
            Some(["ecs", SIGNED_REGION].as_slice()),
            "case {case:?}: expected the service's own name under ecs.{SIGNED_REGION}, got \
             {endpoint}"
        );
        assert!(
            labels[0].starts_with(&row.service_name[..2]),
            "case {case:?}: expected the label to begin with the service's name, got {endpoint}"
        );

        // Every read of the service publishes the same entry point: it belongs to the service,
        // not to the call that reported it.
        let body = ok(
            &router,
            "DescribeExpressGatewayService",
            json!({ "serviceArn": string(&created, "serviceArn", case) }),
            case,
        )
        .await;
        let described = list(&body["service"], "activeConfigurations", case);
        assert_eq!(
            described[0]["ingressPaths"],
            json!(paths),
            "case {case:?}: expected the describe to publish the same entry point, got {:?}",
            described[0]
        );
    }
}

/// One subnet, built through Amazon EC2's own API — with a default route to an internet gateway
/// where `internet_facing`, which is what makes a subnet a public one, and with no route out of
/// the VPC otherwise.
async fn subnet(router: &MultiServiceRouter, internet_facing: bool, case: &str) -> String {
    let vpc_id = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.9.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let subnet_id = ec2_element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", "10.9.1.0/24"),
                ("AvailabilityZone", &format!("{SIGNED_REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let route_table_id = ec2_element(
        &ec2(router, "CreateRouteTable", &[("VpcId", &vpc_id)], case).await,
        "routeTableId",
        case,
    );
    ec2(
        router,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table_id), ("SubnetId", &subnet_id)],
        case,
    )
    .await;
    if internet_facing {
        let gateway_id = ec2_element(
            &ec2(router, "CreateInternetGateway", &[], case).await,
            "internetGatewayId",
            case,
        );
        ec2(
            router,
            "AttachInternetGateway",
            &[("InternetGatewayId", &gateway_id), ("VpcId", &vpc_id)],
            case,
        )
        .await;
        ec2(
            router,
            "CreateRoute",
            &[
                ("RouteTableId", &route_table_id),
                ("DestinationCidrBlock", DEFAULT_ROUTE),
                ("GatewayId", &gateway_id),
            ],
            case,
        )
        .await;
    }
    subnet_id
}
