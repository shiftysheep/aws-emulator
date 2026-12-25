// SPDX-License-Identifier: CC0-1.0

//! Which cluster an Auto Scaling group's machine is CAPACITY OF, over the two things that can
//! name one.
//!
//! The rule under test, from `AutoScalingGroupProvider$autoScalingGroupArn` (a provider is the
//! binding onto one Auto Scaling group), `CapacityProviderStrategyItem` ("Only capacity
//! providers that are already associated with a cluster ... can be used in a capacity provider
//! strategy"), `ContainerInstance$capacityProviderName` ("The capacity provider that's
//! associated with the container instance"), `ContainerInstance$status` (`ACTIVE` "indicates
//! that the container instance can accept tasks") and `ContainerInstance$agentConnected` ("Only
//! instances connected to an agent can accept task placement requests"):
//!
//! > **The Auto Scaling group a capacity provider binds is the capacity of the cluster that
//! > provider is associated with.** A running instance the group holds registers as an `ACTIVE`,
//! > agent-connected container instance of that cluster, reporting the provider as its
//! > `capacityProviderName`, wherever the machine's own launch does not put it in a cluster of
//! > the account — the launch configured the agent with no cluster, or with one this account
//! > holds no active cluster for in the machine's Region. A launch that named a cluster of the
//! > account checks into THAT cluster, and a machine no such group launched is its own
//! > configuration's to place, so it registers nowhere.
//!
//! The rows differ along exactly what the rule generalises over: what the launch says about the
//! agent's own cluster (the documented `ECS_CLUSTER` line naming the cluster, no user data at
//! all, and a line naming a cluster the account does not hold), whether a capacity provider
//! associates the group with a cluster at all, and which of the two forms
//! `autoScalingGroupArn` admits the provider's binding is spelled in (the group's bare name and
//! its full ARN).
//!
//! Three crates have to agree for this to hold, and this crate's harness mounts all three on one
//! engine ([`emulator_with_ec2`]): Amazon EC2 holds the launch template and the machine, Amazon
//! EC2 Auto Scaling holds the group and launches into it, and Amazon ECS owns the provider, the
//! cluster and the registration. Nothing is written into a store by hand — the group, its launch
//! template and the provider are created through their own APIs, and every assertion reads what
//! one of those services persisted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    associate_capacity_providers, auto_scaling, create_cluster, ec2_form, emulator_with_ec2, list,
    ok, poll_until, string, SIGNED_REGION,
};

/// The AMI every launch boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a launch
/// needs; which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000002";

/// The instance type every host is launched as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a registered host.
const ACTIVE: &str = "ACTIVE";

/// `Task$launchType` of a task placed on a container instance of the cluster.
const LAUNCH_TYPE_EC2: &str = "EC2";

/// The cluster a row's launch names when it names one the account does not hold: inside
/// `CreateCluster`'s own name format, and deliberately no cluster of this account.
const ABSENT_CLUSTER: &str = "providedgroupabsentcluster";

/// What one row's launch says about the agent's own cluster.
#[derive(Debug, Clone, Copy)]
enum AgentConfiguration {
    /// The documented shell line naming the row's own cluster.
    ItsOwn,
    /// No user data at all, so nothing of the launch names a cluster.
    None,
    /// The documented shell line naming a cluster the account does not hold
    /// ([`ABSENT_CLUSTER`]).
    Absent,
}

/// One row: the estate it builds and what its launch says about the agent.
struct Row {
    case: &'static str,
    configuration: AgentConfiguration,
    /// Whether the provider's binding names the group by its full ARN rather than by its bare
    /// name — `AutoScalingGroupProvider$autoScalingGroupArn` is "the Amazon Resource Name (ARN)
    /// that identifies the Auto Scaling group, or the Auto Scaling group name", so both forms
    /// name the same group and bind the same capacity.
    bind_by_arn: bool,
    /// `Some(provider)` for a row whose group a capacity provider binds and whose provider the
    /// cluster is associated with; `None` for a group no provider binds at all.
    provider: Option<&'static str>,
    cluster: &'static str,
    group: &'static str,
    launch_template: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the launch names the cluster, and a provider binds the group",
        configuration: AgentConfiguration::ItsOwn,
        bind_by_arn: false,
        provider: Some("providedgroupnamedprovider"),
        cluster: "providedgroupnamedcluster",
        group: "providedgroup-named-asg",
        launch_template: "providedgroup-named-lt",
    },
    Row {
        case: "the launch names no cluster, so the association is the only word",
        configuration: AgentConfiguration::None,
        bind_by_arn: false,
        provider: Some("providedgroupbareprovider"),
        cluster: "providedgroupbarecluster",
        group: "providedgroup-bare-asg",
        launch_template: "providedgroup-bare-lt",
    },
    Row {
        case: "the launch names a cluster the account does not hold",
        configuration: AgentConfiguration::Absent,
        bind_by_arn: false,
        provider: Some("providedgroupabsentprovider"),
        cluster: "providedgroupabsentowncluster",
        group: "providedgroup-absent-asg",
        launch_template: "providedgroup-absent-lt",
    },
    Row {
        case: "no provider binds the group, so nothing names the machine's cluster",
        configuration: AgentConfiguration::None,
        bind_by_arn: false,
        provider: None,
        cluster: "providedgroupunboundcluster",
        group: "providedgroup-unbound-asg",
        launch_template: "providedgroup-unbound-lt",
    },
    Row {
        case: "the provider binds the group by the group's own full ARN",
        configuration: AgentConfiguration::None,
        bind_by_arn: true,
        provider: Some("providedgrouparnprovider"),
        cluster: "providedgrouparncluster",
        group: "providedgroup-arn-asg",
        launch_template: "providedgroup-arn-lt",
    },
];

/// The user data a row's launch template carries, base64 as a launch carries it — or `None` for
/// a launch that carries none at all.
fn launch_user_data(row: &Row) -> Option<String> {
    use base64::Engine as _;

    let named = match row.configuration {
        AgentConfiguration::ItsOwn => row.cluster,
        AgentConfiguration::Absent => ABSENT_CLUSTER,
        AgentConfiguration::None => return None,
    };
    Some(
        base64::engine::general_purpose::STANDARD.encode(format!(
            "#!/bin/bash\necho ECS_CLUSTER={named} >> /etc/ecs/ecs.config\n"
        )),
    )
}

/// Create the launch template a row's group launches from, through Amazon EC2's own API.
async fn create_launch_template(router: &MultiServiceRouter, row: &Row, case: &str) {
    let user_data = launch_user_data(row);
    let mut members = vec![
        ("LaunchTemplateName", row.launch_template),
        ("LaunchTemplateData.ImageId", IMAGE_ID),
        ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
    ];
    if let Some(user_data) = user_data.as_deref() {
        members.push(("LaunchTemplateData.UserData", user_data));
    }
    ec2_form(router, "CreateLaunchTemplate", &members, case).await;
}

/// Create the Auto Scaling group a row's capacity comes from: one instance, launched from the
/// row's own launch template, through that service's own API.
async fn create_group(router: &MultiServiceRouter, row: &Row, case: &str) {
    let zone = format!("{SIGNED_REGION}a");
    auto_scaling(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", row.group),
            ("LaunchTemplate.LaunchTemplateName", row.launch_template),
            ("MinSize", "1"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "1"),
            ("AvailabilityZones.member.1", zone.as_str()),
        ],
        case,
    )
    .await;
}

/// The ARN Amazon EC2 Auto Scaling minted for `group`, read through that service's own API — the
/// other form `autoScalingGroupArn` admits for the same group.
async fn group_arn(router: &MultiServiceRouter, group: &str, case: &str) -> String {
    let payload = auto_scaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
        case,
    )
    .await;
    crate::ecs_wire::xml_elements(&payload, "AutoScalingGroupARN")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no ARN reported for {group} in {payload}"))
}

/// The instance ids Amazon EC2 Auto Scaling reports for `group`, read through that service's own
/// API — what makes a registration BACKED by a machine the group really holds.
async fn group_instances(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<String> {
    let payload = auto_scaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
        case,
    )
    .await;
    crate::ecs_wire::xml_elements(&payload, "InstanceId")
}

/// The container instances of `cluster` with status `ACTIVE`, as `ListContainerInstances` reports
/// them.
async fn active_arns(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster, "status": ACTIVE }),
        case,
    )
    .await
}

#[tokio::test]
async fn a_provider_bound_group_is_the_capacity_of_the_cluster_it_is_associated_with() {
    let router = emulator_with_ec2();

    // Every row's estate is built first, on ONE engine: the settle pass that materialises these
    // registrations looks at every instance of the account at once, so the row that must register
    // NOWHERE is judged by the same pass that registered the others.
    for row in ROWS {
        let case = row.case;
        create_cluster(&router, row.cluster, case).await;
        create_launch_template(&router, row, case).await;
        create_group(&router, row, case).await;
        if let Some(provider) = row.provider {
            let reference = match row.bind_by_arn {
                true => group_arn(&router, row.group, case).await,
                false => row.group.to_string(),
            };
            ok(
                &router,
                "CreateCapacityProvider",
                json!({
                    "name": provider,
                    "autoScalingGroupProvider": { "autoScalingGroupArn": reference },
                }),
                case,
            )
            .await;
            associate_capacity_providers(&router, row.cluster, &[provider], case).await;
        }
    }

    for row in ROWS {
        let case = row.case;
        let Some(provider) = row.provider else {
            continue;
        };
        let listed = poll_until(
            case,
            "the group's machine to register as a container instance of the cluster",
            || active_arns(&router, row.cluster, case),
            |reported| !list(reported, "containerInstanceArns", case).is_empty(),
        )
        .await;
        let arns = list(&listed, "containerInstanceArns", case);
        assert_eq!(
            arns.len(),
            1,
            "case {case:?}: the group holds one instance, so {} holds one registration of it, \
             got {listed}",
            row.cluster
        );

        let described = ok(
            &router,
            "DescribeContainerInstances",
            json!({ "cluster": row.cluster, "containerInstances": arns }),
            case,
        )
        .await;
        let reported = list(&described, "containerInstances", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected the registration back, got \
                                       {described}"));
        assert_eq!(
            (
                reported["status"].as_str(),
                reported["agentConnected"].as_bool(),
                reported["capacityProviderName"].as_str(),
            ),
            (Some(ACTIVE), Some(true), Some(provider)),
            "case {case:?}: expected an ACTIVE, agent-connected instance of {provider}, got \
             {reported}"
        );
        // BACKED: the machine under the registration is one the group the provider binds really
        // holds, which Amazon EC2 Auto Scaling reports itself.
        let machine = string(&reported, "ec2InstanceId", case);
        let held = group_instances(&router, row.group, case).await;
        assert!(
            held.contains(&machine),
            "case {case:?}: expected {machine} among {}'s instances, got {held:?}",
            row.group
        );

        // And that capacity is what a placement through the provider's own strategy lands on.
        let family = format!("{}task", row.cluster);
        ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "networkMode": "bridge",
                "requiresCompatibilities": ["EC2"],
                "containerDefinitions": [{
                    "name": "app",
                    "image": "public.ecr.aws/docker/library/busybox:1.36",
                    "memory": 128,
                    "essential": true,
                }],
            }),
            case,
        )
        .await;
        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": row.cluster,
                "taskDefinition": family,
                "count": 1,
                "capacityProviderStrategy": [{ "capacityProvider": provider, "weight": 1 }],
            }),
            case,
        )
        .await;
        assert!(
            list(&run, "failures", case).is_empty(),
            "case {case:?}: expected the run through {provider} to report no failures, got {run}"
        );
        let placed = list(&run, "tasks", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected a task from RunTask, got {run}"));
        assert_eq!(
            (
                placed["launchType"].as_str(),
                placed["containerInstanceArn"].as_str(),
            ),
            (
                Some(LAUNCH_TYPE_EC2),
                arns.first().and_then(Value::as_str),
            ),
            "case {case:?}: expected the task placed on the group's own instance, got {placed}"
        );
    }

    // The row no provider binds: the same passes that registered the others looked at its machine
    // too, and nothing named a cluster for it, so its cluster holds no capacity.
    for row in ROWS {
        let case = row.case;
        if row.provider.is_some() {
            continue;
        }
        let machines = group_instances(&router, row.group, case).await;
        assert_eq!(
            machines.len(),
            1,
            "case {case:?}: the group must hold its machine for the absence to mean anything, \
             got {machines:?}"
        );
        let listed = active_arns(&router, row.cluster, case).await;
        assert!(
            list(&listed, "containerInstanceArns", case).is_empty(),
            "case {case:?}: expected no container instance in {}, got {listed}",
            row.cluster
        );
    }
}
