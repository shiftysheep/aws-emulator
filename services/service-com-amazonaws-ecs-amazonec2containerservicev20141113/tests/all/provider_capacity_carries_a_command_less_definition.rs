// SPDX-License-Identifier: CC0-1.0

//! What the capacity an Auto Scaling group behind a CAPACITY PROVIDER gives a cluster carries:
//! a task whose definition names NO program at all, which is the plainest revision a client
//! writes.
//!
//! # The rule under test
//!
//! `ContainerDefinition$command` is "the command that's passed to the container" and it
//! "overrides the default command from the Docker image", so a definition that names none is a
//! container that runs the program its IMAGE declares — and an image this emulator states
//! nothing about declares neither a program nor the absence of one, so nothing is claimed about
//! such a container and no outcome is reported for it. `Task$stopCode`
//! `EssentialContainerExited` states that an essential container EXITED, so a task no container
//! of which produced a status is not stopped. Read with "the EC2 launch type runs your tasks on
//! Amazon EC2 instances registered to your cluster" and `CapacityProviderStrategyItem`, which is
//! about "capacity providers that are already associated with a cluster":
//!
//! > **A run routed through an associated provider's strategy is placed on that provider's
//! > capacity whatever its containers' program is.** The task is answered with no `failures`,
//! > placed on the container instance the provider's group registered with `launchType` `EC2`,
//! > and settles at `RUNNING` with no `stopCode` and no `stoppedReason` — a definition that
//! > names no command is not a task that failed to start.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: WHAT names the container's program —
//! nothing at all, the definition's own `command`, and an image whose own command this emulator
//! knows — and which `networkMode` the revision asks for, the `bridge` mode a host-network
//! revision states and the mode a revision that states none is given. Every row's task must be
//! placed on the provider's one host and reach `RUNNING`.
//!
//! The estate is stood up through the OWNING services' own APIs — the launch template and the
//! machine through Amazon EC2 and Amazon EC2 Auto Scaling, mounted beside this service on one
//! engine ([`crate::ecs_wire`]) — and every value asserted is read back through
//! `ListContainerInstances`, `DescribeContainerInstances`, `RunTask` and `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, create_cluster, ec2_form, emulator_with_ec2, list, ok,
    poll_until, string, SIGNED_REGION,
};

/// The cluster the provider is associated with.
const CLUSTER: &str = "commandless-cluster";

/// The provider whose strategy every run below is routed through.
const PROVIDER: &str = "commandless-cp";

/// The group that provider binds onto.
const GROUP: &str = "commandless-asg";

/// The AMI the group launches from. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs; which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000003";

/// The instance type the group's one machine runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a host that "can accept tasks".
const ACTIVE: &str = "ACTIVE";

/// `Task$lastStatus` of a task that is running.
const RUNNING: &str = "RUNNING";

/// An image this emulator states nothing about: nothing here is fetched from it, and the point
/// of the rows that name it is that nothing states what program it declares.
const UNSTATED_IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// An image whose own command this emulator knows ([`state::container_servers`]), so a
/// definition naming no command of its own still has a program.
const SERVER_IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// A program that does not end on its own, for the row that names one.
const PROGRAM_THAT_WAITS: [&str; 3] = ["sh", "-c", "sleep 300"];

/// One row: the revision it registers, and what that revision says about its program.
struct Row {
    case: &'static str,
    family: &'static str,
    image: &'static str,
    /// `ContainerDefinition$command`, where the row states one.
    command: Option<&'static [&'static str]>,
    /// `TaskDefinition$networkMode`, where the row states one.
    network_mode: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a bridge revision naming no command, on an image nothing states a program for",
        family: "commandless-bridge",
        image: UNSTATED_IMAGE,
        command: None,
        network_mode: Some("bridge"),
    },
    Row {
        case: "the same image, with the revision naming a command of its own",
        family: "commandless-named",
        image: UNSTATED_IMAGE,
        command: Some(&PROGRAM_THAT_WAITS),
        network_mode: Some("bridge"),
    },
    Row {
        case: "a revision naming no command, on an image whose own command this emulator knows",
        family: "commandless-server",
        image: SERVER_IMAGE,
        command: None,
        network_mode: Some("bridge"),
    },
    Row {
        case: "a revision naming neither a command nor a network mode",
        family: "commandless-default",
        image: UNSTATED_IMAGE,
        command: None,
        network_mode: None,
    },
];

/// The container definition one row registers: the plainest one a client writes, plus whatever
/// that row says about its program.
fn definition(row: &Row) -> Value {
    let mut container = json!({
        "name": "app",
        "image": row.image,
        "memory": 128,
        "essential": true,
    });
    if let Some(command) = row.command {
        container["command"] = json!(command);
    }
    let mut revision = json!({
        "family": row.family,
        "containerDefinitions": [container],
    });
    if let Some(mode) = row.network_mode {
        revision["networkMode"] = json!(mode);
    }
    revision
}

/// Stand the estate up: a cluster, a launch template whose user data configures the agent with
/// that cluster, a group holding one machine, the provider over that group and the association
/// that makes it the cluster's capacity.
async fn estate(case: &str) -> MultiServiceRouter {
    use base64::Engine as _;

    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, case).await;
    let template = format!("{GROUP}-lt");
    let user_data = base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    ec2_form(
        &router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
            ("LaunchTemplateData.UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    let zone = format!("{SIGNED_REGION}a");
    auto_scaling(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("MinSize", "1"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "1"),
            ("AvailabilityZones.member.1", zone.as_str()),
        ],
        case,
    )
    .await;
    let group_arn = auto_scaling_group_arn(&router, GROUP, case).await;
    ok(
        &router,
        "CreateCapacityProvider",
        json!({
            "name": PROVIDER,
            "autoScalingGroupProvider": {
                "autoScalingGroupArn": group_arn,
                "managedScaling": { "status": "ENABLED", "targetCapacity": 100 },
                "managedTerminationProtection": "DISABLED",
            },
        }),
        case,
    )
    .await;
    ok(
        &router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": CLUSTER,
            "capacityProviders": [PROVIDER],
            "defaultCapacityProviderStrategy": [
                { "capacityProvider": PROVIDER, "weight": 1 },
            ],
        }),
        case,
    )
    .await;
    router
}

/// The ARN of the one `ACTIVE`, agent-connected container instance of the cluster, waited for:
/// the registration is the agent's own and owed by the CLOCK, so this waits for the CONDITION.
async fn registered_host(router: &MultiServiceRouter, case: &str) -> String {
    let body = poll_until(
        case,
        "an ACTIVE, agent-connected container instance of the cluster",
        || async {
            let listing = ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER, "status": ACTIVE }),
                case,
            )
            .await;
            let arns: Vec<String> = list(&listing, "containerInstanceArns", case)
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect();
            if arns.is_empty() {
                return json!({ "containerInstances": [] });
            }
            ok(
                router,
                "DescribeContainerInstances",
                json!({ "cluster": CLUSTER, "containerInstances": arns }),
                case,
            )
            .await
        },
        |body| {
            body["containerInstances"].as_array().is_some_and(|hosts| {
                hosts
                    .iter()
                    .any(|host| host["agentConnected"].as_bool() == Some(true))
            })
        },
    )
    .await;
    let hosts = list(&body, "containerInstances", case);
    assert_eq!(
        hosts.len(),
        1,
        "case {case:?}: expected the group's one machine to be the cluster's one host, got {body}"
    );
    let host = &hosts[0];
    assert_eq!(
        (
            string(host, "status", case),
            string(host, "capacityProviderName", case),
        ),
        (ACTIVE.to_string(), PROVIDER.to_string()),
        "case {case:?}: expected the host to report the provider it is capacity of, got {host}"
    );
    string(host, "containerInstanceArn", case)
}

/// RULE: a run routed through an associated provider's strategy is placed on that provider's
/// capacity whatever its containers' program is — a revision naming no command at all included —
/// and the task it places settles at `RUNNING` on that host with `launchType` `EC2`, with no
/// stop of its own.
#[tokio::test]
async fn a_providers_capacity_carries_a_task_whose_definition_names_no_command() {
    let setup = "the estate every row places onto";
    let router = estate(setup).await;
    let host_arn = registered_host(&router, setup).await;

    for row in ROWS {
        let case = row.case;
        let registered = ok(&router, "RegisterTaskDefinition", definition(row), case).await;
        let revision = string(&registered["taskDefinition"], "taskDefinitionArn", case);

        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": revision,
                "count": 1,
                "capacityProviderStrategy": [
                    { "capacityProvider": PROVIDER, "weight": 1 },
                ],
            }),
            case,
        )
        .await;
        assert_eq!(
            (
                list(&run, "failures", case).len(),
                list(&run, "tasks", case).len(),
            ),
            (0, 1),
            "case {case:?}: expected one task and no failure from the run, got {run}"
        );
        let task_arn = string(&run["tasks"][0], "taskArn", case);

        let settled = poll_until(
            case,
            "the placed task to settle",
            || {
                ok(
                    &router,
                    "DescribeTasks",
                    json!({ "cluster": CLUSTER, "tasks": [task_arn.clone()] }),
                    case,
                )
            },
            |body| {
                matches!(
                    body["tasks"][0]["lastStatus"].as_str(),
                    Some(RUNNING) | Some("STOPPED")
                )
            },
        )
        .await;
        let task = settled["tasks"][0].clone();
        assert_eq!(
            (
                string(&task, "lastStatus", case),
                string(&task, "launchType", case),
                string(&task, "containerInstanceArn", case),
                task["stopCode"].as_str(),
                task["stoppedReason"].as_str(),
            ),
            (
                RUNNING.to_string(),
                "EC2".to_string(),
                host_arn.clone(),
                None,
                None,
            ),
            "case {case:?}: expected the task RUNNING on {host_arn} with launchType EC2 and no \
             stop of its own, got {task}"
        );
    }
}
