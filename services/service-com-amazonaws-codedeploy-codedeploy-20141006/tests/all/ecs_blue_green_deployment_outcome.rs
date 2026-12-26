// SPDX-License-Identifier: CC0-1.0

//! What a deployment on the Amazon ECS compute platform ENDS AS, and what it leaves the
//! production traffic route as.
//!
//! RULE: such a deployment always reaches a TERMINAL status, and which one is what it DID.
//! `CreateDeployment` states what it does: "CodeDeploy installs an updated version of the
//! application as a new replacement task set and reroutes production traffic from the
//! original application task set to the replacement task set." So a deployment that
//! performed that reroute ends `Succeeded`, with the `prodTrafficRoute` listeners — "The
//! path used by a load balancer to route production traffic when an Amazon ECS deployment is
//! complete" — forwarding to the OTHER target group of the group's pair and the replacement
//! task set serving the traffic; and a deployment that could NOT perform it, because a
//! resource it has to write to is not one the owning service holds, ends `Failed`, carrying
//! an `errorInformation` whose `code` is the `ErrorCode` for what it could not act on and
//! whose message names that resource, with the production route left exactly where it was.
//! Either way a caller polling `GetDeployment` is answered a terminal status with a
//! `completeTime` rather than left waiting.
//!
//! The rows differ along what the deployment finds when its first step falls due: everything
//! the group names, no Amazon ECS service to install the replacement task set in, and no
//! replacement target group to move the route onto. Each row stands up its own network,
//! cluster, revisions, target groups, listener and service on an emulator of its own,
//! through the front door of the service that owns each resource — Amazon EC2 for the
//! network, Elastic Load Balancing v2 for the groups and the listener, Amazon ECS for the
//! cluster and the service — so what is read back is what each service persisted.
//!
//! The move itself, over the increments a time-based configuration schedules and through the
//! window one of them holds open, is asserted end to end in
//! `core/router/tests/all/codedeploy_ecs_blue_green_moves_the_production_listener.rs`; what
//! this suite adds is the OUTCOME every such deployment reaches, including the one no
//! replacement task set and no route move can be made for.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{all_at_once_config, terminal_deployment, Emulator};
use crate::ecs_service_resolution::{given_ecs_service, given_network, CODE_DEPLOY_CONTROLLER};
use crate::server_platform_instance_deployments::element;

/// The cluster every row's service lives in.
const CLUSTER: &str = "bluegreen";

/// The container and the port the revision [`given_ecs_service`] registers serves on, which
/// is what the AppSpec below binds the replacement task set to.
const CONTAINER: &str = "web";
const CONTAINER_PORT: i64 = 80;

/// The name of the second group of the pair — the one the traffic moves ONTO.
const REPLACEMENT_GROUP: &str = "tg-green";

/// The terminal `DeploymentStatus` a deployment that carried its deployment out reaches, and
/// the one a deployment that could not reaches
/// (`smithy_query(query="shape",shape="DeploymentStatus")`).
const SUCCEEDED: &str = "Succeeded";
const FAILED: &str = "Failed";

/// The `TaskSet$status` of the task set that is serving the production traffic.
const PRIMARY: &str = "PRIMARY";

/// The `ErrorCode` for an Amazon ECS service no replacement task set could be created in, and
/// the one for a deployment that could not rewrite the production traffic route
/// (`smithy_query(query="shape",shape="ErrorCode")` carries both).
const INVALID_ECS_SERVICE: &str = "INVALID_ECS_SERVICE";
const ECS_UPDATE_ERROR: &str = "ECS_UPDATE_ERROR";

/// What a row takes away after the deployment group is created and before the deployment
/// runs, which is what decides the outcome the deployment reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TakenAway {
    /// Nothing: every resource the group names is there.
    Nothing,
    /// The Amazon ECS service the group targets, so no replacement task set can be installed.
    TheEcsService,
    /// The replacement target group of the pair, so the route has nowhere to move to.
    TheReplacementTargetGroup,
}

/// One row: what it takes away, and the outcome the deployment must then reach.
struct Row {
    case: &'static str,
    /// The names this row's own resources take, so a failure names the row it came from.
    slug: &'static str,
    service_name: &'static str,
    taken_away: TakenAway,
    /// The terminal `status` the deployment must reach.
    status: &'static str,
    /// The `errorInformation.code` it must carry, for a deployment that failed.
    error_code: Option<&'static str>,
}

const ROWS: [Row; 3] = [
    Row {
        case: "every resource the group names is there: the route moves and the deployment \
               succeeds",
        slug: "moved",
        service_name: "moved",
        taken_away: TakenAway::Nothing,
        status: SUCCEEDED,
        error_code: None,
    },
    Row {
        case: "no Amazon ECS service to install the replacement task set in",
        slug: "noservice",
        service_name: "noservice",
        taken_away: TakenAway::TheEcsService,
        status: FAILED,
        error_code: Some(INVALID_ECS_SERVICE),
    },
    Row {
        case: "no replacement target group to move the production route onto",
        slug: "nogroup",
        service_name: "nogroup",
        taken_away: TakenAway::TheReplacementTargetGroup,
        status: FAILED,
        error_code: Some(ECS_UPDATE_ERROR),
    },
];

#[tokio::test]
async fn an_ecs_deployment_that_moved_the_route_succeeds() {
    the_deployment_ends_as_what_it_did(&ROWS[0]).await;
}

#[tokio::test]
async fn an_ecs_deployment_with_no_service_to_deploy_to_fails_terminally() {
    the_deployment_ends_as_what_it_did(&ROWS[1]).await;
}

#[tokio::test]
async fn an_ecs_deployment_with_no_replacement_group_fails_terminally() {
    the_deployment_ends_as_what_it_did(&ROWS[2]).await;
}

/// Run ONE row: stand its resources up, take away what it takes away, deploy, and read the
/// outcome and the production route a client reads.
async fn the_deployment_ends_as_what_it_did(row: &Row) {
    let case = row.case;
    let fixture = given_deployment(row).await;
    let emulator = &fixture.emulator;

    // A caller polling `GetDeployment` is answered a terminal status.
    let info = terminal_deployment(emulator, &fixture.deployment_id, case).await;
    assert_eq!(
        info["status"].as_str(),
        Some(row.status),
        "case {case:?}: expected the deployment to end {:?}, got {info}",
        row.status
    );
    assert!(
        info["completeTime"].is_number(),
        "case {case:?}: a deployment that reached a terminal status carries the instant it \
         completed, got {info}"
    );

    // What it reports of WHY, which is the `ErrorCode` for the resource it could not act on.
    match row.error_code {
        None => assert!(
            info["errorInformation"].is_null(),
            "case {case:?}: a deployment that did what it described reports no error, got {info}"
        ),
        Some(code) => {
            assert_eq!(
                info["errorInformation"]["code"].as_str(),
                Some(code),
                "case {case:?}: expected the error code {code:?}, got {info}"
            );
            let message = info["errorInformation"]["message"].as_str().unwrap_or_default();
            assert!(
                message.contains(row.service_name),
                "case {case:?}: the failure names the resource the deployment could not act \
                 on, got {message:?}"
            );
        }
    }

    // And where the production traffic route ends up: on the replacement group for the
    // deployment that moved it, and untouched for the ones that could not.
    let expected = if row.error_code.is_none() {
        &fixture.replacement_group
    } else {
        &fixture.original_group
    };
    let forwarded = production_groups(emulator, &fixture.listener).await;
    assert_eq!(
        forwarded,
        BTreeSet::from([expected.clone()]),
        "case {case:?}: expected the production listener to forward to {expected:?} alone, got \
         {forwarded:?}"
    );

    // The deployment that succeeded is backed by the task set Amazon ECS itself holds: the
    // one serving the production traffic runs the revision the AppSpec named.
    if row.error_code.is_none() {
        let serving = primary_task_set(emulator, row).await;
        assert_eq!(
            serving["taskDefinition"].as_str(),
            Some(fixture.replacement_revision.as_str()),
            "case {case:?}: the task set serving production traffic runs the revision the \
             AppSpec named, got {serving}"
        );
    }
}

/// Everything one row stands up, and the deployment it created on it.
struct Fixture {
    emulator: Emulator,
    /// The group the production listener forwarded to before the deployment.
    original_group: String,
    /// The other group of the pair, which the traffic moves onto.
    replacement_group: String,
    /// The listener the group's `prodTrafficRoute` names.
    listener: String,
    /// The revision the deployment's AppSpec declares for the replacement task set.
    replacement_revision: String,
    deployment_id: String,
}

/// Stand up one row's resources through each owner's own front door, take away what the row
/// takes away, and create the deployment.
async fn given_deployment(row: &Row) -> Fixture {
    let emulator = Emulator::with_ecs();
    let network = given_network(&emulator, row.slug).await;
    given_ecs_service(
        &emulator,
        &network,
        CLUSTER,
        row.service_name,
        CODE_DEPLOY_CONTROLLER,
        1,
    )
    .await;

    // The target group the service serves the production traffic through, and the listener
    // that carries it, read out of Elastic Load Balancing v2 itself.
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

    // "One is associated with the original task set. The second is associated with the task
    // set that serves traffic after the deployment is complete": the other group of the pair.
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

    // The revision the deployment installs: a second revision of the family the service's
    // own task set runs.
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
        .unwrap_or_else(|| panic!("case {:?}: no revision in {registered}", row.case))
        .to_string();

    // The application and the deployment group: the service it targets, and the pair of
    // target groups and the listener its traffic moves between.
    let application = format!("{}-app", row.slug);
    let group = format!("{}-dg", row.slug);
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "ECS"}),
        )
        .await;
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
                        "action": "TERMINATE",
                        "terminationWaitTimeInMinutes": 0,
                    },
                    // Continuing straight away is the option that leaves each row here about
                    // the outcome rather than about a wait a caller asked for.
                    "deploymentReadyOption": {
                        "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                        "waitTimeInMinutes": 0,
                    },
                },
                "ecsServices": [{"clusterName": CLUSTER, "serviceName": row.service_name}],
                "loadBalancerInfo": {
                    "targetGroupPairInfoList": [{
                        "targetGroups": [{"name": original_name}, {"name": REPLACEMENT_GROUP}],
                        "prodTrafficRoute": {"listenerArns": [listener]},
                    }],
                },
            }),
        )
        .await;

    // What this row takes away, through the front door of the service that owns it.
    match row.taken_away {
        TakenAway::Nothing => {}
        TakenAway::TheEcsService => {
            emulator
                .ecs_ok(
                    "DeleteService",
                    json!({"cluster": CLUSTER, "service": row.service_name}),
                )
                .await;
        }
        TakenAway::TheReplacementTargetGroup => {
            emulator
                .elbv2_ok(
                    "DeleteTargetGroup",
                    &[("TargetGroupArn", replacement_group.as_str())],
                )
                .await;
        }
    }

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
    let created = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "deploymentConfigName": all_at_once_config("ECS"),
                "revision": {
                    "revisionType": "AppSpecContent",
                    "appSpecContent": {"content": app_spec},
                },
            }),
        )
        .await;
    let deployment_id = created["deploymentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: no deploymentId in {created}", row.case))
        .to_string();

    Fixture {
        emulator,
        original_group,
        replacement_group,
        listener,
        replacement_revision,
        deployment_id,
    }
}

/// The target groups the production listener's default action forwards to, as that listener
/// reports them.
///
/// `pub(crate)` because every suite of this target that reads where a production traffic
/// route ENDED UP reads it the same way: off the listener Elastic Load Balancing v2 holds.
pub(crate) async fn production_groups(emulator: &Emulator, listener: &str) -> BTreeSet<String> {
    let body = emulator
        .elbv2_ok("DescribeListeners", &[("ListenerArns.member.1", listener)])
        .await;
    let open = "<TargetGroupArn>";
    let close = "</TargetGroupArn>";
    let mut forwarded = BTreeSet::new();
    let mut rest = body.as_str();
    while let Some(start) = rest.find(open) {
        rest = &rest[start + open.len()..];
        let Some(end) = rest.find(close) else { break };
        forwarded.insert(rest[..end].to_string());
        rest = &rest[end..];
    }
    forwarded
}

/// The task set Amazon ECS reports as serving the production traffic of the row's service.
async fn primary_task_set(emulator: &Emulator, row: &Row) -> Value {
    let described = emulator
        .ecs_ok(
            "DescribeServices",
            json!({"cluster": CLUSTER, "services": [row.service_name]}),
        )
        .await;
    described["services"][0]["taskSets"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .find(|task_set| task_set["status"].as_str() == Some(PRIMARY))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: no task set is serving the production traffic, got {described}",
                row.case
            )
        })
}

/// The text of the first `<tag>` of a query-protocol answer, which every id above is read out
/// of.
fn read(body: &str, tag: &str) -> String {
    element(body, tag).unwrap_or_else(|| panic!("no <{tag}> in {body}"))
}
