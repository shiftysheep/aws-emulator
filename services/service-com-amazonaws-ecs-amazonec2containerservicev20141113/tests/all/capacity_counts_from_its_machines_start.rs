// SPDX-License-Identifier: CC0-1.0

//! WHEN the capacity an Amazon EC2 instance gives a cluster starts counting: the LAUNCH that
//! created the machine, and never a span Amazon ECS adds after it — driven end to end over the
//! shared wire harness in [`crate::ecs_wire`] with Amazon EC2, Amazon EC2 Auto Scaling and
//! Parameter Store mounted beside this service on one engine, so every resource is created
//! through its OWN API and every value asserted is read back through one.
//!
//! RULE under test, from `RegisterContainerInstance` ("this action is only used by the Amazon
//! ECS agent, and it is not intended for use outside of the agent ... Registers an EC2 instance
//! into the specified cluster") read together with the EC2 launch type ("runs your tasks on
//! Amazon EC2 instances registered to your cluster") and `ManagedScaling`'s "if managed scaling
//! is off, the user must manage the scaling of the Auto Scaling group":
//!
//! > **An instance of the account whose user data configures the container agent with a cluster
//! > of the account is that cluster's `ACTIVE`, agent-connected container instance from the
//! > LAUNCH that created the machine** — the agent is part of the guest and comes up with it, so
//! > the cluster reports the host on the FIRST read after the call that created it, whether that
//! > call was an Auto Scaling group's capacity change (which holds its member in service by the
//! > time it answers) or a `RunInstances` of the caller's own, and with no further span of Amazon
//! > ECS's own to wait out.
//!
//! Why it is a rule about the FIRST read rather than about a duration: a client of a
//! capacity-provider flow chains several lifecycle steps (capacity registers, a service places a
//! task on it, the task stops, the capacity goes) and polls each one at AWS scale — tens of
//! seconds per look. Every span this emulator interposes AFTER the call that already decided a
//! step costs such a client one whole polling interval, so a span added on top of a machine's own
//! creation is invisible work that pushes a chained flow past its own deadlines.
//!
//! The rows differ along what the rule generalises over: HOW the machine was launched (an Auto
//! Scaling group capacity change through `UpdateAutoScalingGroup`, the same change through
//! `SetDesiredCapacity`, and a `RunInstances` launch the caller made itself), how many machines
//! the change asks for (one, two) and how the group's provider states its (off) managed scaling.
//!
//! The last leg drives the whole capacity-provider flow the rule exists for — a service placed
//! through the provider reaching `runningCount` 1 on the registered host, scaled back to zero,
//! deleted, and the capacity taken away again — so the chain a client polls is proved to settle
//! and not merely its first step. Every wait there ends on the CONDITION, with a deadline only so
//! a convergence that never happens fails the case instead of hanging it.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, auto_scaling_group_arn, create_cluster, ec2_form, list, ok, poll_until, string,
    xml_element, xml_elements, SIGNED_REGION,
};

/// The public parameter AWS publishes the ECS-optimized AMI's id under, which is where a launch
/// reads the image the container agent ships in.
const ECS_OPTIMIZED_AMI_PARAMETER: &str =
    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id";

/// The instance type every machine below is launched as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `ContainerInstance$status` of a registration whose host can take placements.
const ACTIVE: &str = "ACTIVE";

/// `Task$desiredStatus` of a task that is wanted running.
const RUNNING: &str = "RUNNING";

/// Which writer the owner raises the group's capacity with, or no group at all: a machine the
/// CALLER launched itself through Amazon EC2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launch {
    /// `UpdateAutoScalingGroup`, which carries `DesiredCapacity` beside the rest of the group's
    /// configuration.
    UpdateAutoScalingGroup,
    /// `SetDesiredCapacity`, which "sets the size of the specified Auto Scaling group".
    SetDesiredCapacity,
    /// `RunInstances`: the machine is the caller's own.
    RunInstances,
}

/// One row: how the machines are launched, how many of them, how the provider states its (off)
/// managed scaling, whether the row drives the whole capacity-provider flow afterwards, and the
/// names this row's own resources take so no two rows collide.
struct Row {
    case: &'static str,
    launch: Launch,
    /// How many machines the launch brings up, which is how many hosts must register.
    hosts: usize,
    /// Whether the provider states `managedScaling: {status: DISABLED}`, or no `managedScaling`
    /// block at all (the documented default, which is off).
    states_managed_scaling: bool,
    /// Whether this row goes on to place a service through the provider and tear it down again.
    drives_the_flow: bool,
    slug: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "one host raised by UpdateAutoScalingGroup, then the whole provider-driven flow",
        launch: Launch::UpdateAutoScalingGroup,
        hosts: 1,
        states_managed_scaling: true,
        drives_the_flow: true,
        slug: "cpspanone",
    },
    Row {
        case: "two hosts raised by SetDesiredCapacity on a provider stating no managed-scaling \
               block",
        launch: Launch::SetDesiredCapacity,
        hosts: 2,
        states_managed_scaling: false,
        drives_the_flow: false,
        slug: "cpspantwo",
    },
    Row {
        case: "a machine the caller launched itself with RunInstances",
        launch: Launch::RunInstances,
        hosts: 1,
        states_managed_scaling: true,
        drives_the_flow: false,
        slug: "cpspanown",
    },
];

/// Amazon ECS, Amazon EC2, Amazon EC2 Auto Scaling and Parameter Store over ONE shared engine:
/// the four stores this rule spans, mounted the way the production router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_autoscaling_autoscaling_2011_01_01::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(engine));
    router
}

/// The value Parameter Store holds for one public parameter, read the way a client resolves the
/// ECS-optimized AMI before it configures a launch.
async fn published_image_id(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "AmazonSSM.GetParameter")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /ssm/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&json!({ "Name": name })).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    parsed["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a value for {name}, got {parsed}"))
        .to_string()
}

/// The user data a launch carries: "user data must be base64-encoded"
/// (`RunInstancesRequest$UserData`), which is what an SDK does to the shell line the documented
/// way of joining a cluster writes ("echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config").
fn agent_user_data(cluster: &str) -> String {
    use ::base64::Engine as _;

    ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// One VPC and one subnet of it, created through Amazon EC2's own API: where this row's machines
/// are placed.
async fn given_subnet(router: &MultiServiceRouter, block: &str, case: &str) -> String {
    let created = ec2_form(router, "CreateVpc", &[("CidrBlock", block)], case).await;
    let vpc = xml_element(&created, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a vpcId, got {created}"));
    let zone = format!("{SIGNED_REGION}a");
    let subnet = ec2_form(
        router,
        "CreateSubnet",
        &[
            ("VpcId", vpc.as_str()),
            ("CidrBlock", block.replace("0.0/16", "0.0/24").as_str()),
            ("AvailabilityZone", zone.as_str()),
        ],
        case,
    )
    .await;
    xml_element(&subnet, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a subnetId, got {subnet}"))
}

/// The container-instance ARNs the cluster reports as `ACTIVE` capacity.
async fn active_capacity(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster, "status": ACTIVE }),
        case,
    )
    .await;
    list(&listed, "containerInstanceArns", case)
}

/// Those container instances as `DescribeContainerInstances` reports them, narrowed to the ones
/// whose agent is connected and whose status is `ACTIVE`.
async fn described_capacity(
    router: &MultiServiceRouter,
    cluster: &str,
    arns: &[Value],
    case: &str,
) -> Vec<Value> {
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": cluster, "containerInstances": arns }),
        case,
    )
    .await;
    list(&described, "containerInstances", case)
        .into_iter()
        .filter(|instance| {
            instance["status"].as_str() == Some(ACTIVE)
                && instance["agentConnected"].as_bool() == Some(true)
        })
        .collect()
}

/// `Service$runningCount` of one service, as a client reads it.
async fn running_count(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    case: &str,
) -> i64 {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service] }),
        case,
    )
    .await;
    described["services"][0]["runningCount"]
        .as_i64()
        .unwrap_or(-1)
}

#[tokio::test]
async fn capacity_counts_from_the_launch_that_created_its_machine() {
    let router = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let cluster = format!("{}-cluster", row.slug);
        let group = format!("{}-asg", row.slug);
        let provider = format!("{}-cp", row.slug);
        let template = format!("{}-lt", row.slug);

        create_cluster(&router, &cluster, case).await;
        let subnet = given_subnet(&router, &format!("10.{}.0.0/16", 70 + index), case).await;
        let image_id = published_image_id(&router, ECS_OPTIMIZED_AMI_PARAMETER, case).await;
        let user_data = agent_user_data(&cluster);
        ec2_form(
            &router,
            "CreateLaunchTemplate",
            &[
                ("LaunchTemplateName", template.as_str()),
                ("LaunchTemplateData.ImageId", image_id.as_str()),
                ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
                ("LaunchTemplateData.UserData", user_data.as_str()),
            ],
            case,
        )
        .await;

        // The group holds NO capacity when it is created, and the provider over it is the
        // cluster's default strategy: the capacity is the owner's to add afterwards.
        let max_size = (row.hosts + 1).to_string();
        auto_scaling(
            &router,
            "CreateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", group.as_str()),
                ("LaunchTemplate.LaunchTemplateName", template.as_str()),
                ("LaunchTemplate.Version", "$Latest"),
                ("MinSize", "0"),
                ("MaxSize", max_size.as_str()),
                ("DesiredCapacity", "0"),
                ("VPCZoneIdentifier", subnet.as_str()),
            ],
            case,
        )
        .await;
        let group_arn = auto_scaling_group_arn(&router, &group, case).await;
        let mut binding = json!({
            "autoScalingGroupArn": group_arn,
            "managedTerminationProtection": "DISABLED",
        });
        if row.states_managed_scaling {
            binding["managedScaling"] = json!({ "status": "DISABLED" });
        }
        ok(
            &router,
            "CreateCapacityProvider",
            json!({ "name": provider, "autoScalingGroupProvider": binding }),
            case,
        )
        .await;
        let strategy = json!([{ "capacityProvider": provider, "weight": 1, "base": 0 }]);
        ok(
            &router,
            "PutClusterCapacityProviders",
            json!({
                "cluster": cluster,
                "capacityProviders": [provider],
                "defaultCapacityProviderStrategy": strategy,
            }),
            case,
        )
        .await;

        // The launch, and the machines it brought up — read back through the service that
        // launched them.
        let wanted = row.hosts.to_string();
        let launched: Vec<String> = match row.launch {
            Launch::UpdateAutoScalingGroup | Launch::SetDesiredCapacity => {
                let parameters: Vec<(&str, &str)> = match row.launch {
                    Launch::UpdateAutoScalingGroup => vec![
                        ("AutoScalingGroupName", group.as_str()),
                        ("DesiredCapacity", wanted.as_str()),
                        ("MinSize", "0"),
                    ],
                    _ => vec![
                        ("AutoScalingGroupName", group.as_str()),
                        ("DesiredCapacity", wanted.as_str()),
                    ],
                };
                let action = match row.launch {
                    Launch::UpdateAutoScalingGroup => "UpdateAutoScalingGroup",
                    _ => "SetDesiredCapacity",
                };
                auto_scaling(&router, action, &parameters, case).await;
                xml_elements(
                    &auto_scaling(
                        &router,
                        "DescribeAutoScalingGroups",
                        &[("AutoScalingGroupNames.member.1", group.as_str())],
                        case,
                    )
                    .await,
                    "InstanceId",
                )
            }
            Launch::RunInstances => xml_elements(
                &ec2_form(
                    &router,
                    "RunInstances",
                    &[
                        ("ImageId", image_id.as_str()),
                        ("InstanceType", INSTANCE_TYPE),
                        ("SubnetId", subnet.as_str()),
                        ("MinCount", wanted.as_str()),
                        ("MaxCount", wanted.as_str()),
                        ("UserData", user_data.as_str()),
                    ],
                    case,
                )
                .await,
                "instanceId",
            ),
        };
        let launched: BTreeSet<String> = launched.into_iter().collect();
        assert_eq!(
            launched.len(),
            row.hosts,
            "case {case:?}: expected the launch to bring up {} machine(s), got {launched:?}",
            row.hosts
        );

        // THE RULE, on the FIRST read after the launch: every machine the launch created is
        // already this cluster's capacity, whichever call created it and whether or not Amazon
        // EC2 has finished bringing it up — the agent comes up with the guest, so there is no
        // step of Amazon ECS's own left to wait for. No stopwatch is involved either way.
        let listed = active_capacity(&router, &cluster, case).await;
        assert_eq!(
            listed.len(),
            row.hosts,
            "case {case:?}: the launch created {launched:?}, so the first read of {cluster} must \
             report all {} of them as capacity, got {listed:?}",
            row.hosts
        );

        // And what the cluster reports of them is what the agent registered: each host carries
        // the machine it runs on, and the capacity provider whose group launched that machine.
        let hosts = described_capacity(&router, &cluster, &listed, case).await;
        assert_eq!(
            hosts
                .iter()
                .map(|host| string(host, "ec2InstanceId", case))
                .collect::<BTreeSet<String>>(),
            launched,
            "case {case:?}: expected the agent-connected registrations of {cluster} to carry the \
             launched machines {launched:?}, got {hosts:?}"
        );
        for host in &hosts {
            // "The capacity provider that's associated with the container instance" — the
            // provider whose group launched the machine, and none for a machine no group did.
            let belongs_to = host.get("capacityProviderName").and_then(Value::as_str);
            let expected = (row.launch != Launch::RunInstances).then_some(provider.as_str());
            assert_eq!(
                belongs_to, expected,
                "case {case:?}: expected the host {} to report {expected:?} as its capacity \
                 provider, got {host}",
                string(host, "ec2InstanceId", case)
            );
        }

        if !row.drives_the_flow {
            continue;
        }

        // The flow the rule exists for, from the capacity above: a service placed THROUGH the
        // provider reaches its desired count on that host, reports it there, scales back to
        // zero, is deleted, and the capacity is taken away again.
        let family = format!("{}app", row.slug);
        let service = format!("{}-service", row.slug);
        let definition = ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "networkMode": "bridge",
                "requiresCompatibilities": ["EC2"],
                "containerDefinitions": [{
                    "name": "app",
                    "image": "public.ecr.aws/docker/library/busybox:stable",
                    "cpu": 64,
                    "memory": 64,
                    "command": ["sh", "-c", "sleep 3600"],
                    "essential": true,
                }],
            }),
            case,
        )
        .await;
        let revision = string(&definition["taskDefinition"], "taskDefinitionArn", case);
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": service,
                "taskDefinition": revision,
                "desiredCount": 1,
                "capacityProviderStrategy": strategy,
            }),
            case,
        )
        .await;
        poll_until(
            case,
            "the service to reach runningCount 1 on the registered capacity",
            || async { json!(running_count(&router, &cluster, &service, case).await) },
            |reported| reported == &json!(1),
        )
        .await;
        let hosted = described_capacity(&router, &cluster, &listed, case).await;
        let on_hosts: i64 = hosted
            .iter()
            .map(|host| host["runningTasksCount"].as_i64().unwrap_or_default())
            .sum();
        assert_eq!(
            on_hosts, 1,
            "case {case:?}: expected the cluster's hosts to carry the service's one running task \
             between them, got {hosted:?}"
        );

        ok(
            &router,
            "UpdateService",
            json!({ "cluster": cluster, "service": service, "desiredCount": 0 }),
            case,
        )
        .await;
        poll_until(
            case,
            "the service to scale back to runningCount 0",
            || async { json!(running_count(&router, &cluster, &service, case).await) },
            |reported| reported == &json!(0),
        )
        .await;
        ok(
            &router,
            "DeleteService",
            json!({ "cluster": cluster, "service": service, "force": true }),
            case,
        )
        .await;

        // And the capacity is the owner's to take back: the group at zero leaves the cluster
        // reporting none.
        auto_scaling(
            &router,
            "SetDesiredCapacity",
            &[
                ("AutoScalingGroupName", group.as_str()),
                ("DesiredCapacity", "0"),
            ],
            case,
        )
        .await;
        poll_until(
            case,
            "the scale-in to leave the cluster with no ACTIVE capacity",
            || async { json!(active_capacity(&router, &cluster, case).await) },
            |reported| reported == &json!([]),
        )
        .await;
        let described = ok(
            &router,
            "DescribeClusters",
            json!({ "clusters": [cluster] }),
            case,
        )
        .await;
        let found = &described["clusters"][0];
        assert_eq!(
            (
                found["registeredContainerInstancesCount"].as_i64(),
                found["runningTasksCount"].as_i64(),
            ),
            (Some(0), Some(0)),
            "case {case:?}: expected {cluster} to report no registered capacity and no running \
             task once the group is empty, got {described}"
        );
        // The tasks that ran on that capacity are gone with it, and nothing was left RUNNING.
        let listed = ok(
            &router,
            "ListTasks",
            json!({ "cluster": cluster, "desiredStatus": RUNNING }),
            case,
        )
        .await;
        assert!(
            list(&listed, "taskArns", case).is_empty(),
            "case {case:?}: expected no task of {cluster} to want to run once its capacity is \
             gone, got {listed}"
        );
    }
}
