// SPDX-License-Identifier: CC0-1.0

//! SUCCESSIVE blue/green cutovers of ONE Amazon ECS service: every deployment reaches a
//! terminal status, and the colour it moves onto is the one the service is not already
//! serving through.
//!
//! RULE: `CreateDeployment` states what a deployment of the Amazon ECS compute platform does
//! — "CodeDeploy installs an updated version of the application as a new replacement task set
//! and reroutes production traffic from the original application task set to the replacement
//! task set. The original task set is terminated after a successful deployment" — and a
//! deployment group's pair of target groups states which group is which: "One is associated
//! with the original task set. The second is associated with the task set that serves traffic
//! after the deployment is complete". So the ORIGINAL task set of a deployment is the one
//! serving the production traffic when that deployment starts, and its replacement serves
//! through the OTHER group of the pair — whichever of the two that is at the time, and
//! whatever order the group happens to list them in. Deploying the same service repeatedly
//! therefore moves the production route back and forth between the pair, each deployment
//! reaching `Succeeded` with the service's PRIMARY task set pinned to the revision that
//! deployment's AppSpec named and the task set it replaced taken away.
//!
//! The rows differ along what the rule generalises over: the ORDER the deployment group lists
//! the pair in (the group already serving traffic first, or second), which must not decide
//! which way any of the cutovers moves; and within each row, the number of successive
//! deployments the service has already had, which is what decides which colour is "the other
//! one" — the recorded case is the FIRST of them, and the ones after it are the same rule
//! read from the other side.
//!
//! Each row stands its own network, cluster, revisions, target groups, listener and service
//! up on an emulator of its own, through the front door of the service that owns each
//! resource — Amazon EC2 for the network, Elastic Load Balancing v2 for the groups and the
//! listener, Amazon ECS for the cluster and the service — so what is read back is what each
//! service persisted. Where one deployment ends in a single cutover is asserted in
//! `ecs_blue_green_deployment_outcome.rs`; what this suite adds is that the SECOND and third
//! are cutovers too.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{all_at_once_config, terminal_deployment, Emulator};
use crate::ecs_blue_green_deployment_outcome::production_groups;
use crate::ecs_service_resolution::{given_ecs_service, given_network, CODE_DEPLOY_CONTROLLER};
use crate::server_platform_instance_deployments::element;

/// The cluster every row's service lives in.
const CLUSTER: &str = "bluegreenagain";

/// The container and the port the revision [`given_ecs_service`] registers serves on, which
/// is what the AppSpec below binds each replacement task set to.
const CONTAINER: &str = "web";
const CONTAINER_PORT: i64 = 80;

/// The name of the second group of the pair: the one the FIRST deployment moves the traffic
/// onto, and the one the second moves it off again.
const SECOND_GROUP: &str = "tg-second";

/// How many successive deployments each row runs. Three, so a row reads the rule from both
/// sides and then from the first side again: the move onto the second group, the move back,
/// and the move onto it once more.
const DEPLOYMENTS: usize = 3;

/// The terminal `DeploymentStatus` a deployment that carried its cutover out reaches
/// (`smithy_query(query="shape",shape="DeploymentStatus")`).
const SUCCEEDED: &str = "Succeeded";

/// The `TaskSet$status` of the task set that is serving the production traffic.
const PRIMARY: &str = "PRIMARY";

/// How long a cutover's own writes in the Amazon ECS store are waited for, and how often they
/// are looked at. Generous on purpose: the deadline is only here so a failure is a failure
/// rather than a hang, and the wait looks for the CONDITION — the task sets the service holds
/// — rather than for a span of time to pass.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const SETTLE_INTERVAL: Duration = Duration::from_millis(25);

/// One row: the order its deployment group lists the pair of target groups in.
struct Row {
    case: &'static str,
    /// The names this row's own resources take, so a failure names the row it came from.
    slug: &'static str,
    service_name: &'static str,
    /// Whether the group the service is ALREADY serving through is listed second.
    serving_group_listed_last: bool,
}

const ROWS: [Row; 2] = [
    Row {
        case: "the pair listed with the group already serving production traffic first",
        slug: "servingfirst",
        service_name: "servingfirst",
        serving_group_listed_last: false,
    },
    Row {
        case: "the pair listed with the group already serving production traffic second",
        slug: "servinglast",
        service_name: "servinglast",
        serving_group_listed_last: true,
    },
];

#[tokio::test]
async fn successive_cutovers_alternate_with_the_pair_serving_first() {
    every_deployment_cuts_over_to_the_other_colour(&ROWS[0]).await;
}

#[tokio::test]
async fn successive_cutovers_alternate_with_the_pair_serving_last() {
    every_deployment_cuts_over_to_the_other_colour(&ROWS[1]).await;
}

/// Run ONE row: stand its resources up, then deploy to it [`DEPLOYMENTS`] times over, reading
/// after each deployment where the production route ended up and which task set Amazon ECS
/// reports as serving it.
async fn every_deployment_cuts_over_to_the_other_colour(row: &Row) {
    let case = row.case;
    let fixture = given_service_behind_a_pair(row).await;
    let emulator = &fixture.emulator;

    // Before any deployment, production traffic is on the group the service was created
    // behind: that group is the first deployment's ORIGINAL side.
    let forwarded = production_groups(emulator, &fixture.listener).await;
    assert_eq!(
        forwarded,
        BTreeSet::from([fixture.first_group.clone()]),
        "case {case:?}: expected the service's own target group to carry the production \
         traffic before any deployment, got {forwarded:?}"
    );

    for step in 1..=DEPLOYMENTS {
        let revision = given_revision(emulator, row, step).await;
        let deployment_id = given_deployment(emulator, row, &fixture, &revision, step).await;

        let info = terminal_deployment(emulator, &deployment_id, case).await;
        assert_eq!(
            info["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: deployment {step} of {DEPLOYMENTS} moved the production traffic, \
             so it ends {SUCCEEDED:?}, got {info}"
        );

        // The colour this deployment had to move onto: the one the service was NOT serving
        // through when it started, which alternates with every deployment.
        let expected_group = if step % 2 == 1 {
            &fixture.second_group
        } else {
            &fixture.first_group
        };
        let forwarded = production_groups(emulator, &fixture.listener).await;
        assert_eq!(
            forwarded,
            BTreeSet::from([expected_group.clone()]),
            "case {case:?}: after deployment {step} of {DEPLOYMENTS} the production listener \
             forwards to {expected_group:?} alone, got {forwarded:?}"
        );

        // And the task set serving it is the one this deployment installed: Amazon ECS holds
        // that one alone, running the revision this deployment's AppSpec named, because "The
        // original task set is terminated after a successful deployment".
        let held = settled_task_sets(emulator, row, step).await;
        let serving: Vec<&Value> = held
            .iter()
            .filter(|task_set| task_set["status"].as_str() == Some(PRIMARY))
            .collect();
        assert_eq!(
            serving.len(),
            1,
            "case {case:?}: after deployment {step} of {DEPLOYMENTS} exactly one task set \
             serves production traffic, got {held:?}"
        );
        assert_eq!(
            serving[0]["taskDefinition"].as_str(),
            Some(revision.as_str()),
            "case {case:?}: after deployment {step} of {DEPLOYMENTS} the task set serving \
             production traffic runs the revision that deployment's AppSpec named, got {held:?}"
        );
    }
}

/// Everything one row stands up before its first deployment.
struct Fixture {
    emulator: Emulator,
    /// The group the service was created behind, which carries the production traffic to
    /// start with.
    first_group: String,
    /// The other group of the pair.
    second_group: String,
    /// The listener the group's `prodTrafficRoute` names.
    listener: String,
    /// The CodeDeploy application and deployment group every deployment of the row is created
    /// on.
    application: String,
    group: String,
}

/// Stand up one row's network, service, pair of target groups, listener, application and
/// deployment group, each through the front door of the service that owns it.
async fn given_service_behind_a_pair(row: &Row) -> Fixture {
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

    // The target group the service serves production traffic through, and the listener that
    // carries it, read out of Elastic Load Balancing v2 itself.
    let described = emulator.elbv2_ok("DescribeTargetGroups", &[]).await;
    let first_group = read(&described, "TargetGroupArn");
    let first_name = read(&described, "TargetGroupName");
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

    // The second group of the pair, which the first deployment moves the traffic onto.
    let port = CONTAINER_PORT.to_string();
    let second_group = read(
        &emulator
            .elbv2_ok(
                "CreateTargetGroup",
                &[
                    ("Name", SECOND_GROUP),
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

    // The pair in the order this row lists it in, which must not decide which way the traffic
    // moves.
    let pair = if row.serving_group_listed_last {
        json!([{"name": SECOND_GROUP}, {"name": first_name}])
    } else {
        json!([{"name": first_name}, {"name": SECOND_GROUP}])
    };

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
                    // the direction of the cutover rather than about a wait a caller asked
                    // for.
                    "deploymentReadyOption": {
                        "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                        "waitTimeInMinutes": 0,
                    },
                },
                "ecsServices": [{"clusterName": CLUSTER, "serviceName": row.service_name}],
                "loadBalancerInfo": {
                    "targetGroupPairInfoList": [{
                        "targetGroups": pair,
                        "prodTrafficRoute": {"listenerArns": [listener]},
                    }],
                },
            }),
        )
        .await;

    Fixture {
        emulator,
        first_group,
        second_group,
        listener,
        application,
        group,
    }
}

/// Register one more revision of the family the row's service runs, answering the ARN Amazon
/// ECS minted for it: each deployment of the row installs its OWN revision.
async fn given_revision(emulator: &Emulator, row: &Row, step: usize) -> String {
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
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: deployment {step} got no revision out of {registered}",
                row.case
            )
        })
        .to_string()
}

/// Create one deployment of `revision` on the row's deployment group, answering its id. Its
/// revision IS the AppSpec, and what that declares is the replacement task set.
async fn given_deployment(
    emulator: &Emulator,
    row: &Row,
    fixture: &Fixture,
    revision: &str,
    step: usize,
) -> String {
    let app_spec = format!(
        "version: 0.0\n\
         Resources:\n\
         \x20 - TargetService:\n\
         \x20     Type: AWS::ECS::Service\n\
         \x20     Properties:\n\
         \x20       TaskDefinition: {revision}\n\
         \x20       LoadBalancerInfo:\n\
         \x20         ContainerName: {CONTAINER}\n\
         \x20         ContainerPort: {CONTAINER_PORT}\n"
    );
    let created = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": fixture.application,
                "deploymentGroupName": fixture.group,
                "deploymentConfigName": all_at_once_config("ECS"),
                "revision": {
                    "revisionType": "AppSpecContent",
                    "appSpecContent": {"content": app_spec},
                },
            }),
        )
        .await;
    created["deploymentId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: deployment {step} answered no deploymentId: {created}",
                row.case
            )
        })
        .to_string()
}

/// The task sets Amazon ECS holds for the row's service once the cutover's own writes in that
/// service's store have settled: one task set, the replacement, with the one it replaced
/// taken away.
///
/// Looked at again until that holds rather than waited out for a span, because the
/// termination of the task set a deployment replaced is a write its own clock owes.
async fn settled_task_sets(emulator: &Emulator, row: &Row, step: usize) -> Vec<Value> {
    let deadline_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ecs_ok(
                "DescribeServices",
                json!({"cluster": CLUSTER, "services": [row.service_name]}),
            )
            .await;
        let held: Vec<Value> = described["services"][0]["taskSets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if held.len() == 1 {
            return held;
        }
        assert!(
            Instant::now() < deadline_at,
            "case {:?}: after deployment {step} of {DEPLOYMENTS} the service holds the \
             replacement task set alone within {SETTLE_DEADLINE:?}, got {held:?}",
            row.case
        );
        tokio::time::sleep(SETTLE_INTERVAL).await;
    }
}

/// The text of the first `<tag>` of a query-protocol answer, which every id above is read out
/// of.
fn read(body: &str, tag: &str) -> String {
    element(body, tag).unwrap_or_else(|| panic!("no <{tag}> in {body}"))
}
