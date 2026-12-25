// SPDX-License-Identifier: CC0-1.0

//! Scaling a load-balanced Amazon ECS service UP into a placement that cannot reach the
//! registry its image is held in stops the task the scheduler launches and registers NOTHING
//! in the target group the service binds.
//!
//! RULE: a container runs an image, and the image is fetched from its registry before the
//! container starts, so a task whose placement has no path to that registry never runs: it is
//! reported `STOPPED` with the `TaskStopCode` member for a task that failed before its
//! containers started (`Task$stopCode`, "the stop code indicating why a task was stopped") and
//! a `Task$stoppedReason` ("The reason that the task was stopped") carrying the container
//! runtime's `CannotPullContainerError` for the reference it could not resolve, with no
//! `Task$startedAt` and no `exitCode` on any of its containers. The registrations Amazon ECS
//! owns in a target group are the ones its RUNNING tasks need — `LoadBalancer$targetGroupArn`
//! is the group "associated with a service", and a task of an `awsvpc` service is a target at
//! the private address of the interface it was allocated — so a task that never ran is a target
//! of nothing, and `DescribeTargetHealth` reports the group empty however long a client polls
//! it. Whether the placement reaches the registry is Amazon VPC's answer, off the route table in
//! force on the placement's subnet: a default route to an internet gateway carries the traffic
//! of a task that was given a public address (`AwsVpcConfiguration$assignPublicIp`), a public
//! NAT gateway carries it for a task without one ("with a public NAT gateway, internet-bound
//! traffic from a private subnet can be routed to the NAT gateway ... with a private NAT
//! gateway, internet-bound traffic ... can't be routed to the gateway", `CreateNatGateway`), and
//! a subnet with no route off the VPC reaches no public registry at all. The verdict belongs to
//! the LAUNCH and not to the call that asked for it: a service places the count its caller asked
//! for whether that count arrived with the create or with an `UpdateService` ("you can add to or
//! subtract from the number of instantiations of a task definition in a service by specifying
//! the cluster that the service is running in and a new desiredCount parameter").
//!
//! The rows differ along what the rule generalises over: where the placement's default route
//! goes (nowhere, an internet gateway, a public NAT gateway, a private one), whether the task
//! asked for a public address, how many subnets the placement names, the registry the image
//! reference resolves to (one the reference names, and Docker Hub for a reference that names
//! none) and how many tasks the scale-up asks for. The recorded configuration — one task in a
//! subnet with no route off the VPC — is a single row.
//!
//! The path itself is tabled over a single launch by [`crate::image_pull_placement`], whose
//! estate this suite places into rather than building a second copy of it; what this suite adds
//! is the SERVICE half: the scale-up that schedules the task, and the target group that must
//! stay empty because of it. Three stores have to agree for that, so all three are mounted on
//! ONE engine the way the production router mounts them: Amazon EC2 owns the subnets, route
//! tables and gateways the path is read off, this service owns the service, the scale-up and the
//! task it launches, and Elastic Load Balancing v2 owns the registration it reports. Every fact
//! is created through the owning service's own API and every value asserted is read back through
//! `DescribeTasks`, `DescribeServices` and `DescribeTargetHealth` — the three reads a client
//! diagnosing "did my task fail to start, or is it still coming up?" has.
//!
//! Every wait is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{
    elb_ok, emulator, paired_security_groups, registrations,
};
use crate::ecs_wire::{count, create_cluster, list, ok, poll_until_within, string};
// The ONE fixture of this binary for the image fetch: the estate built through Amazon EC2's own
// API is shared with [`crate::image_pull_placement`] rather than copied, as
// [`crate::routed_control_task_outlasts_the_blocked_legs_verdict`] shares it.
use crate::image_pull_placement::{network, Network, POLL_BUDGET, RUNNING, STOPPED};
use crate::load_balancer_target_groups::first_text;

/// The cluster every row's service runs in.
const CLUSTER: &str = "noegress";

/// The container every row's revision runs, and the port it publishes — the port every binding
/// names, so the registration the scheduler makes is on it.
const CONTAINER: &str = "app";
const CONTAINER_PORT: i64 = 80;

/// An image reference NAMING a public registry, and the registry it resolves to: that registry
/// is no AWS service and publishes no VPC endpoint, so it is reachable only over the internet.
const NAMED_IMAGE: &str = "public.ecr.aws/docker/library/nginx:1.30";
const NAMED_REGISTRY: &str = "public.ecr.aws";

/// An image reference naming NO registry at all, which a container runtime resolves against
/// Docker Hub — the other form of a public reference, and what makes the rule one about the
/// registry a reference RESOLVES to rather than about its text.
const HUB_IMAGE: &str = "nginx:1.29";
const HUB_REGISTRY: &str = "registry-1.docker.io";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all — the member
/// `smithy_query(query="shape", shape="com.amazonaws.ecs#TaskStopCode")` lists beside
/// `EssentialContainerExited`, `InfrastructureHealth`, `ServiceSchedulerInitiated`,
/// `SpotInterruption`, `TerminationNotice` and `UserInitiated`.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// `AwsVpcConfiguration$assignPublicIp`, "whether the task's elastic network interface receives
/// a public IP address".
const ASSIGN_PUBLIC_IP_ENABLED: &str = "ENABLED";
const ASSIGN_PUBLIC_IP_DISABLED: &str = "DISABLED";

/// How long a poll keeps looking: the budget the shared image-fetch fixture states for a launch
/// it decides ([`POLL_BUDGET`] — the start of an `awsvpc` task, the attempt a launch failure
/// waits out where nothing answers the fetch, and the release of the interface such a task was
/// allocated), and beside it the registration a task that DID come up owes. Generous, so a
/// loaded machine cannot fail a row the emulator would satisfy: the deadline is only here so a
/// failure is a failure rather than a hang.
const SETTLE_BUDGET: Duration = POLL_BUDGET.saturating_add(Duration::from_secs(30));

/// Where one row places its service, as subnets of the shared estate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// One subnet whose route table has no route off the VPC.
    Isolated,
    /// BOTH isolated subnets — "the IDs of the subnets associated with the task or service" is a
    /// list, and the interface is created in one of them.
    IsolatedPair,
    /// A subnet whose table sends the default route to an attached internet gateway.
    RoutedByGateway,
    /// A subnet whose table sends it to a PUBLIC NAT gateway.
    RoutedByPublicNat,
    /// A subnet whose table sends it to a PRIVATE one, which carries no internet-bound traffic.
    RoutedByPrivateNat,
}

/// One row: where the service's tasks are placed, the image they run, how many the scale-up asks
/// for, and whether that placement can fetch the image — so the tasks run and are registered.
struct Row {
    case: &'static str,
    /// What every resource of the row is named after: its revision's family, its service and its
    /// target group.
    label: &'static str,
    /// The listener port that makes the row's target group one the load balancer forwards to.
    listener_port: &'static str,
    placement: Placement,
    assign_public_ip: &'static str,
    /// The image the row's revision runs, and the registry that reference resolves to.
    image: &'static str,
    registry: &'static str,
    /// `UpdateService$desiredCount`: how many tasks the scale-up asks for.
    desired: i64,
    fetchable: bool,
}

const ROWS: [Row; 7] = [
    Row {
        case: "the recorded configuration: an isolated subnet with no route off the VPC",
        label: "isolated",
        listener_port: "8081",
        placement: Placement::Isolated,
        assign_public_ip: ASSIGN_PUBLIC_IP_DISABLED,
        image: NAMED_IMAGE,
        registry: NAMED_REGISTRY,
        desired: 1,
        fetchable: false,
    },
    Row {
        case: "two isolated subnets, where the task asked for a public address anyway",
        label: "isolatedpublicip",
        listener_port: "8082",
        placement: Placement::IsolatedPair,
        assign_public_ip: ASSIGN_PUBLIC_IP_ENABLED,
        image: NAMED_IMAGE,
        registry: NAMED_REGISTRY,
        desired: 1,
        fetchable: false,
    },
    Row {
        case: "an isolated subnet and a reference that names no registry",
        label: "isolatedbareref",
        listener_port: "8083",
        placement: Placement::Isolated,
        assign_public_ip: ASSIGN_PUBLIC_IP_DISABLED,
        image: HUB_IMAGE,
        registry: HUB_REGISTRY,
        desired: 1,
        fetchable: false,
    },
    Row {
        case: "an internet gateway, for a task given no public address",
        label: "igwnopublicip",
        listener_port: "8084",
        placement: Placement::RoutedByGateway,
        assign_public_ip: ASSIGN_PUBLIC_IP_DISABLED,
        image: NAMED_IMAGE,
        registry: NAMED_REGISTRY,
        desired: 1,
        fetchable: false,
    },
    Row {
        case: "an internet gateway and a public address, scaled up to two tasks",
        label: "igwpublicip",
        listener_port: "8085",
        placement: Placement::RoutedByGateway,
        assign_public_ip: ASSIGN_PUBLIC_IP_ENABLED,
        image: NAMED_IMAGE,
        registry: NAMED_REGISTRY,
        desired: 2,
        fetchable: true,
    },
    Row {
        case: "a private NAT gateway, which carries no internet-bound traffic",
        label: "privatenat",
        listener_port: "8086",
        placement: Placement::RoutedByPrivateNat,
        assign_public_ip: ASSIGN_PUBLIC_IP_DISABLED,
        image: NAMED_IMAGE,
        registry: NAMED_REGISTRY,
        desired: 1,
        fetchable: false,
    },
    Row {
        case: "a public NAT gateway, for a task given no public address",
        label: "publicnat",
        listener_port: "8087",
        placement: Placement::RoutedByPublicNat,
        assign_public_ip: ASSIGN_PUBLIC_IP_DISABLED,
        image: HUB_IMAGE,
        registry: HUB_REGISTRY,
        desired: 1,
        fetchable: true,
    },
];

impl Row {
    /// How many registrations the row's group holds once its service has settled.
    fn registration_count(&self) -> usize {
        if self.fetchable {
            usize::try_from(self.desired).unwrap_or_default()
        } else {
            0
        }
    }

    /// The WHOLE `stoppedReason` a task of this row must carry when its image cannot be
    /// fetched: the container runtime's error class, the reference the revision named and the
    /// registry that reference resolves to, in the condition a placement with no path to it
    /// produces, closed by the sentence that classes the stop as the task's NETWORKING.
    /// Spelled out here rather than imported, so a wrong constant in the
    /// implementation cannot make this suite pass.
    fn expected_reason(&self) -> String {
        format!(
            "CannotPullContainerError: failed to resolve ref {}: failed to do request: \
             Get \"https://{}/v2/\": dial tcp {}:443: i/o timeout. Please check your task \
             network configuration.",
            self.image, self.registry, self.registry
        )
    }
}

/// The estate every row places into: the shared image-fetch fixture's network ([`network`] —
/// one VPC with a subnet per route off it and an isolated PAIR whose table has none), plus the
/// two security groups a load-balanced placement needs.
struct Estate {
    network: Network,
    /// The load balancer's own security group, and the tasks', which admits the checked port
    /// from it.
    load_balancer_group: String,
    task_group: String,
}

impl Estate {
    /// The subnets one row's placement names.
    fn subnets_of(&self, placement: Placement) -> Vec<String> {
        match placement {
            Placement::Isolated => vec![self.network.isolated.clone()],
            Placement::IsolatedPair => vec![
                self.network.isolated.clone(),
                self.network.isolated_second.clone(),
            ],
            Placement::RoutedByGateway => vec![self.network.routed_by_gateway.clone()],
            Placement::RoutedByPublicNat => vec![self.network.routed_by_nat.clone()],
            Placement::RoutedByPrivateNat => vec![self.network.routed_by_private_nat.clone()],
        }
    }
}

/// The shared network, with the pair of security groups this suite's load balancer and its
/// tasks hold.
async fn estate(router: &MultiServiceRouter) -> Estate {
    let network = network(router).await;
    let (load_balancer_group, task_group) =
        paired_security_groups(router, &network.vpc, "noegress", "the estate").await;
    Estate {
        network,
        load_balancer_group,
        task_group,
    }
}

/// The INTERNAL load balancer every row's group hangs off, spanning the two isolated subnets —
/// the shape a client fronting a private service builds.
async fn internal_load_balancer(router: &MultiServiceRouter, estate: &Estate) -> String {
    let case = "the load balancer";
    first_text(
        &elb_ok(
            router,
            "CreateLoadBalancer",
            &[
                ("Name", "noegress"),
                ("Scheme", "internal"),
                ("Subnets.member.1", &estate.network.isolated),
                ("Subnets.member.2", &estate.network.isolated_second),
                ("SecurityGroups.member.1", &estate.load_balancer_group),
            ],
            case,
        )
        .await,
        "LoadBalancerArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the load balancer must be created"))
}

/// One row's `ip` target group, with a listener of the shared load balancer forwarding to it —
/// a group nothing forwards to is a group no service may bind.
async fn target_group(
    router: &MultiServiceRouter,
    row: &Row,
    load_balancer: &str,
    vpc: &str,
) -> String {
    let created = elb_ok(
        router,
        "CreateTargetGroup",
        &[
            ("Name", row.label),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("TargetType", "ip"),
            ("VpcId", vpc),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", "/"),
        ],
        row.case,
    )
    .await;
    let group = first_text(&created, "TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {created}", row.case));
    elb_ok(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer),
            ("Protocol", "HTTP"),
            ("Port", row.listener_port),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &group),
        ],
        row.case,
    )
    .await;
    group
}

/// Register one row's revision: a Fargate-compatible `awsvpc` revision whose one container
/// publishes [`CONTAINER_PORT`] and runs the row's image.
async fn register_revision(router: &MultiServiceRouter, row: &Row) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.label,
            "networkMode": "awsvpc",
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": row.image,
                "essential": true,
                "portMappings": [{ "containerPort": CONTAINER_PORT }],
            }],
        }),
        row.case,
    )
    .await;
}

/// Create one row's service wanting NO tasks, bound to `group` — so nothing is placed until the
/// scale-up asks for it, which is the shape the recorded scenario starts from.
async fn create_service(
    router: &MultiServiceRouter,
    row: &Row,
    group: &str,
    estate: &Estate,
) -> Value {
    ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": row.label,
            "taskDefinition": row.label,
            "desiredCount": 0,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": estate.subnets_of(row.placement),
                    "securityGroups": [estate.task_group],
                    "assignPublicIp": row.assign_public_ip,
                }
            },
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": CONTAINER_PORT,
            }],
        }),
        row.case,
    )
    .await
}

/// One row's service, as `DescribeServices` reports it now.
async fn described_service(router: &MultiServiceRouter, row: &Row) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [row.label] }),
        row.case,
    )
    .await;
    list(&body, "services", row.case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {:?}: the service must read back", row.case))
}

/// Every task of one row's service whose desired status is `desired_status`, as `DescribeTasks`
/// reports them — `{"tasks": []}` while the service holds none.
async fn tasks_of(router: &MultiServiceRouter, row: &Row, desired_status: &str) -> Value {
    let listed = ok(
        router,
        "ListTasks",
        json!({
            "cluster": CLUSTER,
            "serviceName": row.label,
            "desiredStatus": desired_status,
        }),
        row.case,
    )
    .await;
    let arns = list(&listed, "taskArns", row.case);
    if arns.is_empty() {
        return json!({ "tasks": [] });
    }
    ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        row.case,
    )
    .await
}

/// The private IPv4 address of the interface one `awsvpc` task was allocated, which is the
/// address an `ip` target group holds it at: `Attachment$details` of an elastic network
/// interface "includes the network interface ID, the MAC address, the subnet ID, and the private
/// IPv4 address".
fn interface_address(task: &Value, case: &str) -> String {
    list(task, "attachments", case)
        .iter()
        .flat_map(|attachment| list(attachment, "details", case))
        .find(|detail| detail["name"] == json!("privateIPv4Address"))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: a running awsvpc task reports its address: {task}"))
}

#[tokio::test]
async fn scaling_a_service_whose_placement_cannot_reach_the_registry_registers_no_target() {
    let router = emulator();
    create_cluster(&router, CLUSTER, "the cluster").await;
    let estate = estate(&router).await;
    let load_balancer = internal_load_balancer(&router, &estate).await;

    let mut groups: Vec<String> = Vec::new();
    for row in &ROWS {
        register_revision(&router, row).await;
        let group = target_group(&router, row, &load_balancer, &estate.network.vpc).await;
        let created = create_service(&router, row, &group, &estate).await;
        assert_eq!(
            count(&created["service"], "desiredCount", row.case),
            0,
            "case {:?}: the created service wants no tasks yet, got {created}",
            row.case
        );
        let reported = registrations(&router, &group, row.case).await;
        assert!(
            reported.is_empty(),
            "case {:?}: a service with no tasks registers nothing, got {reported:?}",
            row.case
        );
        groups.push(group);
    }

    // The one call the scenario is about: every row's service is scaled UP, so the clock-owed
    // placements of all of them fall due together rather than one row's budget after another's.
    for row in &ROWS {
        let updated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": row.label,
                "desiredCount": row.desired,
            }),
            row.case,
        )
        .await;
        assert_eq!(
            count(&updated["service"], "desiredCount", row.case),
            row.desired,
            "case {:?}: the scaled service must want {} task(s), got {updated}",
            row.case,
            row.desired
        );
    }

    for (group, row) in groups.iter().zip(&ROWS) {
        let case = row.case;
        let wanted = row.registration_count();
        if row.fetchable {
            // The image can be fetched from this placement, so the tasks RUN and each is a
            // target of the bound group at its own interface's address. BOTH sides are settled
            // before anything is compared — the registrations the group holds and the tasks this
            // service reports running — so a registration observable one read before its task is
            // reported running is waited through rather than read as a violation.
            let settled = poll_until_within(
                case,
                &format!("{wanted} running task(s) and {wanted} registration(s) in the group"),
                SETTLE_BUDGET,
                || async {
                    let held: Vec<Value> = registrations(&router, group, case)
                        .await
                        .into_iter()
                        .map(|(id, port, _)| json!([id, port]))
                        .collect();
                    let running: Vec<Value> = list(&tasks_of(&router, row, RUNNING).await, "tasks", case)
                        .into_iter()
                        .filter(|task| task["lastStatus"] == json!(RUNNING))
                        .collect();
                    json!({ "targets": held, "tasks": running })
                },
                |settled| {
                    settled["targets"].as_array().is_some_and(|held| held.len() == wanted)
                        && settled["tasks"].as_array().is_some_and(|tasks| tasks.len() == wanted)
                },
            )
            .await;
            let mut addresses: BTreeSet<String> = BTreeSet::new();
            for task in list(&settled, "tasks", case) {
                assert!(
                    task["stopCode"].is_null(),
                    "case {case:?}: a task that started carries no stop code, got {task}"
                );
                addresses.insert(interface_address(&task, case));
            }
            let held = list(&settled, "targets", case);
            assert_eq!(
                held.iter()
                    .filter_map(|target| target[0].as_str().map(str::to_string))
                    .collect::<BTreeSet<String>>(),
                addresses,
                "case {case:?}: expected the group to hold exactly the tasks' own addresses, got \
                 {held:?}"
            );
            for target in &held {
                assert_eq!(
                    target[1], json!(CONTAINER_PORT.to_string()),
                    "case {case:?}: expected the registration on the bound port {CONTAINER_PORT}, \
                     got {target}"
                );
            }
            continue;
        }

        // The image cannot be fetched from this placement, so the task the scale-up scheduled is
        // STOPPED before it ever ran — and the group holds nothing at any instant on the way
        // there, which is the half a client cannot otherwise tell from "still coming up".
        let described = poll_until_within(
            case,
            "the task the scale-up placed to be stopped for a failed image fetch",
            SETTLE_BUDGET,
            || async {
                let reported = registrations(&router, group, case).await;
                assert!(
                    reported.is_empty(),
                    "case {case:?}: no target may be registered for a task that never ran, got \
                     {reported:?}"
                );
                tasks_of(&router, row, STOPPED).await
            },
            |body| {
                body["tasks"]
                    .as_array()
                    // A task Amazon ECS marks for the stop a failed launch earns is on its way
                    // out like any other stopping task, so the one waited for is the task that
                    // has ARRIVED at `STOPPED`.
                    .is_some_and(|tasks| tasks.iter().any(|task| task["lastStatus"] == json!(STOPPED)))
            },
        )
        .await;
        let task = list(&described, "tasks", case)
            .into_iter()
            .find(|task| task["lastStatus"] == json!(STOPPED))
            .unwrap_or_else(|| panic!("case {case:?}: the stopped task was just read"));
        assert_eq!(
            string(&task, "stopCode", case),
            TASK_FAILED_TO_START,
            "case {case:?}: a task whose image could not be fetched never started, got {task}"
        );
        let expected = row.expected_reason();
        assert_eq!(
            string(&task, "stoppedReason", case),
            expected,
            "case {case:?}: expected the stopped reason {expected:?}, got {task}"
        );
        // The fetch was ATTEMPTED — `Task$pullStartedAt` is "the Unix timestamp for the time when
        // the container image pull began" — and nothing ran: the task has no `startedAt`, no
        // container of it reports an exit code, and the service counts no running task.
        assert!(
            !task["pullStartedAt"].is_null(),
            "case {case:?}: the stopped task reports when its image pull began, got {task}"
        );
        assert!(
            task["startedAt"].is_null(),
            "case {case:?}: a task that never ran has no startedAt, got {task}"
        );
        let containers = list(&task, "containers", case);
        assert!(
            !containers.is_empty(),
            "case {case:?}: the stopped task reports its containers, got {task}"
        );
        for container in &containers {
            assert!(
                container["exitCode"].is_null(),
                "case {case:?}: a container that never started reports no exit code, got \
                 {container}"
            );
        }
        let service = described_service(&router, row).await;
        assert_eq!(
            (
                count(&service, "desiredCount", case),
                count(&service, "runningCount", case)
            ),
            (row.desired, 0),
            "case {case:?}: expected the scaled-up service to want {} task(s) and run none, got \
             {service}",
            row.desired
        );
        let reported = registrations(&router, group, case).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected the bound group to hold no registration, got {reported:?}"
        );
    }
}
