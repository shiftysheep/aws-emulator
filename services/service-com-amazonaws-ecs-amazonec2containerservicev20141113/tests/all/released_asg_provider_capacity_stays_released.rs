// SPDX-License-Identifier: CC0-1.0

//! RELEASING the capacity an Auto Scaling group-backed capacity provider gave a cluster,
//! driven end to end over the shared wire harness in [`crate::ecs_wire`] with Amazon EC2 and
//! Amazon EC2 Auto Scaling mounted beside this service on one engine — so the host is a
//! machine those services launched through their OWN APIs and every value asserted is read
//! back through `DescribeClusters`, `ListContainerInstances`, `DescribeContainerInstances`
//! and `DescribeTasks`.
//!
//! # The rule under test
//!
//! `PutClusterCapacityProviders` documents both halves of the release ("any existing capacity
//! providers that are associated with a cluster that are omitted from a
//! PutClusterCapacityProviders API call will be disassociated with the cluster. You can only
//! disassociate an existing capacity provider from a cluster if it's not being used by any
//! existing tasks"), and `DeregisterContainerInstance` the other end of it ("the instance then
//! transitions to an INACTIVE status"; `force` "forces the container instance to be
//! deregistered. If you have tasks running on the container instance when you deregister it
//! with the force option, these tasks remain running"). So:
//!
//! > **Capacity a client releases STAYS released.** A provider no workload Amazon ECS is still
//! > scheduling holds is disassociated by a call that omits it — a standalone task the client
//! > placed itself does not hold it — and the group's host leaves the cluster on a
//! > deregistration, which needs `force` exactly while a task of that host has not stopped.
//! > Afterwards the cluster reports no registered container instance and no associated
//! > provider, and the registration the CLOCK owes a running machine does not bring the
//! > deregistered host back while its machine is still running.
//!
//! That last clause is what distinguishes this rule from the one
//! `deregister_container_instance_force.rs` pins: the host here is not a registration an agent
//! made in a call, but one this service owes a RUNNING machine of the account
//! (`state::ec2_capacity`, whose pass "is run by the operations that REPORT or USE that
//! capacity"). Every read below therefore runs that pass again, with the machine still running
//! under it — so a pass that re-made a registration a client had taken back would show as the
//! host coming back ACTIVE, and the estate would never come down for its owner.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: whether the task the client placed on
//! that capacity is still running when the host is deregistered (so the call needs `force`) or
//! has been released first (so the same call is served without it), and the ORDER the two
//! halves of the release are asked for in — the association dropped before the host leaves, and
//! the host leaving before the association is dropped.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, auto_scaling, auto_scaling_group_arn, count, create_cluster,
    describe_cluster_attachments, ec2, ec2_form, emulator_with_ec2, list, ok, poll_until, refusal,
    register_definition, string, xml_element, SIGNED_REGION,
};

/// The AMI every group below launches from. Well-formed (`ami-` and 17 hexadecimal digits),
/// which is all a launch needs; which AMI carries the container agent is not a fact this
/// emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000003";

/// The instance type the group's one machine runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a host that "can accept tasks", and the one a deregistration
/// leaves behind — which is a status `ListContainerInstances$status` does not admit, since
/// `ContainerInstanceStatus` holds no `INACTIVE` member
/// (`smithy_query(query="shape", shape="ContainerInstanceStatus")`), so a deregistered host is
/// read back through `DescribeContainerInstances` rather than listed.
const ACTIVE: &str = "ACTIVE";
const INACTIVE: &str = "INACTIVE";

/// `Task$lastStatus`/`$desiredStatus` values read back below.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The modelled error a force-less deregistration of a busy host is refused with
/// (`DeregisterContainerInstance` errors include `InvalidParameterException`, HTTP 400), and
/// the sentence it carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const RUNNING_TASKS: &str = "Found running tasks on the instance.";

/// `Cluster$attachmentsStatus` of a cluster whose capacity-provider attachments have caught up
/// with its association.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// One row: the estate it stands up, and how its client releases that estate's capacity.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    family: &'static str,
    /// Whether the task the row placed is stopped BEFORE the host is deregistered, which is
    /// what decides whether the deregistration needs `force`.
    release_the_task_first: bool,
    /// Whether the provider is disassociated from the cluster before the host leaves it.
    disassociate_first: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the association is dropped and the host deregistered while the task the client \
               placed is still running on it",
        cluster: "released-held-cluster",
        provider: "released-held-cp",
        group: "released-held-asg",
        family: "released-held-task",
        release_the_task_first: false,
        disassociate_first: true,
    },
    Row {
        case: "the association is dropped and the host deregistered once the client has \
               released that task",
        cluster: "released-freed-cluster",
        provider: "released-freed-cp",
        group: "released-freed-asg",
        family: "released-freed-task",
        release_the_task_first: true,
        disassociate_first: true,
    },
    Row {
        case: "the host leaves the cluster first and the association is dropped after it",
        cluster: "released-hostfirst-cluster",
        provider: "released-hostfirst-cp",
        group: "released-hostfirst-asg",
        family: "released-hostfirst-task",
        release_the_task_first: false,
        disassociate_first: false,
    },
];

/// The user data one row's launch template carries, base64 as a launch carries it: the
/// documented line that configures the container agent with the cluster the machine joins.
fn user_data(cluster: &str) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// Create the launch template the row's group launches from, through Amazon EC2's own API.
async fn create_launch_template(router: &MultiServiceRouter, row: &Row) -> String {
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
    template
}

/// Bring the row's group up at desired capacity one, through Amazon EC2 Auto Scaling's own
/// API, and answer the instance id it reports for the machine it launched.
async fn create_group(router: &MultiServiceRouter, row: &Row) -> String {
    let template = create_launch_template(router, row).await;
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

/// The container instance ARNs `cluster` reports in `status`, as a client reads them.
async fn listed_hosts(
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

/// One container instance of `cluster`, as `DescribeContainerInstances` reports it.
async fn describe_host(
    router: &MultiServiceRouter,
    cluster: &str,
    host: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": cluster, "containerInstances": [host] }),
        case,
    )
    .await;
    list(&body, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the host {host} back, got {body}"))
}

/// The one `ACTIVE`, agent-connected host of `cluster`, waited for: the registration is the
/// agent's own and owed by the CLOCK, so this waits for the CONDITION.
async fn settled_host(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        "an ACTIVE, agent-connected container instance of the cluster",
        || async {
            let arns = listed_hosts(router, cluster, ACTIVE, case).await;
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
    let hosts = list(&body, "containerInstances", case);
    assert_eq!(
        hosts.len(),
        1,
        "case {case:?}: expected the group's one machine to be the cluster's one host, got {body}"
    );
    hosts
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the host back, got {body}"))
}

/// One cluster as `DescribeClusters` reports it, without the attachment field.
async fn describe_cluster(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    list(&body, "clusters", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster {cluster} back, got {body}"))
}

/// Associate exactly `providers` with `cluster` as its default strategy, and wait for the
/// attachments update the association owes to land — a cluster whose attachments are
/// mid-update refuses the next cluster mutation, so this waits for the CONDITION.
async fn associate(router: &MultiServiceRouter, row: &Row) {
    ok(
        router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": row.cluster,
            "capacityProviders": [row.provider],
            "defaultCapacityProviderStrategy": [
                { "capacityProvider": row.provider, "weight": 1 },
            ],
        }),
        row.case,
    )
    .await;
    poll_until(
        row.case,
        "the capacity-provider attachments update to land",
        || describe_cluster_attachments(router, row.cluster, row.case),
        |reported| reported["attachmentsStatus"] == json!(UPDATE_COMPLETE),
    )
    .await;
}

/// Drop every association the cluster holds — the call that releases a provider — and wait for
/// the attachments the cluster reported for it to be taken away with it.
async fn disassociate(router: &MultiServiceRouter, row: &Row) {
    let body = ok(
        router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": row.cluster,
            "capacityProviders": [],
            "defaultCapacityProviderStrategy": [],
        }),
        row.case,
    )
    .await;
    assert_eq!(
        list(&body["cluster"], "capacityProviders", row.case),
        Vec::<Value>::new(),
        "case {:?}: expected the release to leave the cluster with no associated provider, got \
         {body}",
        row.case
    );
    poll_until(
        row.case,
        "the attachments of the released provider to be taken away",
        || describe_cluster_attachments(router, row.cluster, row.case),
        |reported| {
            reported["attachments"]
                .as_array()
                .is_none_or(|attachments| attachments.is_empty())
        },
    )
    .await;
}

#[tokio::test]
async fn the_capacity_a_client_releases_stays_released() {
    for row in ROWS {
        let case = row.case;
        // Each row stands up its own estate on an engine of its own, so what it reads can only
        // have come from the machine its own group launched.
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
        associate(&router, row).await;

        // The capacity the group's machine owes the associated cluster, and the task the client
        // places on it through that provider's own strategy.
        let host = settled_host(&router, row.cluster, case).await;
        let host_arn = string(&host, "containerInstanceArn", case);
        assert_eq!(
            string(&host, "ec2InstanceId", case),
            machine,
            "case {case:?}: expected the group's machine to be the cluster's host, got {host}"
        );
        let definition = register_definition(&router, row.family, case).await;
        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": row.cluster,
                "taskDefinition": definition,
                "count": 1,
                "capacityProviderStrategy": [
                    { "capacityProvider": row.provider, "weight": 1 },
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
        let placed = poll_until(
            case,
            "the placed task to settle",
            || {
                ok(
                    &router,
                    "DescribeTasks",
                    json!({ "cluster": row.cluster, "tasks": [task_arn.clone()] }),
                    case,
                )
            },
            |body| {
                matches!(
                    body["tasks"][0]["lastStatus"].as_str(),
                    Some(RUNNING) | Some(STOPPED)
                )
            },
        )
        .await;
        assert_eq!(
            (
                string(&placed["tasks"][0], "lastStatus", case),
                string(&placed["tasks"][0], "containerInstanceArn", case),
            ),
            (RUNNING.to_string(), host_arn.clone()),
            "case {case:?}: expected the task RUNNING on the group's host, got {placed}"
        );

        // What the client releases first, where it releases the task at all: a task it placed
        // itself, which is no workload Amazon ECS is still scheduling onto the provider.
        if row.release_the_task_first {
            ok(
                &router,
                "StopTask",
                json!({
                    "cluster": row.cluster,
                    "task": task_arn.clone(),
                    "reason": "the client is done with it",
                }),
                case,
            )
            .await;
            poll_until(
                case,
                "the released task to reach STOPPED",
                || {
                    ok(
                        &router,
                        "DescribeTasks",
                        json!({ "cluster": row.cluster, "tasks": [task_arn.clone()] }),
                        case,
                    )
                },
                |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
            )
            .await;
        }

        // The first half of the release, where this row asks for it first: the association the
        // provider held, dropped by the call that omits it — served whether or not the task the
        // client placed is still running on that capacity.
        if row.disassociate_first {
            disassociate(&router, row).await;
        }

        // The other half: the host leaves the cluster. `force` is needed exactly while a task of
        // that host has not stopped, and the force-less call is otherwise served.
        let request = json!({ "cluster": row.cluster, "containerInstance": host_arn.clone() });
        if !row.release_the_task_first {
            let (code, message) =
                refusal(&router, "DeregisterContainerInstance", request.clone(), case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, RUNNING_TASKS),
                "case {case:?}: expected the force-less deregistration of a host that still \
                 holds the task to be refused, got {code:?} with {message:?}"
            );
            let still_there = listed_hosts(&router, row.cluster, ACTIVE, case).await;
            assert!(
                still_there.contains(&host_arn),
                "case {case:?}: a refused deregistration leaves the host the cluster's capacity, \
                 got {still_there:?}"
            );
        }
        let mut deregistration = request;
        if !row.release_the_task_first {
            deregistration["force"] = json!(true);
        }
        let left = ok(&router, "DeregisterContainerInstance", deregistration, case).await;
        assert_eq!(
            (
                string(&left["containerInstance"], "containerInstanceArn", case),
                string(&left["containerInstance"], "status", case),
            ),
            (host_arn.clone(), INACTIVE.to_string()),
            "case {case:?}: expected the deregistered host back INACTIVE, got {left}"
        );

        // The release HOLDS. Every read below runs the pass that registers a running machine's
        // agent again, and the machine is still running under it, so a pass that re-made the
        // registration this client took back would show as the host coming back.
        for look in 0..3 {
            let reported = describe_host(&router, row.cluster, &host_arn, case).await;
            assert_eq!(
                (
                    string(&reported, "status", case),
                    reported["agentConnected"].as_bool(),
                ),
                (INACTIVE.to_string(), Some(false)),
                "case {case:?}: look {look}: expected the deregistered host to stay INACTIVE \
                 with no agent, got {reported}"
            );
            let active = listed_hosts(&router, row.cluster, ACTIVE, case).await;
            assert!(
                !active.contains(&host_arn),
                "case {case:?}: look {look}: expected the deregistered host to stay out of the \
                 cluster's capacity, got {active:?}"
            );
        }
        let machines = ec2(
            &router,
            "DescribeInstances",
            &[("InstanceId.1", machine.as_str())],
            case,
        )
        .await;
        let state = xml_element(&machines, "instanceState").unwrap_or_else(|| {
            panic!("case {case:?}: expected Amazon EC2 to report the machine, got {machines}")
        });
        assert!(
            state.contains("<name>running</name>"),
            "case {case:?}: expected the deregistered host's machine to be running throughout, \
             got {state}"
        );

        // And the second half, where this row left it until last.
        if !row.disassociate_first {
            disassociate(&router, row).await;
        }

        // What the cluster is left reporting: no registered capacity and no associated provider.
        let cluster = describe_cluster(&router, row.cluster, case).await;
        assert_eq!(
            (
                count(&cluster, "registeredContainerInstancesCount", case),
                list(&cluster, "capacityProviders", case).len(),
            ),
            (0, 0),
            "case {case:?}: expected the released cluster to report no capacity and no provider, \
             got {cluster}"
        );

        // The task the client placed is left exactly as it stood: a forced deregistration
        // orphans the task rather than stopping it, and the release stops nothing either.
        let after = ok(
            &router,
            "DescribeTasks",
            json!({ "cluster": row.cluster, "tasks": [task_arn.clone()] }),
            case,
        )
        .await;
        let expected_last = match row.release_the_task_first {
            true => STOPPED,
            false => RUNNING,
        };
        assert_eq!(
            string(&after["tasks"][0], "lastStatus", case),
            expected_last,
            "case {case:?}: expected the release to leave the task as it stood, got {after}"
        );

        // And the released provider is no longer capacity the cluster can place onto: a run
        // naming it is answered as a placement with nowhere to go rather than placed.
        let (status, refused) = answered(
            &router,
            "RunTask",
            json!({
                "cluster": row.cluster,
                "taskDefinition": definition,
                "count": 1,
                "capacityProviderStrategy": [
                    { "capacityProvider": row.provider, "weight": 1 },
                ],
            }),
        )
        .await;
        assert!(
            status != 200 || !list(&refused, "failures", case).is_empty(),
            "case {case:?}: expected a run through the released provider to report that the \
             cluster cannot place it, got {status} with {refused}"
        );
        assert!(
            list(&refused, "tasks", case).is_empty(),
            "case {case:?}: expected no task to be placed through the released provider, got \
             {refused}"
        );
    }
}
