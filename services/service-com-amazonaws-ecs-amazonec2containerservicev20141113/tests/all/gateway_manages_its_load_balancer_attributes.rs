// SPDX-License-Identifier: CC0-1.0

//! The settings a GATEWAY states for the load balancers it manages, and where a client reads
//! them back.
//!
//! RULE under test: **a setting a gateway's own configuration states about the HTTP its load
//! balancers serve is a setting of those load balancers, carried in the attribute collection
//! Elastic Load Balancing reports for them — so a gateway created with an
//! `hostSharedAlb.httpDesync` mode manages a load balancer whose
//! `routing.http.desync_mitigation_mode` is that mode, and an `UpdateGateway` that states
//! another moves the attribute to it.**
//!
//! The grounds. `UpdateGateway` is explicit about where the change lands: "the changes are
//! applied to each load balancer the gateway manages". `DescribeGatewayResources` is explicit
//! about who answers for those load balancers: "Responses include only the Amazon Resource Names
//! (ARNs) of gateway-managed infrastructure. For the current state of a resource, describe it
//! with the corresponding Amazon Web Services service (Elastic Load Balancing, Amazon EC2, or
//! Amazon Web Services Certificate Manager)." And the two members name ONE setting:
//! `HostSharedAlbConfiguration$httpDesync` is the desync mitigation mode the gateway's balancers
//! run under and Elastic Load Balancing's `routing.http.desync_mitigation_mode` is "how the load
//! balancer handles requests that might pose a security risk to your application", both carrying
//! `monitor`, `defensive` and `strictest` and both defaulting to `defensive`.
//!
//! Three crates are mounted on ONE shared engine for it, the way the production router mounts
//! them: Amazon ECS holds the gateway, Elastic Load Balancing v2 holds the load balancer and the
//! attribute a client reads back, and Amazon EC2 holds the network and the security group it is
//! attached to. The attribute is read through that service's OWN `DescribeLoadBalancerAttributes`,
//! so a test that only asked Amazon ECS what it had stored would be asserting nothing.
//!
//! The rows differ along what the rule generalises over: every value `httpDesync` admits, as the
//! mode the gateway is CREATED with and as the mode an update MOVES it to — including the one a
//! configuration that states none takes, which is the default both members share.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, ok, poll_until, seed_awsvpc_subnets, string,
};
use crate::express_gateway_services::infrastructure_role;
use crate::load_balancer_target_groups::{all_texts, elb_call, first_text};

/// The cluster, gateway, task-definition family and service every row of this suite builds.
const CLUSTER: &str = "desync-main";
const GATEWAY: &str = "desync-gateway";
const FAMILY: &str = "desync-family";
const SERVICE: &str = "desync-web";

/// The service port the connector routes ingress traffic to, named by a `portMappings` entry of
/// the revision the service deploys.
const PORT_NAME: &str = "http";

/// The Elastic Load Balancing attribute a gateway's `httpDesync` names
/// (`LoadBalancerAttribute$Key`).
const DESYNC_ATTRIBUTE: &str = "routing.http.desync_mitigation_mode";

/// The three values both members carry, and the one a configuration that states none takes:
/// `HostSharedAlbConfiguration$httpDesync` ("The default is `defensive`") and
/// `routing.http.desync_mitigation_mode` ("The possible values are monitor, defensive, and
/// strictest. The default is defensive").
const DESYNC_MODES: [&str; 3] = ["monitor", "defensive", "strictest"];
const DEFAULT_DESYNC_MODE: &str = "defensive";

/// A router carrying Amazon ECS beside the two services that OWN the resources a gateway
/// manages, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // The subnets the service's own `awsvpc` placement names; the gateway's load balancers run
    // in the account's DEFAULT VPC, which Amazon EC2 materialises itself.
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
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(engine));
    router
}

/// A gateway created with the `httpDesync` mode `created` states, with a service of an
/// associated cluster using it — everything one row deploys.
async fn gateway_in_use(created: Option<&str>, case: &str) -> (MultiServiceRouter, String) {
    let router = emulator();
    let cluster = create_cluster(&router, CLUSTER, case).await;
    let mut configuration = json!({ "scheme": "internet-facing" });
    if let Some(mode) = created {
        configuration["httpDesync"] = json!(mode);
    }
    let gateway = string(
        &ok(
            &router,
            "CreateGateway",
            json!({
                "name": GATEWAY,
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": configuration },
            }),
            case,
        )
        .await,
        "gatewayArn",
        case,
    );
    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container["portMappings"] = json!([
        { "name": PORT_NAME, "containerPort": 80, "protocol": "tcp" },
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
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "networkConfiguration": awsvpc_network_configuration(),
            "gatewayConnectors": [{ "portName": PORT_NAME }],
        }),
        case,
    )
    .await;
    (router, gateway)
}

/// The ARN of the load balancer the gateway MANAGES, looked for until it has one: the load
/// balancer is created with the gateway's first route, which the CLOCK carries out.
async fn managed_load_balancer(router: &MultiServiceRouter, gateway: &str, case: &str) -> String {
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
            answered["gatewayResources"]["resources"]["hostSharedAlb"][0]["loadBalancerArn"]
                .as_str()
                .is_some()
        },
    )
    .await;
    answer["gatewayResources"]["resources"]["hostSharedAlb"][0]["loadBalancerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a managed load balancer, got {answer}"))
        .to_string()
}

/// The value Elastic Load Balancing reports for `key` on `load_balancer`, through that service's
/// OWN `DescribeLoadBalancerAttributes`.
async fn attribute(
    router: &MultiServiceRouter,
    load_balancer: &str,
    key: &str,
    case: &str,
) -> String {
    let (status, body) = elb_call(
        router,
        "DescribeLoadBalancerAttributes",
        &[("LoadBalancerArn", load_balancer)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeLoadBalancerAttributes must answer 200, got {status} with {body}"
    );
    let keys = all_texts(&body, "Key");
    let values = all_texts(&body, "Value");
    keys.iter()
        .position(|held| held == key)
        .and_then(|at| values.get(at).cloned())
        .unwrap_or_else(|| panic!("case {case:?}: no {key} in {body}"))
}

/// Look again at `load_balancer` until it carries `expected` for the desync attribute.
async fn attribute_reaching(
    router: &MultiServiceRouter,
    load_balancer: &str,
    expected: &str,
    case: &str,
) {
    let held = poll_until(
        case,
        "the managed load balancer to carry the gateway's desync mitigation mode",
        || async { json!(attribute(router, load_balancer, DESYNC_ATTRIBUTE, case).await) },
        |read| read.as_str() == Some(expected),
    )
    .await;
    assert_eq!(
        held.as_str(),
        Some(expected),
        "case {case:?}: expected the managed load balancer to carry {expected:?}, got {held}"
    );
}

/// RULE: the mode a gateway is created with is the mode its managed load balancer carries, and an
/// update that states another moves the balancer's own attribute to it.
#[tokio::test]
async fn a_gateways_desync_mode_is_the_mode_its_managed_load_balancer_carries() {
    // Each row: the mode the gateway is created with (`None` for a configuration that states
    // none, which takes the default both members share) and the mode an update moves it to.
    let rows: &[(&str, Option<&str>, &str)] = &[
        (
            "created monitoring, updated to the strictest mode",
            Some(DESYNC_MODES[0]),
            DESYNC_MODES[2],
        ),
        (
            "created strictest, updated to monitoring",
            Some(DESYNC_MODES[2]),
            DESYNC_MODES[0],
        ),
        (
            "created with no mode at all, updated to monitoring",
            None,
            DESYNC_MODES[0],
        ),
        (
            "created defensive, updated to the same mode",
            Some(DESYNC_MODES[1]),
            DESYNC_MODES[1],
        ),
    ];
    for (case, created, updated) in rows {
        let (router, gateway) = gateway_in_use(*created, case).await;
        let load_balancer = managed_load_balancer(&router, &gateway, case).await;
        // Created: the balancer carries the mode the gateway states, which for a configuration
        // that states none is the default both members share.
        attribute_reaching(
            &router,
            &load_balancer,
            created.unwrap_or(DEFAULT_DESYNC_MODE),
            case,
        )
        .await;
        // And the update moves it, whichever direction it moves it in.
        ok(
            &router,
            "UpdateGateway",
            json!({
                "gateway": gateway,
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "httpDesync": updated } },
            }),
            case,
        )
        .await;
        attribute_reaching(&router, &load_balancer, updated, case).await;
        // The load balancer the gateway manages is the one Elastic Load Balancing answers for,
        // so the attribute just read belongs to a balancer that service holds.
        let (status, described) = elb_call(
            &router,
            "DescribeLoadBalancers",
            &[("LoadBalancerArns.member.1", &load_balancer)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeLoadBalancers must answer for the managed load balancer, got \
             {status} with {described}"
        );
        assert_eq!(
            first_text(&described, "LoadBalancerArn").as_deref(),
            Some(load_balancer.as_str()),
            "case {case:?}: expected Elastic Load Balancing to report the managed load balancer, \
             got {described}"
        );
    }
}
