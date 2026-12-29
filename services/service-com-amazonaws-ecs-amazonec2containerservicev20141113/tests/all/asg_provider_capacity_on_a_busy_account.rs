// SPDX-License-Identifier: CC0-1.0

//! The capacity an Auto Scaling group behind a capacity provider gives ITS OWN cluster while the
//! account is already running other capacity — the condition a client deploying one more estate
//! into an account that has been in use for a while is in.
//!
//! # The rule under test
//!
//! `CapacityProviderStrategyItem` is about "capacity providers that are already associated with a
//! cluster", `AutoScalingGroupProvider$autoScalingGroupArn` is the binding onto the group that
//! runs that capacity, `ListContainerInstances` answers "a list of container instances in a
//! specified cluster" and "the EC2 launch type runs your tasks on Amazon EC2 instances registered
//! to your cluster". So:
//!
//! > **A cluster's capacity is its OWN providers' groups' machines, whatever else the account is
//! > running.** Each group's machine registers as an `ACTIVE`, agent-connected container instance
//! > of the cluster its provider is associated with and of no other, a `RunTask` naming that
//! > provider in its `capacityProviderStrategy` is answered with no `failures` and one task that
//! > settles at `RUNNING` with `launchType` `EC2` on exactly that machine, and the other clusters'
//! > hosts and tasks are left as they were.
//!
//! The estate under test is the one a CloudFormation stack declares — a cluster, a launch template
//! whose user data configures the agent with it, a group at desired capacity one, a provider over
//! that group and the association that makes it the cluster's default strategy — and the states it
//! reaches are all owed by the CLOCK, with no call between the deployment and the cluster
//! reporting the capacity, so each is waited for as a CONDITION.
//!
//! # What the rows span
//!
//! [`crate::asg_backed_provider_capacity_runs_a_task`] spans WHAT the launch says about the
//! cluster and the SHAPE of the strategy on an engine holding nothing else. What these rows span
//! is the COUNT of what the account already holds when the estate comes up: nothing else, one
//! other cluster with its own group, machine and running task, and eight of them — each a cluster
//! whose own capacity is acquired the same way. A reader of one cluster answers for that cluster
//! however many of them the account holds, so every row must register exactly one host, place its
//! task on that host, and leave the other clusters holding their own.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, create_cluster, ec2_form, emulator_with_ec2, list, ok,
    poll_until, register_definition, string, xml_element, SIGNED_REGION,
};

/// The AMI every group launches from. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs; which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000003";

/// The instance type every group's machine runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a host that "can accept tasks".
const ACTIVE: &str = "ACTIVE";

/// One row: the estate it stands up, and how much other capacity the account is already running
/// when it does.
struct Row {
    case: &'static str,
    /// The prefix every resource of the row is named from, so the rows share an engine's
    /// namespace without sharing a name.
    prefix: &'static str,
    /// How many OTHER clusters the account already holds, each with its own group, its own
    /// machine registered into it and a task running on that machine.
    others: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "an account running nothing else",
        prefix: "busyprov-quiet",
        others: 0,
    },
    Row {
        case: "an account already running one other cluster's capacity",
        prefix: "busyprov-one",
        others: 1,
    },
    Row {
        case: "an account already running eight other clusters' capacity",
        prefix: "busyprov-many",
        others: 8,
    },
];

/// The user data a launch carries to configure the container agent with `cluster`, base64 as a
/// launch carries it ("echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config", the documented way of
/// launching an instance into a cluster).
fn user_data(cluster: &str) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// Bring up a group named `group` at desired capacity one whose launch configures the agent with
/// `cluster`, through Amazon EC2's and Amazon EC2 Auto Scaling's own APIs, and answer the instance
/// id that group reports for the machine it launched.
async fn launch_group(
    router: &MultiServiceRouter,
    group: &str,
    cluster: &str,
    case: &str,
) -> String {
    let template = format!("{group}-lt");
    let encoded = user_data(cluster);
    ec2_form(
        router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
            ("LaunchTemplateData.UserData", encoded.as_str()),
        ],
        case,
    )
    .await;
    let zone = format!("{SIGNED_REGION}a");
    auto_scaling(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("MinSize", "1"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "1"),
            ("AvailabilityZones.member.1", zone.as_str()),
        ],
        case,
    )
    .await;
    let described = auto_scaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
        case,
    )
    .await;
    xml_element(&described, "InstanceId")
        .unwrap_or_else(|| panic!("case {case:?}: expected group {group} to hold a machine, got {described}"))
}

/// Associate `provider` — a provider over the group `group` — with `cluster`, as the cluster's
/// default strategy, through Amazon ECS's own two calls.
async fn associate_provider(
    router: &MultiServiceRouter,
    cluster: &str,
    provider: &str,
    group: &str,
    case: &str,
) {
    let group_arn = auto_scaling_group_arn(router, group, case).await;
    ok(
        router,
        "CreateCapacityProvider",
        json!({
            "name": provider,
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
        router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": cluster,
            "capacityProviders": [provider],
            "defaultCapacityProviderStrategy": [
                { "capacityProvider": provider, "weight": 1 },
            ],
        }),
        case,
    )
    .await;
}

/// The container instances of `cluster` as a client reads them: the `ACTIVE` listing, then the
/// describe of what it named.
async fn described_hosts(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<Value> {
    let listing = ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster, "status": ACTIVE }),
        case,
    )
    .await;
    let arns: Vec<String> = list(&listing, "containerInstanceArns", case)
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    if arns.is_empty() {
        return Vec::new();
    }
    let body = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": cluster, "containerInstances": arns }),
        case,
    )
    .await;
    list(&body, "containerInstances", case)
}

/// The ONE `ACTIVE`, agent-connected host of `cluster`, waited for: the registration is the
/// agent's own and owed by the CLOCK, so this waits for the CONDITION rather than for a span.
async fn settled_host(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        "an ACTIVE, agent-connected container instance of the cluster",
        || async { json!({ "containerInstances": described_hosts(router, cluster, case).await }) },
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
        "case {case:?}: expected cluster {cluster} to hold its own one host, got {body}"
    );
    hosts
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the host of {cluster} back, got {body}"))
}

/// Place one task of `family` on `cluster` through `provider`'s own strategy and answer the task
/// the run reports, having checked the run itself was served.
async fn placed_task(
    router: &MultiServiceRouter,
    cluster: &str,
    family: &str,
    provider: &str,
    case: &str,
) -> String {
    let definition = register_definition(router, family, case).await;
    let run = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": definition,
            "count": 1,
            "capacityProviderStrategy": [{ "capacityProvider": provider, "weight": 1 }],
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
        "case {case:?}: expected one task and no failure from the run on {cluster}, got {run}"
    );
    string(&run["tasks"][0], "taskArn", case)
}

/// The task `task_arn` of `cluster` once it has settled, which is the state a client acts on.
async fn settled_task(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> Value {
    let owned = task_arn.to_string();
    let settled = poll_until(
        case,
        "the placed task to settle",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [owned.clone()] }),
                case,
            )
        },
        |body| {
            matches!(
                body["tasks"][0]["lastStatus"].as_str(),
                Some("RUNNING") | Some("STOPPED")
            )
        },
    )
    .await;
    settled["tasks"][0].clone()
}

/// RULE: a cluster's capacity is its own provider's group's machine and the task that strategy
/// places goes onto it, however much other capacity the account is already running.
#[tokio::test]
async fn a_providers_group_is_its_own_clusters_capacity_whatever_else_the_account_runs() {
    for row in ROWS {
        let case = row.case;
        // Each row stands its estate up on an engine of its own, so what it reads can only have
        // come from the machines its own calls launched.
        let router = emulator_with_ec2();

        // The capacity the account is ALREADY running: other clusters, each acquiring its own
        // through a provider over its own group, each with a task of its own on it.
        let mut others: Vec<(String, String)> = Vec::new();
        for index in 0..row.others {
            let cluster = format!("{}-other-{index}", row.prefix);
            let provider = format!("{}-other-cp-{index}", row.prefix);
            let group = format!("{}-other-asg-{index}", row.prefix);
            create_cluster(&router, &cluster, case).await;
            launch_group(&router, &group, &cluster, case).await;
            associate_provider(&router, &cluster, &provider, &group, case).await;
            let host = settled_host(&router, &cluster, case).await;
            let host_arn = string(&host, "containerInstanceArn", case);
            let family = format!("{}-other-task-{index}", row.prefix);
            let task_arn = placed_task(&router, &cluster, &family, &provider, case).await;
            // The other cluster's own task is left running on its own host, which is what makes
            // the account BUSY while the estate under test comes up.
            let task = settled_task(&router, &cluster, &task_arn, case).await;
            others.push((cluster, host_arn));
            assert_eq!(
                string(&task, "lastStatus", case),
                "RUNNING".to_string(),
                "case {case:?}: expected the other cluster's task to be running, got {task}"
            );
        }

        // The estate under test, declared exactly as a stack declares it: the cluster, the group
        // whose launch configures the agent with it, the provider over that group, and the
        // association that makes the provider the cluster's default strategy.
        let cluster = format!("{}-cluster", row.prefix);
        let provider = format!("{}-cp", row.prefix);
        let group = format!("{}-asg", row.prefix);
        create_cluster(&router, &cluster, case).await;
        let instance = launch_group(&router, &group, &cluster, case).await;
        associate_provider(&router, &cluster, &provider, &group, case).await;

        // The capacity the group's machine owes the associated cluster.
        let host = settled_host(&router, &cluster, case).await;
        assert_eq!(
            (
                string(&host, "ec2InstanceId", case),
                string(&host, "status", case),
                string(&host, "capacityProviderName", case),
                host["agentConnected"].as_bool(),
            ),
            (
                instance.clone(),
                ACTIVE.to_string(),
                provider.clone(),
                Some(true),
            ),
            "case {case:?}: expected the group's machine to be an ACTIVE, agent-connected host of \
             {provider}, got {host}"
        );
        let host_arn = string(&host, "containerInstanceArn", case);

        // And the task a client places through that provider's own strategy, on that machine.
        let family = format!("{}-task", row.prefix);
        let task_arn = placed_task(&router, &cluster, &family, &provider, case).await;
        let task = settled_task(&router, &cluster, &task_arn, case).await;
        assert_eq!(
            (
                string(&task, "lastStatus", case),
                string(&task, "launchType", case),
                string(&task, "containerInstanceArn", case),
                string(&task, "capacityProviderName", case),
                task["stoppedReason"].as_str(),
            ),
            (
                "RUNNING".to_string(),
                "EC2".to_string(),
                host_arn.clone(),
                provider.clone(),
                None,
            ),
            "case {case:?}: expected the task RUNNING on {host_arn} with launchType EC2, got {task}"
        );

        // And every other cluster still holds its own one host: the estate that came up last took
        // none of them and was given none of theirs.
        for (other, other_host) in &others {
            let hosts = described_hosts(&router, other, case).await;
            let arns: Vec<String> = hosts
                .iter()
                .map(|host| string(host, "containerInstanceArn", case))
                .collect();
            assert_eq!(
                arns,
                vec![other_host.clone()],
                "case {case:?}: expected cluster {other} to still hold its own one host, got \
                 {hosts:?}"
            );
        }
    }
}
