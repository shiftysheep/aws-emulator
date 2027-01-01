// SPDX-License-Identifier: CC0-1.0

//! What becomes of the WORKLOAD on a container instance when the machine under it goes away,
//! driven over the shared wire harness in [`crate::ecs_wire`] with Amazon EC2 and Amazon EC2
//! Auto Scaling mounted beside this service on one engine — so the host is a machine those
//! services launched through their OWN APIs and the departure is one they carried out.
//!
//! # The rule under test
//!
//! A task's containers run ON the machine its placement put them on, so a machine that is no
//! longer running is running none of them: `TaskStopCode$TerminationNotice` is the code for a
//! task Amazon ECS took down because the instance under it went away, and
//! `DeregisterContainerInstance$force` says of a task left on a host taken out of the cluster
//! that it "remain[s] running until you terminate the instance or the tasks stop through some
//! other means". So:
//!
//! > **Terminating or stopping a machine stops every task Amazon ECS had placed on it,
//! > whatever status that machine's REGISTRATION is in** — a host still registered, one the
//! > caller deregistered first, one the caller set `DRAINING` — so a cluster whose machines
//! > have gone holds no active task and can be deleted, which is what
//! > `ClusterContainsTasksException` holds off only while tasks really are active.
//!
//! This is the last link of the chain a client's own teardown walks: the capacity providers
//! are disassociated, the container instances are deregistered, and the Auto Scaling group
//! then takes its machines away — after which nothing of that cluster's workload is left to
//! hold its delete.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: the STATUS the host's registration is
//! in when its machine departs (`ACTIVE`, the `INACTIVE` a forced deregistration leaves, and
//! `DRAINING`), and HOW the machine departs (the Auto Scaling group behind the capacity
//! provider taking it away as a client's stack delete has it do, and Amazon EC2 terminating it
//! outright). Every row's task must stop and leave the host it ran on out of the cluster's
//! capacity; the rows whose GROUP took the machine away must leave a cluster that deletes,
//! since a group still held at capacity replaces the machine Amazon EC2 took from it. A
//! machine that is merely STOPPED rather than gone for good is a test of its own, over a host
//! no group owns, where the same stop names the stop rather than a termination — and a third
//! covers a machine that departs TWICE, stopped and then terminated, where the stop is what
//! the task goes with and the termination is what the registration goes with.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, create_cluster, ec2_element, ec2_form, emulator_with_ec2,
    list, ok, poll_until, register_definition, string, xml_element, SIGNED_REGION,
};

/// The AMI every group launches from. Well-formed (`ami-<17 hexadecimal digits>`), which is
/// all a launch needs.
const IMAGE_ID: &str = "ami-00000000000000004";

/// The instance type the group's one machine runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a host that "can accept tasks".
const ACTIVE: &str = "ACTIVE";

/// `ContainerInstance$status` a deregistration leaves: "the instance then transitions to an
/// INACTIVE status".
const INACTIVE: &str = "INACTIVE";

/// `ContainerInstance$status` the caller asks for with `UpdateContainerInstancesState`.
const DRAINING: &str = "DRAINING";

/// `Task$lastStatus`/`$desiredStatus` of a task that is no longer running.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` for a task Amazon ECS took down because the instance under it went away.
const TERMINATION_NOTICE: &str = "TerminationNotice";

/// What the caller does to the registration before the machine under it departs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Released {
    /// Nothing: the host is still a registered, agent-connected member of the cluster.
    Nothing,
    /// `DeregisterContainerInstance` with `force`, which leaves the host `INACTIVE` and its
    /// task on it.
    TheRegistration,
    /// `UpdateContainerInstancesState` to `DRAINING`, which stops new placements without
    /// taking the host out of the cluster.
    NewPlacementsOnly,
}

/// How the machine under the host goes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Departure {
    /// The Auto Scaling group behind the capacity provider is taken to capacity zero, which
    /// is what a client's stack delete has it do.
    TheGroupTakesItAway,
    /// Amazon EC2 terminates the machine outright.
    Terminated,
}

/// One row: the estate it stands up, what the caller releases first, and how the machine goes.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    family: &'static str,
    released: Released,
    departure: Departure,
}

const ROWS: &[Row] = &[
    Row {
        case: "a host still registered when its group takes its machine away",
        cluster: "hostgone-registered-cluster",
        provider: "hostgone-registered-cp",
        group: "hostgone-registered-asg",
        family: "hostgone-registered-task",
        released: Released::Nothing,
        departure: Departure::TheGroupTakesItAway,
    },
    Row {
        case: "a host the client deregistered before its group took its machine away",
        cluster: "hostgone-released-cluster",
        provider: "hostgone-released-cp",
        group: "hostgone-released-asg",
        family: "hostgone-released-task",
        released: Released::TheRegistration,
        departure: Departure::TheGroupTakesItAway,
    },
    Row {
        case: "a host the client deregistered before the machine was terminated outright",
        cluster: "hostgone-terminated-cluster",
        provider: "hostgone-terminated-cp",
        group: "hostgone-terminated-asg",
        family: "hostgone-terminated-task",
        released: Released::TheRegistration,
        departure: Departure::Terminated,
    },
    Row {
        case: "a host set DRAINING before its group took its machine away",
        cluster: "hostgone-draining-cluster",
        provider: "hostgone-draining-cp",
        group: "hostgone-draining-asg",
        family: "hostgone-draining-task",
        released: Released::NewPlacementsOnly,
        departure: Departure::TheGroupTakesItAway,
    },
];

/// The user data the row's launch template carries, base64 as a launch carries it: the
/// documented line that configures the container agent with the cluster to join.
fn user_data(cluster: &str) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// Bring the row's group up at desired capacity one, over a launch template of Amazon EC2's,
/// and answer the instance id of the machine it launched.
async fn create_group(router: &MultiServiceRouter, row: &Row) -> String {
    let template = format!("{}-lt", row.group);
    let encoded = user_data(row.cluster);
    ec2_form(
        router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
            ("LaunchTemplateData.UserData", encoded.as_str()),
        ],
        row.case,
    )
    .await;
    let zone = format!("{SIGNED_REGION}a");
    auto_scaling(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", row.group),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("MinSize", "1"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "1"),
            ("AvailabilityZones.member.1", zone.as_str()),
        ],
        row.case,
    )
    .await;
    let described = auto_scaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", row.group)],
        row.case,
    )
    .await;
    xml_element(&described, "InstanceId").unwrap_or_else(|| {
        panic!(
            "case {:?}: expected the group to hold a machine, got {described}",
            row.case
        )
    })
}

/// The container instances of `cluster` with `status`, as a client reads them.
async fn hosts_with_status(
    router: &MultiServiceRouter,
    cluster: &str,
    status: &str,
    case: &str,
) -> Vec<String> {
    let listing = ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster, "status": status }),
        case,
    )
    .await;
    list(&listing, "containerInstanceArns", case)
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect()
}

/// The one `ACTIVE`, agent-connected host of `cluster`, waited for as the CONDITION it is:
/// the registration is the agent's own and owed by the clock, not by any call.
async fn settled_host(router: &MultiServiceRouter, cluster: &str, case: &str) -> String {
    let body = poll_until(
        case,
        "an ACTIVE, agent-connected container instance of the cluster",
        || async {
            let arns = hosts_with_status(router, cluster, ACTIVE, case).await;
            if arns.is_empty() {
                return json!({ "containerInstances": [] });
            }
            ok(
                router,
                "DescribeContainerInstances",
                json!({ "cluster": cluster, "containerInstances": arns }),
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
    let host = list(&body, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the host back, got {body}"));
    string(&host, "containerInstanceArn", case)
}

/// Place one task on the cluster's capacity through the provider's strategy, wait for it to
/// settle `RUNNING` on `host`, and answer its ARN.
async fn running_task(router: &MultiServiceRouter, row: &Row, host: &str) -> String {
    let case = row.case;
    let definition = register_definition(router, row.family, case).await;
    let run = ok(
        router,
        "RunTask",
        json!({
            "cluster": row.cluster,
            "taskDefinition": definition,
            "count": 1,
            "capacityProviderStrategy": [{ "capacityProvider": row.provider, "weight": 1 }],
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
    let task = string(&run["tasks"][0], "taskArn", case);
    let settled = described_task(router, row.cluster, &task, case, |reported| {
        matches!(reported["lastStatus"].as_str(), Some("RUNNING" | "STOPPED"))
    })
    .await;
    assert_eq!(
        (
            string(&settled, "lastStatus", case),
            string(&settled, "containerInstanceArn", case),
        ),
        ("RUNNING".to_string(), host.to_string()),
        "case {case:?}: expected the task RUNNING on {host}, got {settled}"
    );
    task
}

/// One task of `cluster`, read until `settled` holds of it.
async fn described_task(
    router: &MultiServiceRouter,
    cluster: &str,
    task: &str,
    case: &str,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let body = poll_until(
        case,
        "the task to settle",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [task] }),
                case,
            )
        },
        |body| settled(&body["tasks"][0]),
    )
    .await;
    body["tasks"][0].clone()
}

#[tokio::test]
async fn a_task_stops_with_the_machine_under_it_whatever_its_host_was_left_as() {
    for row in ROWS {
        let case = row.case;
        // Each row stands its own estate up on an engine of its own, so what it reads can
        // only have come from the machine its own group launched.
        let router = emulator_with_ec2();
        create_cluster(&router, row.cluster, case).await;
        let machine = create_group(&router, row).await;
        let group_arn = auto_scaling_group_arn(&router, row.group, case).await;
        ok(
            &router,
            "CreateCapacityProvider",
            json!({
                "name": row.provider,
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
                "cluster": row.cluster,
                "capacityProviders": [row.provider],
                "defaultCapacityProviderStrategy": [
                    { "capacityProvider": row.provider, "weight": 1 },
                ],
            }),
            case,
        )
        .await;
        let host = settled_host(&router, row.cluster, case).await;
        let task = running_task(&router, row, &host).await;

        // What the caller releases before the machine goes.
        match row.released {
            Released::Nothing => {}
            Released::TheRegistration => {
                let deregistered = ok(
                    &router,
                    "DeregisterContainerInstance",
                    json!({
                        "cluster": row.cluster,
                        "containerInstance": host,
                        "force": true,
                    }),
                    case,
                )
                .await;
                assert_eq!(
                    string(&deregistered["containerInstance"], "status", case),
                    INACTIVE.to_string(),
                    "case {case:?}: expected the forced deregistration to leave the host \
                     INACTIVE, got {deregistered}"
                );
            }
            Released::NewPlacementsOnly => {
                let draining = ok(
                    &router,
                    "UpdateContainerInstancesState",
                    json!({
                        "cluster": row.cluster,
                        "containerInstances": [host],
                        "status": DRAINING,
                    }),
                    case,
                )
                .await;
                assert_eq!(
                    string(&draining["containerInstances"][0], "status", case),
                    DRAINING.to_string(),
                    "case {case:?}: expected the host to report DRAINING, got {draining}"
                );
            }
        }

        // And the machine goes, through the service that owns it.
        match row.departure {
            Departure::TheGroupTakesItAway => {
                auto_scaling(
                    &router,
                    "UpdateAutoScalingGroup",
                    &[
                        ("AutoScalingGroupName", row.group),
                        ("MinSize", "0"),
                        ("DesiredCapacity", "0"),
                    ],
                    case,
                )
                .await;
            }
            Departure::Terminated => {
                ec2_form(
                    &router,
                    "TerminateInstances",
                    &[("InstanceId.1", machine.as_str())],
                    case,
                )
                .await;
            }
        }

        // The task stops with it, naming the machine that went.
        let stopped = described_task(&router, row.cluster, &task, case, |reported| {
            reported["lastStatus"] == json!(STOPPED)
        })
        .await;
        assert_eq!(
            (
                string(&stopped, "desiredStatus", case),
                string(&stopped, "stopCode", case),
                string(&stopped, "stoppedReason", case),
            ),
            (
                STOPPED.to_string(),
                TERMINATION_NOTICE.to_string(),
                format!("Host EC2 (instance {machine}) terminated."),
            ),
            "case {case:?}: expected the task to stop with the machine under it, got {stopped}"
        );

        // And the host the task ran on is no longer one the cluster can place on: gone for
        // good leaves it `INACTIVE`, the caller's own release left it `INACTIVE` or
        // `DRAINING`, and none of the three is capacity a run would be given.
        assert!(
            !hosts_with_status(&router, row.cluster, ACTIVE, case)
                .await
                .contains(&host),
            "case {case:?}: expected {host} to be no ACTIVE host of the cluster once the \
             machine under it had gone"
        );

        // A cluster whose group has taken its machines away holds no host and no active
        // workload at all, so its delete is answered rather than refused — which is what a
        // client tearing its estate down in one go depends on. (A machine Amazon EC2 took
        // from a group still held at capacity is REPLACED by that group, so a row that goes
        // that way is about the task's stop alone.)
        if row.departure == Departure::TheGroupTakesItAway {
            assert!(
                hosts_with_status(&router, row.cluster, ACTIVE, case)
                    .await
                    .is_empty(),
                "case {case:?}: expected the cluster to report no ACTIVE host once its \
                 machine had gone"
            );
            let deleted = ok(
                &router,
                "DeleteCluster",
                json!({ "cluster": row.cluster }),
                case,
            )
            .await;
            assert_eq!(
                string(&deleted["cluster"], "status", case),
                INACTIVE.to_string(),
                "case {case:?}: expected the deleted cluster to report INACTIVE, got {deleted}"
            );
        }
    }
}

/// The other half of the same rule, over the other kind of departure: a machine that is merely
/// STOPPED rather than gone for good is running nothing either, so the task placed on it stops
/// the same way — and the stop names the stop rather than a termination.
///
/// The host here is a machine the client launched ITSELF, so no Auto Scaling group replaces it
/// when Amazon EC2 stops it, and the registration is one the client has already taken out of
/// the cluster: the combination a teardown leaves behind.
#[tokio::test]
async fn a_task_stops_when_the_machine_under_it_is_stopped() {
    let case = "a deregistered host whose machine the client then stopped";
    const CLUSTER: &str = "hoststopped-cluster";
    const FAMILY: &str = "hoststopped-task";

    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, case).await;
    let machine = launch_one_machine(&router, CLUSTER, "10.91.0.0", case).await;
    let host = settled_host(&router, CLUSTER, case).await;
    let task = task_on_the_host(&router, CLUSTER, FAMILY, &host, case).await;

    ok(
        &router,
        "DeregisterContainerInstance",
        json!({ "cluster": CLUSTER, "containerInstance": host, "force": true }),
        case,
    )
    .await;
    ec2_form(
        &router,
        "StopInstances",
        &[("InstanceId.1", machine.as_str())],
        case,
    )
    .await;

    let stopped = described_task(&router, CLUSTER, &task, case, |reported| {
        reported["lastStatus"] == json!(STOPPED)
    })
    .await;
    assert_eq!(
        (
            string(&stopped, "desiredStatus", case),
            string(&stopped, "stopCode", case),
            string(&stopped, "stoppedReason", case),
        ),
        (
            STOPPED.to_string(),
            TERMINATION_NOTICE.to_string(),
            format!("Host EC2 (instance {machine}) stopped."),
        ),
        "case {case:?}: expected the task to stop with the machine under it, got {stopped}"
    );
}

/// The same rule over a machine that departs TWICE: stopped first and terminated after.
///
/// The two departures are different facts about the machine and each has its own consequence.
/// The STOP is what the tasks go with — "Host EC2 (instance <id>) stopped." — and it is taken
/// once, so the termination that follows does not stop them a second time under another
/// reason. The TERMINATION is what the registration goes with: a machine that is gone for good
/// runs no agent ever again, so its registration is deregistered, which is the `INACTIVE`
/// status a deregistration leaves, and the cluster reports it as no capacity of its own.
///
/// The machine is the client's own, so nothing replaces it between the two steps.
#[tokio::test]
async fn a_stopped_machine_that_is_then_terminated_leaves_its_host_inactive() {
    let case = "a host whose machine was stopped and then terminated";
    const CLUSTER: &str = "hostgonetwice-cluster";
    const FAMILY: &str = "hostgonetwice-task";

    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, case).await;
    let machine = launch_one_machine(&router, CLUSTER, "10.92.0.0", case).await;
    let host = settled_host(&router, CLUSTER, case).await;
    let task = task_on_the_host(&router, CLUSTER, FAMILY, &host, case).await;

    // Stopped: the task goes with the machine, and the agent that was reporting from it stops
    // being connected — but the machine is still there, so the registration is still the
    // cluster's own capacity.
    ec2_form(
        &router,
        "StopInstances",
        &[("InstanceId.1", machine.as_str())],
        case,
    )
    .await;
    let stopped = described_task(&router, CLUSTER, &task, case, |reported| {
        reported["lastStatus"] == json!(STOPPED)
    })
    .await;
    assert_eq!(
        (
            string(&stopped, "stopCode", case),
            string(&stopped, "stoppedReason", case),
        ),
        (
            TERMINATION_NOTICE.to_string(),
            format!("Host EC2 (instance {machine}) stopped."),
        ),
        "case {case:?}: expected the task to stop with the machine that stopped, got {stopped}"
    );
    let waiting = described_host(&router, CLUSTER, &host, case, |reported| {
        reported["agentConnected"].as_bool() == Some(false)
    })
    .await;
    assert_eq!(
        string(&waiting, "status", case),
        ACTIVE.to_string(),
        "case {case:?}: expected a stopped machine's registration to stay the cluster's own \
         capacity, got {waiting}"
    );

    // Terminated: the machine is gone for good, so the registration goes with it.
    ec2_form(
        &router,
        "TerminateInstances",
        &[("InstanceId.1", machine.as_str())],
        case,
    )
    .await;
    let gone = described_host(&router, CLUSTER, &host, case, |reported| {
        reported["status"] == json!(INACTIVE)
    })
    .await;
    assert_eq!(
        gone["agentConnected"].as_bool(),
        Some(false),
        "case {case:?}: expected the terminated machine's registration to report no agent, got \
         {gone}"
    );
    assert!(
        !hosts_with_status(&router, CLUSTER, ACTIVE, case)
            .await
            .contains(&host),
        "case {case:?}: expected {host} to be no ACTIVE host of the cluster once its machine \
         had been terminated"
    );
    // And the task the stop already took is left under that one stop, not stopped again under
    // the termination's own reason.
    let settled = described_task(&router, CLUSTER, &task, case, |reported| {
        reported["lastStatus"] == json!(STOPPED)
    })
    .await;
    assert_eq!(
        string(&settled, "stoppedReason", case),
        format!("Host EC2 (instance {machine}) stopped."),
        "case {case:?}: expected the task to keep the reason its own departure gave it, got \
         {settled}"
    );
}

/// Launch ONE machine of the client's own into a network of its own, configured by its user
/// data with `cluster`, and answer the instance id Amazon EC2 minted for it. `network` is the
/// address the row's VPC and subnet are cut from, so two cases share no network.
async fn launch_one_machine(
    router: &MultiServiceRouter,
    cluster: &str,
    network: &str,
    case: &str,
) -> String {
    let vpc = ec2_element(
        &ec2_form(
            router,
            "CreateVpc",
            &[("CidrBlock", format!("{network}/16").as_str())],
            case,
        )
        .await,
        "vpcId",
        case,
    );
    let zone = format!("{SIGNED_REGION}a");
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", format!("{network}/20").as_str()),
                ("AvailabilityZone", zone.as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let launched = ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", INSTANCE_TYPE),
            ("SubnetId", subnet.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data(cluster).as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&launched, "instanceId", case)
}

/// Place one task on the cluster's own capacity, wait for it to settle `RUNNING` on `host`,
/// and answer its ARN.
async fn task_on_the_host(
    router: &MultiServiceRouter,
    cluster: &str,
    family: &str,
    host: &str,
    case: &str,
) -> String {
    let definition = register_definition(router, family, case).await;
    let run = ok(
        router,
        "RunTask",
        json!({ "cluster": cluster, "taskDefinition": definition, "count": 1 }),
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
    let task = string(&run["tasks"][0], "taskArn", case);
    let placed = described_task(router, cluster, &task, case, |reported| {
        matches!(reported["lastStatus"].as_str(), Some("RUNNING" | "STOPPED"))
    })
    .await;
    assert_eq!(
        (
            string(&placed, "lastStatus", case),
            string(&placed, "containerInstanceArn", case),
        ),
        ("RUNNING".to_string(), host.to_string()),
        "case {case:?}: expected the task RUNNING on {host}, got {placed}"
    );
    task
}

/// One container instance of `cluster`, named by ARN so a registration the cluster no longer
/// counts is reported too, read until `settled` holds of it.
async fn described_host(
    router: &MultiServiceRouter,
    cluster: &str,
    host: &str,
    case: &str,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let body = poll_until(
        case,
        "the container instance to settle",
        || {
            ok(
                router,
                "DescribeContainerInstances",
                json!({ "cluster": cluster, "containerInstances": [host] }),
                case,
            )
        },
        |body| settled(&body["containerInstances"][0]),
    )
    .await;
    body["containerInstances"][0].clone()
}
