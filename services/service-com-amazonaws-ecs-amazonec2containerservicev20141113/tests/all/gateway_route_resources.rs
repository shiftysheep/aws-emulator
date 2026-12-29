// SPDX-License-Identifier: CC0-1.0

//! The infrastructure a gateway ROUTE reports, and the ONE set of resources every gateway read
//! names — driven end to end over HTTP, across the three services that own those resources.
//!
//! The rule under test: the load balancer, listener and security group a gateway manages are
//! identified by the records the services that OWN them hold, so every Amazon ECS read that
//! names that infrastructure — the gateway's own resource read (`DescribeGatewayResources`) and
//! the read of each route carried over it (`DescribeGatewayRoute`) — names the SAME resources,
//! and each identifier resolves in the service that answers for it.
//!
//! * `DescribeGatewayRoute` "describes a gateway route, including its status, the service it
//!   routes traffic to, and the service-specific infrastructure … that the gateway manages for
//!   it", and `GatewayRouteAlbResources` is "the Application Load Balancer resources that a
//!   gateway manages for a route".
//! * `DescribeGatewayResources` "returns the infrastructure that a gateway has created and
//!   manages, so that you can follow the traffic path from top-level shared resources, such as
//!   load balancers, to the service-specific resources represented as gateway routes" — the two
//!   reads are the two ends of one traffic path, so they cannot name different load balancers.
//! * "Responses include only the Amazon Resource Names (ARNs) of gateway-managed
//!   infrastructure. For the current state of a resource, describe it with the corresponding
//!   Amazon Web Services service (Elastic Load Balancing, Amazon EC2, …)": every ARN reported is
//!   asserted against the service that holds that resource.
//! * `GatewayRoute$serviceUrl` is "the URL for accessing the service, including the `https://`
//!   scheme" — the one value a client is handed and DIALS — so the authority it carries is an
//!   address this emulator answers on, asserted through the workspace's one reading of that
//!   question (`service_common::data_plane_addressing::authority_names_a_bound_socket`). Which
//!   address that is for each form a published load-balancer address takes is pinned beside the
//!   derivation itself, in this crate's `state::gateways::route_resources`.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so a response that is not computed from persisted state cannot pass.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, refusal,
    seed_awsvpc_subnets, string,
};
use crate::express_gateway_services::infrastructure_role;
use crate::load_balancer_target_groups::{elb_call, first_text};

/// The cluster, gateway, revision family and services this suite builds.
const CLUSTER: &str = "route-resources-main";
const GATEWAY: &str = "route-resources-gateway";
const FAMILY: &str = "route-resources-family";

/// The services behind the gateway and the service port each one's connector routes ingress
/// traffic to (`GatewayConnector$portName`), named by a `portMappings` entry of the revision
/// they deploy. Two of them, because the services behind a host-based SHARED load balancer share
/// it: both routes must name the one load balancer the gateway manages.
const SERVICES: [(&str, &str); 2] = [("route-resources-web", "http"), ("route-resources-api", "grpc")];

/// The refusal classes and sentences this read publishes.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const INVALID_ROUTE_ARN: &str = "The gateway route ARN is invalid";
const ROUTE_NOT_FOUND: &str = "Gateway route not found.";

/// A router carrying Amazon ECS beside the three services that OWN the resources a gateway
/// manages, over one shared engine: Elastic Load Balancing v2, which holds the load balancer, its
/// listener and the per-route rule on it; Amazon EC2, which holds the network they run in and the
/// security groups attached to them; and AWS Certificate Manager, which holds the certificate the
/// listener presents for the host a route is reached at.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(engine));
    router
}

/// A cluster, a gateway associated with it, the revision the services deploy, and one service
/// per row of [`SERVICES`] — each declaring the gateway connector that puts the gateway into
/// use. Answers the gateway's ARN.
async fn environment(case: &str) -> (MultiServiceRouter, String) {
    environment_placed_in(emulator(), awsvpc_network_configuration(), case).await
}

/// The same environment, built on `router` with its services placed by `network_configuration` —
/// which is what decides the security group the gateway manages each route's ingress rule in.
async fn environment_placed_in(
    router: MultiServiceRouter,
    network_configuration: Value,
    case: &str,
) -> (MultiServiceRouter, String) {
    let cluster = create_cluster(&router, CLUSTER, case).await;
    let created = ok(
        &router,
        "CreateGateway",
        json!({
            "name": GATEWAY,
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "scheme": "internet-facing" } },
        }),
        case,
    )
    .await;
    let gateway = string(&created, "gatewayArn", case);

    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container["portMappings"] = json!([
        { "name": SERVICES[0].1, "containerPort": 80, "protocol": "tcp" },
        { "name": SERVICES[1].1, "containerPort": 50051, "protocol": "tcp" },
    ]);
    ok(
        &router,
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
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": gateway, "cluster": cluster }),
        case,
    )
    .await;
    for (name, port_name) in SERVICES {
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": name,
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "networkConfiguration": network_configuration.clone(),
                "gatewayConnectors": [{ "portName": port_name }],
            }),
            case,
        )
        .await;
    }
    (router, gateway)
}

/// What `DescribeGatewayRoute` answers for `route_arn`.
async fn describe_route(router: &MultiServiceRouter, route_arn: &str, case: &str) -> Value {
    ok(
        router,
        "DescribeGatewayRoute",
        json!({ "gatewayRouteArn": route_arn }),
        case,
    )
    .await
}

/// The `hostSharedAlb` groups a route read reports, asserting the union carries that variant —
/// the one member `GatewayRouteResources` declares, and the type every gateway of this service
/// is of.
fn route_groups(answer: &Value, case: &str) -> Vec<Value> {
    list(&answer["gatewayRoute"]["resources"], "hostSharedAlb", case)
}

/// The gateway's own resource groups, once it has allocated the load balancer its routes are
/// carried over — looked for until it has, since that work is the CLOCK's ([`poll_until`]).
async fn settled_gateway_groups(
    router: &MultiServiceRouter,
    gateway: &str,
    case: &str,
) -> Vec<Value> {
    let answer = poll_until(
        case,
        "the gateway to report the load balancer it manages",
        || {
            ok(
                router,
                "DescribeGatewayResources",
                json!({ "gateway": gateway }),
                case,
            )
        },
        |answered| {
            !answered["gatewayResources"]["resources"]["hostSharedAlb"]
                .as_array()
                .map(Vec::is_empty)
                .unwrap_or(true)
        },
    )
    .await;
    list(
        &answer["gatewayResources"]["resources"],
        "hostSharedAlb",
        case,
    )
}

/// The routes of `gateway`, as the listing that reports them reports them: each route's ARN
/// beside the service it routes traffic to and the port it targets.
async fn routes_of(router: &MultiServiceRouter, gateway: &str, case: &str) -> Vec<Value> {
    let body = ok(
        router,
        "ListGatewayRoutes",
        json!({ "gateway": gateway }),
        case,
    )
    .await;
    let mut routes = list(&body, "gatewayRoutes", case);
    routes.sort_by_key(|route| string(route, "gatewayRouteArn", case));
    routes
}

#[tokio::test]
async fn every_route_of_a_gateway_names_the_infrastructure_the_gateway_manages() {
    let case = "the resources a gateway route reports";
    let (router, gateway) = environment(case).await;

    // The gateway's own report of what it manages: the one shared load balancer its routes are
    // carried over.
    let gateway_groups = settled_gateway_groups(&router, &gateway, case).await;
    assert_eq!(
        gateway_groups.len(),
        1,
        "case {case:?}: expected the one shared load balancer of a host-based gateway, got \
         {gateway_groups:?}"
    );
    let load_balancer = string(&gateway_groups[0], "loadBalancerArn", case);
    let listener = string(&gateway_groups[0], "listenerArn", case);
    let security_group = string(&gateway_groups[0], "securityGroup", case);

    // EVERY route the gateway carries, whichever service holds it and whichever port it targets,
    // reports that same load balancer, listener and security group: the rows span the services
    // behind one gateway and the ports they are reached on.
    let routes = routes_of(&router, &gateway, case).await;
    assert_eq!(
        routes.len(),
        SERVICES.len(),
        "case {case:?}: expected one route per service of the cluster, got {routes:?}"
    );
    for route in &routes {
        let route_arn = string(route, "gatewayRouteArn", case);
        let answered = describe_route(&router, &route_arn, case).await;
        let reported = &answered["gatewayRoute"];
        // The relation the route IS, as its own read reports it beside the listing.
        for member in [
            "gatewayRouteArn",
            "serviceArn",
            "serviceContainerPortName",
            "status",
        ] {
            assert_eq!(
                string(reported, member, case),
                string(route, member, case),
                "case {case:?}: expected the route read and the route listing to agree about \
                 {member} of {route_arn}, got {answered}"
            );
        }

        let groups = route_groups(&answered, case);
        assert_eq!(
            groups.len(),
            1,
            "case {case:?}: expected the route to be carried over the gateway's one load \
             balancer, got {answered}"
        );
        assert_eq!(
            (
                string(&groups[0], "loadBalancerArn", case),
                string(&groups[0], "listenerArn", case),
            ),
            (load_balancer.clone(), listener.clone()),
            "case {case:?}: expected the route {route_arn} to name the load balancer and \
             listener the gateway manages, got {answered}"
        );

        // "The ARNs of the security group" the gateway attaches to that load balancer, and of
        // the rules on it: the group is the one the gateway read reports by id, so the two
        // identify ONE group, and each rule ARN is one Amazon EC2 answers for.
        let groups_of_the_load_balancer = list(&groups[0], "loadBalancerSecurityGroups", case);
        assert_eq!(
            groups_of_the_load_balancer.len(),
            1,
            "case {case:?}: expected the one group the gateway manages for its load balancer, \
             got {answered}"
        );
        let group_arn = string(&groups_of_the_load_balancer[0], "arn", case);
        assert!(
            group_arn.ends_with(&format!("security-group/{security_group}")),
            "case {case:?}: expected the route's security-group ARN to name the group {security_group} \
             the gateway read reports, got {group_arn}"
        );
        let group_xml = crate::ecs_wire::ec2(
            &router,
            "DescribeSecurityGroups",
            &[("GroupId.1", security_group.as_str())],
            case,
        )
        .await;
        assert_eq!(
            crate::ecs_wire::xml_element(&group_xml, "groupId").as_deref(),
            Some(security_group.as_str()),
            "case {case:?}: expected Amazon EC2 to hold the security group {security_group}, got \
             {group_xml}"
        );
        let held_rules = crate::ecs_wire::ec2(
            &router,
            "DescribeSecurityGroupRules",
            &[
                ("Filter.1.Name", "group-id"),
                ("Filter.1.Value.1", security_group.as_str()),
            ],
            case,
        )
        .await;
        let held_rule_arns = crate::ecs_wire::xml_elements(&held_rules, "securityGroupRuleArn");
        let mut reported_rule_arns: Vec<String> =
            list(&groups_of_the_load_balancer[0], "ruleArns", case)
                .iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect();
        reported_rule_arns.sort();
        assert!(
            !reported_rule_arns.is_empty(),
            "case {case:?}: expected the gateway's own inbound rule on {security_group}, got \
             {answered}"
        );
        for reported_rule in &reported_rule_arns {
            assert!(
                held_rule_arns.contains(reported_rule),
                "case {case:?}: expected Amazon EC2 to hold the rule {reported_rule}, it holds \
                 {held_rule_arns:?}"
            );
        }
    }

    // And the load balancer and listener both reads name are the ones Elastic Load Balancing
    // itself answers for.
    let described = elb_call(
        &router,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", load_balancer.as_str())],
    )
    .await;
    assert_eq!(
        first_text(&described.1, "LoadBalancerArn").as_deref(),
        Some(load_balancer.as_str()),
        "case {case:?}: expected Elastic Load Balancing to hold {load_balancer}, got {}",
        described.1
    );
    let listeners = elb_call(
        &router,
        "DescribeListeners",
        &[("ListenerArns.member.1", listener.as_str())],
    )
    .await;
    assert_eq!(
        first_text(&listeners.1, "LoadBalancerArn").as_deref(),
        Some(load_balancer.as_str()),
        "case {case:?}: expected the listener {listener} to be the one on {load_balancer}, got {}",
        listeners.1
    );
}

#[tokio::test]
async fn a_route_read_refuses_a_value_that_addresses_no_route() {
    let case = "the requests a route read refuses";
    let (router, gateway) = environment(case).await;
    settled_gateway_groups(&router, &gateway, case).await;
    let routes = routes_of(&router, &gateway, case).await;
    let held = string(&routes[0], "gatewayRouteArn", case);

    // A value that is in NO form a gateway route's ARN takes addresses no route in any account:
    // the rows span a bare name, another resource type of this service, another service's
    // namespace, and a route ARN cut short of the segments one carries.
    let truncated = held.rsplit_once('/').map(|(head, _)| head.to_string());
    for identifier in [
        "not-a-route".to_string(),
        format!("arn:aws:ecs:us-west-2:000000000000:gateway/{GATEWAY}/00000001"),
        format!("arn:aws:ecs:us-west-2:000000000000:cluster/{CLUSTER}"),
        "arn:aws:elasticloadbalancing:us-west-2:000000000000:gateway-route/a/b/c".to_string(),
        truncated.unwrap_or_default(),
        format!("{held}/extra"),
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayRoute",
            json!({ "gatewayRouteArn": identifier }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, INVALID_ROUTE_ARN),
            "case {case:?}: expected the value {identifier:?} to address no gateway route"
        );
    }

    // And a WELL-FORMED route ARN this account holds no route under is the absence this read
    // models an error for, rather than a malformed identifier — including one that names another
    // Region's or another account's route, which this account holds none of either.
    let absent = held
        .rsplit_once('/')
        .map(|(head, _)| format!("{head}/00000000-0000-4000-8000-000000000000"));
    for identifier in [
        absent.unwrap_or_default(),
        format!("arn:aws:ecs:us-west-2:000000000000:gateway-route/{GATEWAY}/00000001/00000002"),
        held.replacen("us-west-2", "eu-west-1", 1),
        held.replacen("000000000000", "123456789012", 1),
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayRoute",
            json!({ "gatewayRouteArn": identifier }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (RESOURCE_NOT_FOUND, ROUTE_NOT_FOUND),
            "case {case:?}: expected the ARN {identifier:?} to name no route of this account"
        );
    }
}

/// One `x-amz-json-1.1` call to AWS Certificate Manager through the shared router, the way a
/// client makes it: the certificate a route reports is read back through THAT service's own API,
/// never out of a store by hand.
async fn acm(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "acm.us-west-2.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/us-west-2\
             /acm/aws4_request, SignedHeaders=host;x-amz-target, Signature=00",
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A security group of the account's own, created through Amazon EC2's own API in a VPC of its
/// own: the group a service's `awsvpcConfiguration` places its tasks in, and so the group the
/// gateway manages that service's route ingress rule in.
async fn service_security_group(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = crate::ecs_wire::ec2(
        router,
        "CreateVpc",
        &[("CidrBlock", "10.0.0.0/16")],
        case,
    )
    .await;
    let vpc_id = crate::ecs_wire::xml_element(&vpc, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: expected Amazon EC2 to create a VPC, got {vpc}"));
    let group = crate::ecs_wire::ec2(
        router,
        "CreateSecurityGroup",
        &[
            ("GroupName", "route-resources-service"),
            ("GroupDescription", "the group the service runs in"),
            ("VpcId", vpc_id.as_str()),
        ],
        case,
    )
    .await;
    crate::ecs_wire::xml_element(&group, "groupId").unwrap_or_else(|| {
        panic!("case {case:?}: expected Amazon EC2 to create a security group, got {group}")
    })
}

/// The route's own resources, once the gateway has created them — looked for until it has, since
/// that work is the CLOCK's, exactly as the load balancer they sit on is ([`poll_until`]).
async fn settled_route_resources(
    router: &MultiServiceRouter,
    route_arn: &str,
    case: &str,
) -> Value {
    poll_until(
        case,
        "the route to report the infrastructure the gateway manages for it",
        || describe_route(router, route_arn, case),
        |answered| {
            answered["gatewayRoute"]["resources"]["hostSharedAlb"][0]["listenerRuleArn"].is_string()
        },
    )
    .await
}

#[tokio::test]
async fn a_route_reports_the_resources_the_gateway_provisioned_for_it() {
    let case = "the per-route infrastructure a gateway manages";
    // The group is created before the services are, so the services really place their tasks in a
    // group Amazon EC2 holds — the group the gateway's ingress rule goes in.
    let router = emulator();
    let group_id = service_security_group(&router, case).await;
    let placement = json!({
        "awsvpcConfiguration": {
            "subnets": [crate::ecs_wire::AWSVPC_SUBNET],
            "securityGroups": [group_id],
        }
    });
    let (router, gateway) = environment_placed_in(router, placement, case).await;
    let gateway_groups = settled_gateway_groups(&router, &gateway, case).await;
    let load_balancer = string(&gateway_groups[0], "loadBalancerArn", case);
    let listener = string(&gateway_groups[0], "listenerArn", case);

    // The address the gateway's load balancer publishes, as the service that owns it reports it:
    // the URL every route of that gateway is reached at is that address under `https://`.
    let described = elb_call(
        &router,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", load_balancer.as_str())],
    )
    .await;
    let dns_name = first_text(&described.1, "DNSName").unwrap_or_default();

    // The rules the gateway's listener carries, as Elastic Load Balancing answers for them.
    let rules = elb_call(
        &router,
        "DescribeRules",
        &[("ListenerArn", listener.as_str())],
    )
    .await;
    let held_rule_arns = crate::ecs_wire::xml_elements(&rules.1, "RuleArn");

    // EVERY route of the gateway, whichever service holds it and whichever port it targets,
    // reports resources of its OWN — and each one resolves in the service that holds it.
    let routes = routes_of(&router, &gateway, case).await;
    let mut rule_arns: Vec<String> = Vec::new();
    let mut certificate_arns: Vec<String> = Vec::new();
    for route in &routes {
        let route_arn = string(route, "gatewayRouteArn", case);
        let answered = settled_route_resources(&router, &route_arn, case).await;
        let reported = &answered["gatewayRoute"];

        // `serviceUrl`: "The URL for accessing the service, including the `https://` scheme" —
        // the address the gateway's load balancer publishes, which is a socket THIS EMULATOR
        // answers on, since a client that reads the member opens a connection to it.
        let service_url = string(reported, "serviceUrl", case);
        assert_eq!(
            service_url,
            format!("https://{dns_name}"),
            "case {case:?}: expected the route {route_arn} to be reached at the address its \
             gateway's load balancer publishes, got {service_url:?}"
        );
        let published_authority =
            ::service_common::data_plane_addressing::url_authority(&service_url);
        assert!(
            ::service_common::data_plane_addressing::authority_names_a_bound_socket(
                published_authority
            ),
            "case {case:?}: expected the route {route_arn} to publish an address this emulator \
             answers on, got {service_url:?}"
        );

        let groups = route_groups(&answered, case);
        let rule_arn = string(&groups[0], "listenerRuleArn", case);
        assert!(
            held_rule_arns.contains(&rule_arn),
            "case {case:?}: expected Elastic Load Balancing to hold the listener rule {rule_arn} \
             of {route_arn}, it holds {held_rule_arns:?}"
        );
        rule_arns.push(rule_arn);

        // The certificate the listener presents for that host is one AWS Certificate Manager
        // answers for, and it covers the host the route is reached at.
        let certificate_arn = string(&groups[0], "acmCertificateArn", case);
        let (status, certificate) = acm(
            &router,
            "DescribeCertificate",
            json!({ "CertificateArn": certificate_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Certificate Manager to hold {certificate_arn}, got \
             {certificate}"
        );
        assert_eq!(
            certificate["Certificate"]["Status"].as_str(),
            Some("ISSUED"),
            "case {case:?}: expected the gateway's certificate to be issued, got {certificate}"
        );
        certificate_arns.push(certificate_arn);

        // "The ARN of the service security group in which the gateway manages the ingress rule
        // for this route": the group the SERVICE places its tasks in, which Amazon EC2 holds.
        let service_group_arn = string(&groups[0], "serviceSecurityGroupArn", case);
        assert!(
            service_group_arn.ends_with(&format!("security-group/{group_id}")),
            "case {case:?}: expected the route {route_arn} to name the group {group_id} its \
             service runs in, got {service_group_arn}"
        );
        let group_xml = crate::ecs_wire::ec2(
            &router,
            "DescribeSecurityGroups",
            &[("GroupId.1", group_id.as_str())],
            case,
        )
        .await;
        assert_eq!(
            crate::ecs_wire::xml_element(&group_xml, "groupId").as_deref(),
            Some(group_id.as_str()),
            "case {case:?}: expected Amazon EC2 to hold the service group {group_id}, got \
             {group_xml}"
        );
        // And the rule the gateway manages in it admits the port the route targets, from the
        // group the gateway's own load balancer runs under.
        let rules_of_the_group = crate::ecs_wire::ec2(
            &router,
            "DescribeSecurityGroupRules",
            &[
                ("Filter.1.Name", "group-id"),
                ("Filter.1.Value.1", group_id.as_str()),
            ],
            case,
        )
        .await;
        assert!(
            !crate::ecs_wire::xml_elements(&rules_of_the_group, "securityGroupRuleArn").is_empty(),
            "case {case:?}: expected the gateway's own ingress rule in {group_id}, got \
             {rules_of_the_group}"
        );
    }

    // One listener rule per ROUTE, each forwarding to that route's own target group, and ONE
    // certificate for the whole gateway: the host is the name its one load balancer publishes, so
    // every route carried over it is reached under that certificate.
    rule_arns.sort();
    rule_arns.dedup();
    assert_eq!(
        rule_arns.len(),
        routes.len(),
        "case {case:?}: expected one listener rule per route, got {rule_arns:?}"
    );
    certificate_arns.sort();
    certificate_arns.dedup();
    assert_eq!(
        certificate_arns.len(),
        1,
        "case {case:?}: expected the routes of one gateway to be reached under the certificate \
         of its one published host, got {certificate_arns:?}"
    );

    // And the certificate is the LOAD BALANCER's, not one route's: taking one service of the two
    // away takes its route and that route's own rule with it, and leaves the surviving route
    // reporting a certificate AWS Certificate Manager still answers for.
    let (gone, surviving) = {
        let route_of = |name: &str| {
            routes
                .iter()
                .find(|route| string(route, "serviceArn", case).ends_with(&format!("/{name}")))
                .map(|route| string(route, "gatewayRouteArn", case))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a route for the service {name}, got {routes:?}")
                })
        };
        (route_of(SERVICES[0].0), route_of(SERVICES[1].0))
    };
    ok(
        &router,
        "DeleteService",
        json!({ "cluster": CLUSTER, "service": SERVICES[0].0, "force": true }),
        case,
    )
    .await;
    // The removal is the CLOCK's, so it is looked for until the route the deleted service held is
    // gone — which is the refusal that read models for a route this account no longer holds.
    poll_until(
        case,
        "the route of the deleted service to be gone",
        || {
            let gone = gone.clone();
            let asked = &router;
            async move {
                let (_status, parsed) = crate::ecs_wire::answered(
                    asked,
                    "DescribeGatewayRoute",
                    json!({ "gatewayRouteArn": gone }),
                )
                .await;
                parsed
            }
        },
        |answered| {
            answered["__type"]
                .as_str()
                .unwrap_or_default()
                .contains(RESOURCE_NOT_FOUND)
        },
    )
    .await;
    let after = describe_route(&router, &surviving, case).await;
    let left = route_groups(&after, case);
    let kept = string(&left[0], "acmCertificateArn", case);
    assert_eq!(
        kept, certificate_arns[0],
        "case {case:?}: expected the surviving route to keep the gateway's certificate, got \
         {after}"
    );
    let (status, certificate) = acm(
        &router,
        "DescribeCertificate",
        json!({ "CertificateArn": kept }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AWS Certificate Manager to still hold {kept} once one route of \
         the gateway is gone, got {certificate}"
    );
    let still_held = elb_call(
        &router,
        "DescribeRules",
        &[("ListenerArn", listener.as_str())],
    )
    .await;
    let held_now = crate::ecs_wire::xml_elements(&still_held.1, "RuleArn");
    let kept_rule = string(&left[0], "listenerRuleArn", case);
    assert!(
        held_now.contains(&kept_rule),
        "case {case:?}: expected Elastic Load Balancing to still hold the surviving route's rule \
         {kept_rule}, it holds {held_now:?}"
    );
}
