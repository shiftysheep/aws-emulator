// SPDX-License-Identifier: CC0-1.0

//! WHAT HOLDS the capacity a cluster was given, driven end to end over the shared wire harness
//! in [`crate::ecs_wire`] with Amazon EC2 and Amazon EC2 Auto Scaling mounted beside this
//! service on one engine — so every host is an instance launched through EC2's OWN API, every
//! group and provider is created through its own API, and every value asserted is read back
//! through `DescribeClusters`, `DescribeTasks` and `DescribeContainerInstances`.
//!
//! # The rules under test
//!
//! > **A cluster's capacity provider is held against disassociation only by a workload Amazon
//! > ECS is still SCHEDULING onto it** — a service, or a task set, whose
//! > `capacityProviderStrategy` names it — and never by a task a client placed itself, which
//! > is already on the capacity it runs on. So a `PutClusterCapacityProviders` that omits a
//! > provider only such a task was placed through is served, the provider is dropped and that
//! > task keeps running; one that omits a provider a live service's strategy names is refused
//! > `ResourceInUseException` and leaves the association exactly as it was.
//!
//! `PutClusterCapacityProviders` is where the association lives — "any existing capacity
//! providers that are associated with a cluster that are omitted from a
//! PutClusterCapacityProviders API call will be disassociated with the cluster. You can only
//! disassociate an existing capacity provider from a cluster if it's not being used by any
//! existing tasks" — and the scheduler of a service keeps placing that service's tasks through
//! the provider for as long as the service exists, which is the dependency nothing but a
//! disassociation can break.
//!
//! > **A task runs ON the machine its placement put it on, so a machine that is no longer
//! > running is running none of its tasks**: Amazon ECS stops them and reports the host it
//! > stopped them with, `Host EC2 (instance <id>) stopped.` for a machine that was stopped and
//! > `… terminated.` for one that is gone.
//!
//! `Task$containerInstanceArn` is "the ARN of the container instance that hosts the task" and
//! `ContainerInstance$agentConnected` that "only instances connected to an agent can accept
//! task placement requests"; the `Host EC2*` class of `Task$stoppedReason` is what AWS Batch's
//! own `EvaluateOnExit$onStatusReason` examples match on.
//!
//! # What the rows span
//!
//! The first table differs along WHAT holds the provider — a standalone task through a provider
//! whose managed scaling Amazon ECS runs, a standalone task through one that states no
//! managed-scaling block at all, and a live service whose strategy names it — so the refusal is
//! pinned to the dependency and not to the request's shape. The second differs along WHY the
//! machine is no longer running (a stop and a terminate), which is what the sentence the stop
//! carries names.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, create_cluster, describe_cluster_attachments, ec2_element, ec2_form,
    emulator_with_ec2, list, ok, poll_until, refusal, string, SIGNED_REGION,
};

/// The AMI every launch boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs; which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000002";

/// The instance type every host is launched as.
const INSTANCE_TYPE: &str = "t3.micro";

/// `Task$lastStatus` of a task that is running, and of one that has stopped.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task Amazon ECS stopped because the instance under it is going away
/// (`smithy_query` query="shape" shape="TaskStopCode").
const TERMINATION_NOTICE: &str = "TerminationNotice";

/// The sentence `ResourceInUseException` carries for a provider a workload still depends on —
/// entirely fixed text, as Amazon ECS words it for this error class.
const IN_USE_MESSAGE: &str = "The specified capacity provider is in use and cannot be removed.";

/// The predefined provider the account holds beside the ones it creates, kept associated so
/// every put below has something to keep.
const FARGATE: &str = "FARGATE";

/// The user data a host is launched with: the documented shell line that appends the container
/// agent's `ECS_CLUSTER` assignment to its configuration file, base64 as a launch carries it.
fn launched_into(cluster: &str) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ))
}

/// Create one VPC and one subnet, through Amazon EC2's own API.
async fn network(router: &MultiServiceRouter, cidr: &str, subnet_cidr: &str, case: &str) -> String {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", cidr)], case).await,
        "vpcId",
        case,
    );
    let zone = format!("{SIGNED_REGION}a");
    let created = ec2_form(
        router,
        "CreateSubnet",
        &[
            ("VpcId", vpc.as_str()),
            ("CidrBlock", subnet_cidr),
            ("AvailabilityZone", zone.as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&created, "subnetId", case)
}

/// Launch ONE instance into `subnet`, configured for `cluster`, and answer its instance id.
async fn launch(router: &MultiServiceRouter, subnet: &str, cluster: &str, case: &str) -> String {
    let user_data = launched_into(cluster);
    let launched = ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", INSTANCE_TYPE),
            ("SubnetId", subnet),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&launched, "instanceId", case)
}

/// The ARN the machine `instance_id` is registered under once its agent has registered it into
/// `cluster`: the registration is the agent's own and owed by the clock, so this waits for the
/// CONDITION rather than for a span.
async fn registered_host(
    router: &MultiServiceRouter,
    cluster: &str,
    instance_id: &str,
    case: &str,
) -> String {
    let described = poll_until(
        case,
        "the launched machine to register as a container instance",
        || async {
            let listing = ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": cluster, "status": "ACTIVE" }),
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
                json!({ "cluster": cluster, "containerInstances": arns }),
                case,
            )
            .await
        },
        |body| {
            body["containerInstances"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|host| {
                    host["ec2InstanceId"].as_str() == Some(instance_id)
                        && host["agentConnected"].as_bool() == Some(true)
                })
        },
    )
    .await;
    let host = list(&described, "containerInstances", case)
        .into_iter()
        .find(|host| host["ec2InstanceId"].as_str() == Some(instance_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a registration for {instance_id}, got {described}")
        });
    string(&host, "containerInstanceArn", case)
}

/// Create one Auto Scaling group of the account, over a launch template of its own, holding no
/// instances — the binding a capacity provider over a caller's group is created on.
async fn create_group(router: &MultiServiceRouter, group: &str, case: &str) {
    let template = format!("{group}-lt");
    ec2_form(
        router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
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
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", zone.as_str()),
        ],
        case,
    )
    .await;
}

/// Register one revision whose containers share the host's networking (`bridge`), which is what
/// a placement onto the cluster's own capacity runs.
async fn register_bridge_definition(router: &MultiServiceRouter, family: &str, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{
                "name": "app",
                "image": "public.ecr.aws/docker/library/busybox:1.36",
                "essential": true,
                "cpu": 64,
                "memory": 64,
                "command": ["sh", "-c", "sleep infinity"],
            }],
        }),
        case,
    )
    .await;
}

/// One task of `cluster`, as `DescribeTasks` reports it.
async fn described_task(router: &MultiServiceRouter, cluster: &str, arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {arn} back, got {body}"))
}

/// Place one task through `strategy` and read it until it is `RUNNING`: the start is owed by
/// the clock, so this waits for the status rather than for a span.
async fn running_task(
    router: &MultiServiceRouter,
    cluster: &str,
    family: &str,
    strategy: Value,
    case: &str,
) -> String {
    let run = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": family,
            "count": 1,
            "capacityProviderStrategy": strategy,
        }),
        case,
    )
    .await;
    let arn = string(
        list(&run, "tasks", case)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the run to place a task, got {run}")),
        "taskArn",
        case,
    );
    poll_until(
        case,
        "the placed task to reach RUNNING",
        || described_task(router, cluster, &arn, case),
        |task| task["lastStatus"] == json!(RUNNING),
    )
    .await;
    arn
}

/// The providers `cluster` is associated with, as `DescribeClusters` reports them.
async fn held_providers(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<String> {
    let reported = describe_cluster_attachments(router, cluster, case).await;
    list(&reported, "capacityProviders", case)
        .iter()
        .filter_map(|provider| provider.as_str().map(str::to_string))
        .collect()
}

/// Associate exactly `providers` with `cluster` and wait for the attachments update to land —
/// "cluster attachments must be in UPDATE_COMPLETE or UPDATE_FAILED state before they can be
/// updated", so a row that associates after another row's put waits for the CONDITION.
async fn associate(router: &MultiServiceRouter, cluster: &str, providers: &[&str], case: &str) {
    // ...which is also what a row waits for BEFORE its own association: the put the row before
    // it made leaves the same update in flight. A cluster nothing has associated anything with
    // yet reports no attachments status at all, which is an association settled.
    poll_until(
        case,
        "any attachments update in flight to land before associating",
        || describe_cluster_attachments(router, cluster, case),
        |reported| {
            reported["attachmentsStatus"].is_null()
                || reported["attachmentsStatus"] == json!("UPDATE_COMPLETE")
        },
    )
    .await;
    ok(
        router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": cluster,
            "capacityProviders": providers,
            "defaultCapacityProviderStrategy": [],
        }),
        case,
    )
    .await;
    poll_until(
        case,
        "the capacity-provider attachments update to land",
        || describe_cluster_attachments(router, cluster, case),
        |reported| reported["attachmentsStatus"] == json!("UPDATE_COMPLETE"),
    )
    .await;
}

/// What holds the provider a row drops.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// A task the CLIENT placed through the provider, which is already on its capacity.
    PlacedTask,
    /// A live service whose `capacityProviderStrategy` names the provider, which the scheduler
    /// keeps placing through.
    Service,
}

/// One row of the association table.
struct Row {
    case: &'static str,
    /// The provider the row's workload is placed through and the put then omits.
    provider: &'static str,
    holder: Holder,
    /// The service the row creates, for the row whose holder is one.
    service: &'static str,
}

const ASSOCIATION_ROWS: [Row; 3] = [
    Row {
        case: "a placed task through a provider whose managed scaling Amazon ECS runs",
        provider: "cpheldscaled",
        holder: Holder::PlacedTask,
        service: "",
    },
    Row {
        case: "a placed task through a provider that states no managed-scaling block",
        provider: "cpheldplain",
        holder: Holder::PlacedTask,
        service: "",
    },
    Row {
        case: "a live service whose strategy names the provider",
        provider: "cpheldscaled",
        holder: Holder::Service,
        service: "cpheldservice",
    },
];

#[tokio::test]
async fn a_provider_is_held_by_the_scheduler_that_places_onto_it_and_not_by_a_placed_task() {
    const CLUSTER: &str = "cpheldfleet";
    const FAMILY: &str = "cpheldfamily";
    let setup = "the estate every row runs against";
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, setup).await;

    // One host of the cluster, launched through Amazon EC2's own API, so a placement onto the
    // cluster's own capacity has somewhere to run.
    let subnet = network(&router, "10.94.0.0/16", "10.94.0.0/24", setup).await;
    let instance_id = launch(&router, &subnet, CLUSTER, setup).await;
    registered_host(&router, CLUSTER, &instance_id, setup).await;

    // The two providers of the account the rows place through, over groups of their own.
    create_group(&router, "cpheld-scaled-asg", setup).await;
    create_group(&router, "cpheld-plain-asg", setup).await;
    ok(
        &router,
        "CreateCapacityProvider",
        json!({
            "name": "cpheldscaled",
            "autoScalingGroupProvider": {
                "autoScalingGroupArn": "cpheld-scaled-asg",
                "managedScaling": { "status": "ENABLED" },
            },
        }),
        setup,
    )
    .await;
    ok(
        &router,
        "CreateCapacityProvider",
        json!({
            "name": "cpheldplain",
            "autoScalingGroupProvider": { "autoScalingGroupArn": "cpheld-plain-asg" },
        }),
        setup,
    )
    .await;
    register_bridge_definition(&router, FAMILY, setup).await;

    for row in &ASSOCIATION_ROWS {
        let case = row.case;
        associate(
            &router,
            CLUSTER,
            &["cpheldscaled", "cpheldplain", FARGATE],
            case,
        )
        .await;

        // The workload this row's provider is to be held by, or not held by.
        let placed = match row.holder {
            Holder::PlacedTask => Some(
                running_task(
                    &router,
                    CLUSTER,
                    FAMILY,
                    json!([{ "capacityProvider": row.provider, "weight": 1 }]),
                    case,
                )
                .await,
            ),
            Holder::Service => {
                ok(
                    &router,
                    "CreateService",
                    json!({
                        "cluster": CLUSTER,
                        "serviceName": row.service,
                        "taskDefinition": FAMILY,
                        "desiredCount": 0,
                        "capacityProviderStrategy": [
                            { "capacityProvider": row.provider, "weight": 1 },
                        ],
                    }),
                    case,
                )
                .await;
                None
            }
        };

        // The put that omits the row's provider and keeps the rest.
        let kept: Vec<&str> = ["cpheldscaled", "cpheldplain", FARGATE]
            .into_iter()
            .filter(|provider| *provider != row.provider)
            .collect();
        let request = json!({
            "cluster": CLUSTER,
            "capacityProviders": kept,
            "defaultCapacityProviderStrategy": [],
        });
        match row.holder {
            Holder::PlacedTask => {
                ok(&router, "PutClusterCapacityProviders", request, case).await;
                let held = held_providers(&router, CLUSTER, case).await;
                assert!(
                    !held.iter().any(|provider| provider == row.provider),
                    "case {case:?}: expected {} to be dropped, got {held:?}",
                    row.provider
                );
                // ...and the task the caller placed keeps running on the capacity it is
                // already on.
                let task = described_task(
                    &router,
                    CLUSTER,
                    placed.as_deref().unwrap_or_default(),
                    case,
                )
                .await;
                assert_eq!(
                    task["lastStatus"].as_str(),
                    Some(RUNNING),
                    "case {case:?}: expected the placed task to keep running, got {task}"
                );
            }
            Holder::Service => {
                let (code, message) = refusal(&router, "PutClusterCapacityProviders", request, case).await;
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    ("ResourceInUseException", IN_USE_MESSAGE),
                    "case {case:?}: unexpected refusal, got {code:?} / {message:?}"
                );
                // The refusal takes effect before anything is written, so the association
                // still holds every provider it held.
                let held = held_providers(&router, CLUSTER, case).await;
                assert!(
                    held.iter().any(|provider| provider == row.provider),
                    "case {case:?}: expected the refused put to leave {} associated, got \
                     {held:?}",
                    row.provider
                );
            }
        }
    }
}

/// One row of the departure table: the Amazon EC2 action that takes the machine out of service
/// and the word Amazon ECS's own sentence ends with for it.
struct Departure {
    case: &'static str,
    action: &'static str,
    cluster: &'static str,
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    ending: &'static str,
}

const DEPARTURES: [Departure; 2] = [
    Departure {
        case: "a stopped machine",
        action: "StopInstances",
        cluster: "cpstoppedhost",
        vpc_cidr: "10.95.0.0/16",
        subnet_cidr: "10.95.0.0/24",
        ending: "stopped",
    },
    Departure {
        case: "a terminated machine",
        action: "TerminateInstances",
        cluster: "cpgonehost",
        vpc_cidr: "10.96.0.0/16",
        subnet_cidr: "10.96.0.0/24",
        ending: "terminated",
    },
];

#[tokio::test]
async fn the_tasks_of_a_machine_that_is_no_longer_running_stop_with_it() {
    const FAMILY: &str = "cphostgonefamily";
    let router = emulator_with_ec2();
    register_bridge_definition(&router, FAMILY, "setup").await;

    for row in &DEPARTURES {
        let case = row.case;
        create_cluster(&router, row.cluster, case).await;
        let subnet = network(&router, row.vpc_cidr, row.subnet_cidr, case).await;
        let instance_id = launch(&router, &subnet, row.cluster, case).await;
        let host = registered_host(&router, row.cluster, &instance_id, case).await;

        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": row.cluster,
                "taskDefinition": FAMILY,
                "count": 1,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        let task = string(
            list(&run, "tasks", case).first().unwrap_or_else(|| {
                panic!("case {case:?}: expected the run to place a task, got {run}")
            }),
            "taskArn",
            case,
        );
        let placed = poll_until(
            case,
            "the placed task to reach RUNNING",
            || described_task(&router, row.cluster, &task, case),
            |task| task["lastStatus"] == json!(RUNNING),
        )
        .await;
        assert_eq!(
            placed["containerInstanceArn"].as_str(),
            Some(host.as_str()),
            "case {case:?}: expected the task on the cluster's one host, got {placed}"
        );

        // The machine is taken out of service through Amazon EC2's own API. The stop the task
        // earns is owed by the CLOCK from the instant the host's departure is materialised at,
        // so this waits for the status rather than for a span.
        ec2_form(
            &router,
            row.action,
            &[("InstanceId.1", instance_id.as_str())],
            case,
        )
        .await;
        let stopped = poll_until(
            case,
            "the task of the departed machine to stop",
            || described_task(&router, row.cluster, &task, case),
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        assert_eq!(
            (
                stopped["lastStatus"].as_str(),
                stopped["stopCode"].as_str(),
                stopped["stoppedReason"].as_str(),
            ),
            (
                Some(STOPPED),
                Some(TERMINATION_NOTICE),
                Some(format!("Host EC2 (instance {instance_id}) {}.", row.ending).as_str()),
            ),
            "case {case:?}: expected the task stopped with the host's own sentence, got {stopped}"
        );
    }
}
