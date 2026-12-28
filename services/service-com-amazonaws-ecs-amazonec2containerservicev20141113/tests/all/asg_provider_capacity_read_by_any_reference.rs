// SPDX-License-Identifier: CC0-1.0

//! The capacity an Auto Scaling group behind a capacity provider gives a cluster, read the way a
//! CLIENT reads it — through every reference the API admits for the cluster and every shape its
//! reads take — with Amazon EC2 and Amazon EC2 Auto Scaling mounted beside this service on one
//! engine, so the host is a machine those services launched through their own APIs.
//!
//! # The rule under test
//!
//! `ListContainerInstances$status` is a FILTER ("filters the container instances by status … if
//! you don't specify this parameter, the default is to include container instances set to all
//! states other than `INACTIVE`"), `DescribeContainerInstances$include` names EXTRA fields
//! ("specifies whether you want to see the resource tags for the container instance", the health
//! status field), and every cluster-scoped member of this API is "the short name or full Amazon
//! Resource Name (ARN) of the cluster". So:
//!
//! > **How a client NAMES the cluster and how it ASKS for the capacity does not change what the
//! > capacity IS.** Once an associated provider's group has launched a machine, that machine is
//! > reported as an `ACTIVE`, agent-connected container instance of the cluster whether the
//! > request names the cluster by its short name or by its ARN, whether the listing filters by
//! > `ACTIVE` or takes the default (everything but `INACTIVE`), and whether the describe asks for
//! > the extra fields or none of them — and a `RunTask` on that same cluster reference, through
//! > that provider's strategy, is answered with no `failures` and one task that settles `RUNNING`
//! > with `launchType` `EC2` on exactly that container instance.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: WHICH reference the whole sequence names
//! the cluster by (its short name, and its full ARN), WHETHER the listing states the `ACTIVE`
//! filter or leaves it to the member's documented default, and WHICH of the `include` fields the
//! describe asks for (none, the tags, and the tags beside the health status). The sibling suite
//! `asg_backed_provider_capacity_runs_a_task.rs` spans what the group's LAUNCH says about the
//! cluster; this one holds the launch fixed and varies the client.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, create_cluster, ec2_form, emulator_with_ec2, list, ok,
    poll_until, register_definition, string, SIGNED_REGION,
};

/// The image every group here launches from, in the printed form Amazon EC2 issues an AMI id in.
/// Which AMI carries the container agent is not a fact this emulator publishes, so a well-formed
/// id is all a launch needs.
const IMAGE_ID: &str = "ami-00000000000000003";

/// The instance type the group's one machine runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a host that "can accept tasks".
const ACTIVE: &str = "ACTIVE";

/// How one row names the cluster in every request it makes.
#[derive(Debug, Clone, Copy)]
enum Names {
    /// "The short name … of the cluster".
    ShortName,
    /// "… or full Amazon Resource Name (ARN) of the cluster".
    Arn,
}

/// One row: the estate it stands up, and the shape of the reads the client makes on it.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    family: &'static str,
    names: Names,
    /// `ListContainerInstances$status`, or `None` for the listing that states no filter and so
    /// takes the member's documented default.
    filter: Option<&'static str>,
    /// `DescribeContainerInstances$include` — the extra fields the describe asks for.
    include: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "the short name, a listing with no status filter and a describe asking for nothing",
        cluster: "asgread-name-cluster",
        provider: "asgread-name-cp",
        group: "asgread-name-asg",
        family: "asgread-name-task",
        names: Names::ShortName,
        filter: None,
        include: &[],
    },
    Row {
        case: "the cluster ARN, a listing with no status filter and a describe asking for tags",
        cluster: "asgread-arn-cluster",
        provider: "asgread-arn-cp",
        group: "asgread-arn-asg",
        family: "asgread-arn-task",
        names: Names::Arn,
        filter: None,
        include: &["TAGS"],
    },
    Row {
        case: "the cluster ARN, a listing filtered ACTIVE and a describe asking for tags and \
               health",
        cluster: "asgread-health-cluster",
        provider: "asgread-health-cp",
        group: "asgread-health-asg",
        family: "asgread-health-task",
        names: Names::Arn,
        filter: Some(ACTIVE),
        include: &["TAGS", "CONTAINER_INSTANCE_HEALTH"],
    },
];

/// The user data the row's launch template carries: the documented line that configures the
/// container agent with the cluster the provider is associated with, base64 as a launch carries it
/// ("user data must be base64-encoded").
fn user_data(cluster: &str) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// Bring the row's group up at desired capacity one, through Amazon EC2's and Amazon EC2 Auto
/// Scaling's own APIs, and answer the instance id Auto Scaling reports for the machine it
/// launched.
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
    crate::ecs_wire::xml_element(&described, "InstanceId").unwrap_or_else(|| {
        panic!(
            "case {:?}: expected the group to hold a machine, got {described}",
            row.case
        )
    })
}

/// The container instances of `cluster` as THIS ROW's client reads them: the listing it asks for,
/// then the describe it asks for.
async fn described_hosts(router: &MultiServiceRouter, row: &Row, cluster: &str) -> Vec<Value> {
    let case = row.case;
    let mut listing_request = json!({ "cluster": cluster });
    if let Some(status) = row.filter {
        listing_request["status"] = json!(status);
    }
    let listing = ok(router, "ListContainerInstances", listing_request, case).await;
    let arns: Vec<String> = list(&listing, "containerInstanceArns", case)
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    if arns.is_empty() {
        return Vec::new();
    }
    let mut describe_request = json!({ "cluster": cluster, "containerInstances": arns });
    if !row.include.is_empty() {
        describe_request["include"] = json!(row.include);
    }
    let body = ok(router, "DescribeContainerInstances", describe_request, case).await;
    list(&body, "containerInstances", case)
}

/// The one `ACTIVE`, agent-connected host of `cluster`, waited for: the registration is the
/// agent's own and owed by the CLOCK, so this waits for the CONDITION rather than for a span.
async fn settled_host(router: &MultiServiceRouter, row: &Row, cluster: &str) -> Value {
    let case = row.case;
    let body = poll_until(
        case,
        "an ACTIVE, agent-connected container instance of the cluster",
        || async { json!({ "containerInstances": described_hosts(router, row, cluster).await }) },
        |body| {
            body["containerInstances"].as_array().is_some_and(|hosts| {
                hosts.iter().any(|host| {
                    host["agentConnected"].as_bool() == Some(true)
                        && host["status"].as_str() == Some(ACTIVE)
                })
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
async fn an_associated_groups_capacity_is_the_same_whichever_way_a_client_reads_it() {
    for row in ROWS {
        let case = row.case;
        // Each row stands up its own estate on an engine of its own, so what it reads can only
        // have come from the machine its own group launched.
        let router = emulator_with_ec2();
        let cluster_arn = create_cluster(&router, row.cluster, case).await;
        let cluster = match row.names {
            Names::ShortName => row.cluster.to_string(),
            Names::Arn => cluster_arn.clone(),
        };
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
                "cluster": cluster,
                "capacityProviders": [row.provider],
                "defaultCapacityProviderStrategy": [
                    { "capacityProvider": row.provider, "weight": 1 },
                ],
            }),
            case,
        )
        .await;

        // The capacity the group's machine owes the associated cluster, read this row's way.
        let host = settled_host(&router, row, &cluster).await;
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
            "case {case:?}: expected the group's machine to be an ACTIVE, agent-connected host of \
             the provider, got {host}"
        );
        let host_arn = string(&host, "containerInstanceArn", case);

        // And the task a client places on that capacity through the same cluster reference.
        let definition = register_definition(&router, row.family, case).await;
        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": cluster,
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
        let settled = poll_until(
            case,
            "the placed task to settle",
            || {
                ok(
                    &router,
                    "DescribeTasks",
                    json!({ "cluster": cluster, "tasks": [task_arn.clone()] }),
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
                task["stoppedReason"].as_str(),
            ),
            (
                "RUNNING".to_string(),
                "EC2".to_string(),
                host_arn.clone(),
                None,
            ),
            "case {case:?}: expected the task RUNNING on {host_arn} with launchType EC2, got {task}"
        );
    }
}
