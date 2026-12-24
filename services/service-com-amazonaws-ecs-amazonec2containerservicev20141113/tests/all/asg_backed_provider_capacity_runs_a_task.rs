// SPDX-License-Identifier: CC0-1.0

//! The capacity an Auto Scaling group behind a CAPACITY PROVIDER gives the cluster the
//! provider is associated with, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`] with Amazon EC2 and Amazon EC2 Auto Scaling mounted beside this
//! service on one engine — so the host is a machine those services launched through their
//! OWN APIs and every value asserted is read back through `ListContainerInstances`,
//! `DescribeContainerInstances`, `RunTask` and `DescribeTasks`.
//!
//! # The rule under test
//!
//! `CapacityProviderStrategyItem` is about "capacity providers that are already associated
//! with a cluster", `AutoScalingGroupProvider$autoScalingGroupArn` is the binding onto the
//! group that runs that capacity, and "the EC2 launch type runs your tasks on Amazon EC2
//! instances registered to your cluster". So:
//!
//! > **An Auto Scaling group behind a capacity provider associated with a cluster IS that
//! > cluster's capacity**: each machine the group launches registers as an `ACTIVE`,
//! > agent-connected container instance of that cluster, reporting the provider as its own,
//! > and a `RunTask` naming that provider in its `capacityProviderStrategy` is answered with
//! > the task placed on one of those machines — `launchType` `EC2`, the placing
//! > `containerInstanceArn`, and a `lastStatus` that settles at `RUNNING` rather than at a
//! > `STOPPED` carrying a `stoppedReason`.
//!
//! # What the rows span
//!
//! The table differs along what the rule generalises over: WHAT the group's launch says about
//! the cluster its machines join — the documented `ECS_CLUSTER` line naming the associated
//! cluster, a launch that configures the agent with nothing at all (so the association is the
//! only thing that places the machine), and a launch naming a cluster the account holds none
//! of in the Region (which the association resolves the same way) — and the SHAPE of the
//! strategy the client then runs with: a weight alone, and a base beside it. Every row's
//! machine must become capacity and carry the task.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, create_cluster, ec2_form, emulator_with_ec2, list, ok,
    poll_until, register_definition, string, xml_element, SIGNED_REGION,
};

/// The AMI every group launches from. Well-formed (`ami-<17 hexadecimal digits>`), which is
/// all a launch needs; which AMI carries the container agent is not a fact this emulator
/// publishes.
const IMAGE_ID: &str = "ami-00000000000000002";

/// The instance type the group's one machine runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a registered host.
const ACTIVE: &str = "ACTIVE";

/// What one row's launch configures the container agent with.
#[derive(Debug, Clone, Copy)]
enum Configured {
    /// The documented shell line naming the cluster the provider is associated with.
    TheAssociatedCluster,
    /// Nothing at all: the launch carries no user data, so the association is the only thing
    /// that says which cluster the machine is capacity of.
    Nothing,
    /// A cluster this account holds none of in the Region, which is no cluster the machine
    /// could check into.
    AnotherCluster,
}

/// One row: the estate it stands up, and the strategy the client runs its task with.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    family: &'static str,
    configured: Configured,
    /// `CapacityProviderStrategyItem$base`, where the row states one.
    base: Option<i64>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the launch names the associated cluster, and the strategy a weight alone",
        cluster: "asgprovider-named-cluster",
        provider: "asgprovider-named-cp",
        group: "asgprovider-named-asg",
        family: "asgprovider-named-task",
        configured: Configured::TheAssociatedCluster,
        base: None,
    },
    Row {
        case: "the launch configures the agent with nothing, and the strategy carries a base",
        cluster: "asgprovider-silent-cluster",
        provider: "asgprovider-silent-cp",
        group: "asgprovider-silent-asg",
        family: "asgprovider-silent-task",
        configured: Configured::Nothing,
        base: Some(1),
    },
    Row {
        case: "the launch names a cluster the account does not hold, and the strategy a weight \
               alone",
        cluster: "asgprovider-stray-cluster",
        provider: "asgprovider-stray-cp",
        group: "asgprovider-stray-asg",
        family: "asgprovider-stray-task",
        configured: Configured::AnotherCluster,
        base: None,
    },
];

/// A cluster name no row creates: the launch of the third row names it, and nothing holds it.
const ABSENT_CLUSTER: &str = "asgprovider-absent-cluster";

/// The user data one row's launch template carries, base64 as a launch carries it.
fn user_data(row: &Row) -> Option<String> {
    use base64::Engine as _;

    let cluster = match row.configured {
        Configured::TheAssociatedCluster => row.cluster,
        Configured::Nothing => return None,
        Configured::AnotherCluster => ABSENT_CLUSTER,
    };
    Some(
        base64::engine::general_purpose::STANDARD.encode(format!(
            "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
        )),
    )
}

/// Create the launch template the row's group launches from, through Amazon EC2's own API.
async fn create_launch_template(router: &MultiServiceRouter, row: &Row) -> String {
    let template = format!("{}-lt", row.group);
    let encoded = user_data(row);
    let mut params: Vec<(&str, &str)> = vec![
        ("LaunchTemplateName", template.as_str()),
        ("LaunchTemplateData.ImageId", IMAGE_ID),
        ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
    ];
    if let Some(encoded) = encoded.as_deref() {
        params.push(("LaunchTemplateData.UserData", encoded));
    }
    ec2_form(router, "CreateLaunchTemplate", &params, row.case).await;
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

/// The container instances of `cluster`, as a client reads them.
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

/// The one `ACTIVE`, agent-connected host of `cluster`, waited for: the registration is the
/// agent's own and owed by the CLOCK, so this waits for the CONDITION.
async fn settled_host(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        "an ACTIVE, agent-connected container instance of the cluster",
        || async {
            json!({ "containerInstances": described_hosts(router, cluster, case).await })
        },
        |body| {
            body["containerInstances"]
                .as_array()
                .is_some_and(|hosts| {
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

#[tokio::test]
async fn an_associated_groups_machine_carries_the_task_its_strategy_places() {
    for row in ROWS {
        let case = row.case;
        // Each row stands up its own estate on an engine of its own, so what it reads can
        // only have come from the machine its own group launched.
        let router = emulator_with_ec2();
        create_cluster(&router, row.cluster, case).await;
        let instance = create_group(&router, row).await;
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

        // The capacity the group's machine owes the associated cluster.
        let host = settled_host(&router, row.cluster, case).await;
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
                row.provider.to_string(),
                Some(true),
            ),
            "case {case:?}: expected the group's machine to be an ACTIVE, agent-connected host \
             of the provider, got {host}"
        );
        let host_arn = string(&host, "containerInstanceArn", case);

        // And the task a client places through that provider's own strategy.
        let definition = register_definition(&router, row.family, case).await;
        let mut item = json!({ "capacityProvider": row.provider, "weight": 1 });
        if let Some(base) = row.base {
            item["base"] = json!(base);
        }
        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": row.cluster,
                "taskDefinition": definition,
                "count": 1,
                "capacityProviderStrategy": [item],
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
                    json!({ "cluster": row.cluster, "tasks": [task_arn.clone()] }),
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
        let task = settled["tasks"][0].clone();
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
                row.provider.to_string(),
                None,
            ),
            "case {case:?}: expected the task RUNNING on {host_arn} with launchType EC2, got \
             {task}"
        );
    }
}

/// The same estate, read for what it does NOT give: a provider whose group holds no machine
/// is capacity the cluster does not have, so a run through its strategy is refused rather than
/// placed — which is what tells a client the capacity is not there.
#[tokio::test]
async fn a_strategy_over_an_empty_group_places_no_task() {
    let case = "a provider whose group holds no machine";
    const CLUSTER: &str = "asgprovider-empty-cluster";
    const PROVIDER: &str = "asgprovider-empty-cp";
    const GROUP: &str = "asgprovider-empty-asg";
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, case).await;
    let row = Row {
        case,
        cluster: CLUSTER,
        provider: PROVIDER,
        group: GROUP,
        family: "asgprovider-empty-task",
        configured: Configured::TheAssociatedCluster,
        base: None,
    };
    let template = create_launch_template(&router, &row).await;
    let zone = format!("{SIGNED_REGION}a");
    auto_scaling(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("MinSize", "0"),
            ("MaxSize", "0"),
            ("DesiredCapacity", "0"),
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
                "managedScaling": { "status": "DISABLED" },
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
            "defaultCapacityProviderStrategy": [],
        }),
        case,
    )
    .await;
    assert_eq!(
        described_hosts(&router, CLUSTER, case).await.len(),
        0,
        "case {case:?}: expected a group holding no machine to give the cluster no host"
    );
    let definition = register_definition(&router, row.family, case).await;
    let (status, answered) = crate::ecs_wire::answered(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": definition,
            "count": 1,
            "capacityProviderStrategy": [{ "capacityProvider": PROVIDER, "weight": 1 }],
        }),
    )
    .await;
    assert!(
        status != 200 || !list(&answered, "failures", case).is_empty(),
        "case {case:?}: expected the run to report that the cluster has no capacity, got \
         {status} with {answered}"
    );
    assert!(
        list(&answered, "tasks", case).is_empty(),
        "case {case:?}: expected no task to be placed, got {answered}"
    );
}
