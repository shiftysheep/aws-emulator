// SPDX-License-Identifier: CC0-1.0

//! An Amazon ECS blue/green cutover that moves the whole route in ONE increment always
//! COMPLETES: the deployment reaches a terminal status and the service's PRIMARY task set is
//! the replacement one, running the revision the deployment's AppSpec declared.
//!
//! RULE: `CreateDeployment` states what a deployment of the Amazon ECS compute platform does —
//! "CodeDeploy installs an updated version of the application as a new replacement task set
//! and reroutes production traffic from the original application task set to the replacement
//! task set" — and a deployment configuration's `trafficRoutingConfig` only decides the
//! INCREMENTS that reroute is made in (`smithy_query(query="shape",shape="TrafficRoutingType")`:
//! AllAtOnce | TimeBasedCanary | TimeBasedLinear). So a deployment whose configuration
//! describes a single increment performs that whole reroute at once and then ends: every
//! listener its deployment group's `prodTrafficRoute` names — "The path used by a load
//! balancer to route production traffic when an Amazon ECS deployment is complete" — forwards
//! to the other target group of the group's pair, Amazon ECS reports the replacement task set
//! as the `PRIMARY` one on the declared revision, and a client polling `GetDeployment` is
//! answered `Succeeded` with a `completeTime` rather than left polling. A caller therefore
//! never has to know HOW the single increment was named for the cutover to finish.
//!
//! The rows differ along what the rule generalises over: how that single increment is named —
//! the predefined all-at-once configuration of the platform, a configuration this account
//! created whose `trafficRoutingConfig.type` is `AllAtOnce`, and no configuration named at all,
//! which leaves the server-side default to decide — and what the deployment group says becomes
//! of the original environment once the cutover is done (`InstanceAction`,
//! `smithy_query(query="shape",shape="InstanceAction")`: TERMINATE | KEEP_ALIVE), which decides
//! what happens AFTER the reroute and so must not decide whether it is made.
//!
//! Each row stands up its own network, cluster, revisions, target groups, listener and service
//! on an emulator of its own, through the front door of the service that owns each resource —
//! Amazon EC2 for the network, Elastic Load Balancing v2 for the groups and the listener,
//! Amazon ECS for the cluster and the service — so what is read back is what each service
//! persisted. Which terminal status a deployment that could NOT act reaches is asserted in
//! `ecs_blue_green_deployment_outcome.rs`, and the increments a time-based configuration paces
//! the same reroute over in
//! `core/router/tests/all/codedeploy_ecs_blue_green_moves_the_production_listener.rs`; what this
//! suite adds is that the single-increment cutover COMPLETES however that increment was asked
//! for.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{all_at_once_config, terminal_deployment, Emulator};
use crate::ecs_blue_green_deployment_outcome::production_groups;
use crate::ecs_service_resolution::{given_ecs_service, given_network, CODE_DEPLOY_CONTROLLER};
use crate::server_platform_instance_deployments::element;

/// The cluster every row's service lives in.
const CLUSTER: &str = "cutover";

/// The container and the port the revision [`given_ecs_service`] registers serves on, which is
/// what the AppSpec below binds the replacement task set to.
const CONTAINER: &str = "web";
const CONTAINER_PORT: i64 = 80;

/// The name of the second group of every row's pair: the one the traffic moves ONTO.
const REPLACEMENT_GROUP: &str = "tg-replacement";

/// The slot [`given_ecs_service`] places each row's own target group and listener on. Every row
/// has an emulator to itself, so they all take the same one.
const SLOT: usize = 1;

/// The terminal `DeploymentStatus` a deployment that carried its cutover out reaches
/// (`smithy_query(query="shape",shape="DeploymentStatus")`).
const SUCCEEDED: &str = "Succeeded";

/// The `TaskSet$status` of the task set that is serving the production traffic.
const PRIMARY: &str = "PRIMARY";

/// How a row's deployment names the single increment its whole reroute is made in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SingleIncrement {
    /// The predefined all-at-once configuration of the Amazon ECS platform.
    ThePredefinedConfiguration,
    /// A deployment configuration this account creates, whose `trafficRoutingConfig.type` is
    /// `AllAtOnce`.
    AConfigurationOfThisAccount,
    /// None at all: neither the request nor the deployment group names one, so the server-side
    /// default for the platform decides.
    TheServerSideDefault,
}

/// One row: how the single increment is named, and what the group says becomes of the original
/// environment once the cutover is done.
struct Row {
    case: &'static str,
    /// The names this row's own resources take, so a failure names the row it came from.
    slug: &'static str,
    service_name: &'static str,
    named: SingleIncrement,
    /// The `InstanceAction` the group's `terminateBlueInstancesOnDeploymentSuccess` states.
    original_environment_action: &'static str,
}

const ROWS: [Row; 3] = [
    Row {
        case: "the predefined all-at-once configuration of the platform",
        slug: "predefined",
        service_name: "predefined",
        named: SingleIncrement::ThePredefinedConfiguration,
        original_environment_action: "TERMINATE",
    },
    Row {
        case: "an all-at-once configuration this account created",
        slug: "ownconfig",
        service_name: "ownconfig",
        named: SingleIncrement::AConfigurationOfThisAccount,
        original_environment_action: "TERMINATE",
    },
    Row {
        case: "no configuration named at all, with the original environment kept alive",
        slug: "defaulted",
        service_name: "defaulted",
        named: SingleIncrement::TheServerSideDefault,
        original_environment_action: "KEEP_ALIVE",
    },
];

#[tokio::test]
async fn a_cutover_under_the_predefined_configuration_completes() {
    the_cutover_completes(&ROWS[0]).await;
}

#[tokio::test]
async fn a_cutover_under_this_accounts_own_configuration_completes() {
    the_cutover_completes(&ROWS[1]).await;
}

#[tokio::test]
async fn a_cutover_under_the_server_side_default_completes() {
    the_cutover_completes(&ROWS[2]).await;
}

/// Run ONE row: stand its resources up, deploy a new revision, and read the outcome, the
/// production route and the task set Amazon ECS reports as serving it.
async fn the_cutover_completes(row: &Row) {
    let case = row.case;
    let fixture = given_deployment(row).await;
    let emulator = &fixture.emulator;

    // A client polling `GetDeployment` is answered a terminal status, which for a deployment
    // that performed the reroute it describes is `Succeeded`.
    let info = terminal_deployment(emulator, &fixture.deployment_id, case).await;
    assert_eq!(
        info["status"].as_str(),
        Some(SUCCEEDED),
        "case {case:?}: a deployment that moved the production traffic in one increment ends \
         {SUCCEEDED:?}, got {info}"
    );
    assert!(
        info["completeTime"].is_number(),
        "case {case:?}: a deployment that reached a terminal status carries the instant it \
         completed, got {info}"
    );
    assert!(
        info["errorInformation"].is_null(),
        "case {case:?}: a deployment that did what it described reports no error, got {info}"
    );

    // The listener the group's `prodTrafficRoute` names carries the production traffic to the
    // replacement group now, and to it alone.
    let forwarded = production_groups(emulator, &fixture.listener).await;
    assert_eq!(
        forwarded,
        BTreeSet::from([fixture.replacement_group.clone()]),
        "case {case:?}: expected the production listener to forward to {:?} alone, got \
         {forwarded:?}",
        fixture.replacement_group
    );

    // And the cutover is backed by the task set Amazon ECS itself holds: the one serving the
    // production traffic is the replacement, pinned to the revision the AppSpec declared.
    let described = emulator
        .ecs_ok(
            "DescribeServices",
            json!({"cluster": CLUSTER, "services": [row.service_name]}),
        )
        .await;
    let serving: Vec<&Value> = described["services"][0]["taskSets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|task_set| task_set["status"].as_str() == Some(PRIMARY))
        .collect();
    assert_eq!(
        serving.len(),
        1,
        "case {case:?}: exactly one task set serves the production traffic, got {described}"
    );
    assert_eq!(
        serving[0]["taskDefinition"].as_str(),
        Some(fixture.replacement_revision.as_str()),
        "case {case:?}: the task set serving production traffic runs the revision the AppSpec \
         named, got {described}"
    );
}

/// Everything one row stands up, and the deployment it created on it.
struct Fixture {
    emulator: Emulator,
    /// The other group of the pair, which the traffic moves onto.
    replacement_group: String,
    /// The listener the group's `prodTrafficRoute` names.
    listener: String,
    /// The revision the deployment's AppSpec declares for the replacement task set.
    replacement_revision: String,
    deployment_id: String,
}

/// Stand up one row's resources through each owner's own front door and create its deployment.
async fn given_deployment(row: &Row) -> Fixture {
    let case = row.case;
    let emulator = Emulator::with_ecs();
    let network = given_network(&emulator, row.slug).await;
    given_ecs_service(
        &emulator,
        &network,
        CLUSTER,
        row.service_name,
        CODE_DEPLOY_CONTROLLER,
        SLOT,
    )
    .await;

    // The target group the service serves the production traffic through, and the listener that
    // carries it, read out of Elastic Load Balancing v2 itself.
    let described = emulator.elbv2_ok("DescribeTargetGroups", &[]).await;
    let original_group = read(&described, "TargetGroupArn");
    let original_name = read(&described, "TargetGroupName");
    let vpc = read(&described, "VpcId");
    let load_balancer = read(
        &emulator.elbv2_ok("DescribeLoadBalancers", &[]).await,
        "LoadBalancerArn",
    );
    let listener = read(
        &emulator
            .elbv2_ok(
                "DescribeListeners",
                &[("LoadBalancerArn", load_balancer.as_str())],
            )
            .await,
        "ListenerArn",
    );

    // "One is associated with the original task set. The second is associated with the task set
    // that serves traffic after the deployment is complete": the other group of the pair.
    let port = CONTAINER_PORT.to_string();
    let replacement_group = read(
        &emulator
            .elbv2_ok(
                "CreateTargetGroup",
                &[
                    ("Name", REPLACEMENT_GROUP),
                    ("Protocol", "HTTP"),
                    ("Port", port.as_str()),
                    ("TargetType", "ip"),
                    ("VpcId", vpc.as_str()),
                    ("HealthCheckProtocol", "HTTP"),
                    ("HealthCheckPath", "/"),
                ],
            )
            .await,
        "TargetGroupArn",
    );

    // Before the deployment, the production listener carries the traffic to the group the
    // service was created behind: that is the cutover's original side.
    let forwarded = production_groups(&emulator, &listener).await;
    assert_eq!(
        forwarded,
        BTreeSet::from([original_group.clone()]),
        "case {case:?}: expected the production listener to forward to the service's own target \
         group before the deployment, got {forwarded:?}"
    );

    // The revision the deployment installs: a second revision of the family the service's own
    // task set runs.
    let family = format!("{CLUSTER}-{}", row.service_name);
    let registered = emulator
        .ecs_ok(
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "portMappings": [{"containerPort": CONTAINER_PORT, "protocol": "tcp"}],
                }],
            }),
        )
        .await;
    let replacement_revision = registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no revision in {registered}"))
        .to_string();

    // The application, the configuration the row deploys under where that is one of this
    // account's own, and the deployment group.
    let application = format!("{}-app", row.slug);
    let group = format!("{}-dg", row.slug);
    let own_config = format!("{}-allatonce", row.slug);
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "ECS"}),
        )
        .await;
    if row.named == SingleIncrement::AConfigurationOfThisAccount {
        emulator
            .ok(
                "CreateDeploymentConfig",
                json!({
                    "deploymentConfigName": own_config,
                    "computePlatform": "ECS",
                    // `AllAtOnce` "shifts all traffic in one step", so it carries neither
                    // incremental configuration.
                    "trafficRoutingConfig": {"type": "AllAtOnce"},
                }),
            )
            .await;
    }
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": "arn:aws:iam::123456789012:role/CodeDeployRole",
                "deploymentStyle": {
                    "deploymentType": "BLUE_GREEN",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
                "blueGreenDeploymentConfiguration": {
                    "terminateBlueInstancesOnDeploymentSuccess": {
                        "action": row.original_environment_action,
                        "terminationWaitTimeInMinutes": 0,
                    },
                    // Continuing straight away is the option that leaves each row here about
                    // the cutover rather than about a wait a caller asked for.
                    "deploymentReadyOption": {
                        "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                        "waitTimeInMinutes": 0,
                    },
                },
                "ecsServices": [{"clusterName": CLUSTER, "serviceName": row.service_name}],
                "loadBalancerInfo": {
                    "targetGroupPairInfoList": [{
                        "targetGroups": [{"name": original_name}, {"name": REPLACEMENT_GROUP}],
                        // "Production traffic route must have exactly one listener Arn": the
                        // one the service is reached through.
                        "prodTrafficRoute": {"listenerArns": [listener]},
                    }],
                },
            }),
        )
        .await;

    // The deployment itself: its revision IS the AppSpec, and what that declares is the
    // replacement task set.
    let app_spec = format!(
        "version: 0.0\n\
         Resources:\n\
         \x20 - TargetService:\n\
         \x20     Type: AWS::ECS::Service\n\
         \x20     Properties:\n\
         \x20       TaskDefinition: {replacement_revision}\n\
         \x20       LoadBalancerInfo:\n\
         \x20         ContainerName: {CONTAINER}\n\
         \x20         ContainerPort: {CONTAINER_PORT}\n"
    );
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "revision": {
            "revisionType": "AppSpecContent",
            "appSpecContent": {"content": app_spec},
        },
    });
    // How this row names the single increment, which is the only thing the rows differ on in
    // the request itself.
    match row.named {
        SingleIncrement::ThePredefinedConfiguration => {
            let predefined = all_at_once_config("ECS")
                .unwrap_or_else(|| panic!("case {case:?}: the ECS platform has a built-in"));
            request["deploymentConfigName"] = json!(predefined);
        }
        SingleIncrement::AConfigurationOfThisAccount => {
            request["deploymentConfigName"] = json!(own_config);
        }
        SingleIncrement::TheServerSideDefault => {}
    }
    let created = emulator.ok("CreateDeployment", request).await;
    let deployment_id = created["deploymentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no deploymentId in {created}"))
        .to_string();

    Fixture {
        emulator,
        replacement_group,
        listener,
        replacement_revision,
        deployment_id,
    }
}

/// The text of the first `<tag>` of a query-protocol answer, which every id above is read out
/// of.
fn read(body: &str, tag: &str) -> String {
    element(body, tag).unwrap_or_else(|| panic!("no <{tag}> in {body}"))
}
