// SPDX-License-Identifier: CC0-1.0

//! A load-balanced Amazon ECS service scaled up SETTLES — on a stopped task where its placement
//! cannot fetch the image, on a running, registered one where it can — and the estate it was
//! built in then TEARS DOWN, every delete either performed or refused with the modelled error
//! that names what still holds the resource. Both halves are what makes a client's flow
//! terminate instead of polling for an answer that never comes.
//!
//! RULE: every move these services owe is owed to the CLOCK, so a caller that keeps looking
//! reaches a terminal reading of each one — a task whose image cannot be fetched arrives at
//! `STOPPED` with the `Task$stopCode` for a launch that failed before its containers started and
//! the container runtime's pull error as its `Task$stoppedReason`, a task that can be launched
//! arrives at `RUNNING` and is registered in the group its service binds — and every resource
//! of the estate is deletable once what held it has been released, a delete something still
//! holds being REFUSED with that service's own modelled error rather than left pending:
//!
//! * a cluster that still holds an `ACTIVE` service earns `ClusterContainsServicesException`
//!   ("You can't delete a cluster that contains services. First, update the service to reduce
//!   its desired task count to 0, and then delete the service"), and is deletable once the
//!   service it held has been deleted;
//! * a service that still wants tasks earns `InvalidParameterException` unless the delete sets
//!   `DeleteService$force` ("If true, allows you to delete a service even if it wasn't scaled
//!   down to zero tasks"), and either road leaves the service `DRAINING` — "the service status
//!   moves from ACTIVE to DRAINING ... After all tasks have transitioned to either STOPPING or
//!   STOPPED status, the service status moves from DRAINING to INACTIVE" — with the targets it
//!   had registered draining rather than serving;
//! * a target group a listener still forwards to earns `ResourceInUseException` ("you can
//!   delete a target group if it is not referenced by any actions"), and the registrations
//!   draining through a load balancer that is gone leave the group with it, because a drain is
//!   the load balancer letting in-flight connections finish;
//! * a subnet or a security group a network interface still holds a place in earns
//!   `DependencyViolation` — "if you attempt to delete a security group that is associated with
//!   an instance or network interface ... the operation fails with DependencyViolation", "you
//!   must terminate all running instances in the subnet before you can delete the subnet" — and
//!   so does a group another group's rules name, a gateway still attached to its VPC, and a VPC
//!   that still holds any of them; each goes through once the resource that held it is released,
//!   a load balancer giving its own interfaces back when it is deleted and a task giving its own
//!   back when it stops.
//!
//! The rows differ along what the rule generalises over: whether the placement can fetch the
//! image at all (so whether anything was ever registered and whether a public address was ever
//! mapped), how many tasks the scale-up asked for, which road the service is deleted by (scaled
//! to zero first, or `force`), and whether the estate has a gateway to detach. The recorded
//! configuration — one task in subnets with no route off the VPC, deleted while it still wanted
//! that task — is a single row.
//!
//! The scale-up's own verdict is tabled across placements and images by
//! [`crate::scaling_a_service_into_subnets_without_egress`], whose wording of the stopped reason
//! this suite therefore does not restate: what this one adds is that the WHOLE flow a client runs
//! — build, scale, observe, tear down — reaches an end, which is the half a hanging estate costs.
//! The three stores it spans are mounted on ONE engine the way the production router mounts them:
//! Amazon EC2 owns the VPC, its subnets, its gateway and the interfaces placed in it, this
//! service owns the cluster, the service and its tasks, and Elastic Load Balancing v2 owns the
//! load balancer, its listener and the registrations in its group.
//!
//! Every wait is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::awsvpc_task_interface_release::ec2_answered;
use crate::default_network_alb_service::{
    elb_ok, emulator, gatewayed_vpc, paired_security_groups, registrations,
};
use crate::ecs_wire::{
    answered, count, create_cluster, ec2, ec2_element, ec2_form, list, ok, poll_until_within,
    refused, string, xml_element, xml_elements, SIGNED_REGION,
};
use crate::image_pull_placement::{POLL_BUDGET, RUNNING, STOPPED};
use crate::load_balancer_target_groups::{elb_call, first_text};

/// The container every row's revision runs, and the port it publishes — the port the binding
/// names, so a registration the scheduler makes is on it.
const CONTAINER: &str = "app";
const CONTAINER_PORT: i64 = 80;

/// The image every row's revision runs: a reference naming a PUBLIC registry, which is no AWS
/// service and publishes no VPC endpoint, so it is reachable only over the internet.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:1.30";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all — the value
/// `smithy_query(query="shape", shape="com.amazonaws.ecs#TaskStopCode")` lists beside
/// `EssentialContainerExited`, `InfrastructureHealth`, `ServiceSchedulerInitiated`,
/// `SpotInterruption`, `TerminationNotice` and `UserInitiated`.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class a container runtime reports a failed image fetch under — the fixed part of the
/// `stoppedReason` such a stop carries, whose whole sentence
/// [`crate::scaling_a_service_into_subnets_without_egress`] pins.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `ServiceStatus` while a deleted service is draining its tasks away, and once it has.
const DRAINING: &str = "DRAINING";
const INACTIVE: &str = "INACTIVE";

/// `TargetHealth$State` of a target the load balancer "is draining connections to" — where a
/// registration the scheduler gives up goes while a load balancer still routes to its group.
const TARGET_DRAINING: &str = "draining";

/// The error code Amazon EC2 refuses a delete with while something still holds the resource.
const DEPENDENCY_VIOLATION: &str = "DependencyViolation";

/// The `awsQueryError` code of Elastic Load Balancing v2's `ResourceInUseException`
/// (`smithy_query(query="operation", operation="DeleteTargetGroup")`).
const RESOURCE_IN_USE: &str = "ResourceInUse";

/// How long one wait keeps looking: the budget the shared image-fetch fixture states for a
/// launch it decides ([`POLL_BUDGET`] — the start of an `awsvpc` task, the attempt a launch
/// failure waits out where nothing answers the fetch, and the release of the interface such a
/// task was allocated), plus the drain of a service and the release of the load balancer's own
/// interfaces. Generous, so a loaded machine cannot fail a row the emulator would satisfy: the
/// deadline is only here so a failure is a failure rather than a hang.
const SETTLE_BUDGET: Duration = POLL_BUDGET.saturating_add(Duration::from_secs(30));

/// One row: the estate it builds, the placement its service's tasks are given, how many the
/// scale-up asks for, whether that placement can fetch the image, and the road the service is
/// deleted by.
struct Row {
    case: &'static str,
    /// What every resource of the row is named after: its VPC's groups, its load balancer, its
    /// target group, its cluster, its revision's family and its service.
    label: &'static str,
    vpc_cidr: &'static str,
    subnet_cidrs: [&'static str; 2],
    /// Whether the estate's subnets have a default route to an attached internet gateway, which
    /// is the only path off the VPC any row builds.
    routed: bool,
    /// `AwsVpcConfiguration$assignPublicIp`, "whether the task's elastic network interface
    /// receives a public IP address".
    assign_public_ip: &'static str,
    /// `UpdateService$desiredCount`: how many tasks the scale-up asks for.
    desired: i64,
    /// Whether the image can be fetched from that placement, so the tasks run and register.
    fetchable: bool,
    /// Whether the service is deleted with `force` while it still wants its tasks, rather than
    /// being scaled back to zero first.
    force_delete: bool,
}

const ROWS: [Row; 3] = [
    Row {
        case: "the recorded estate: subnets with no route off the VPC, deleted with force",
        label: "noroute",
        vpc_cidr: "10.40.0.0/16",
        subnet_cidrs: ["10.40.1.0/24", "10.40.2.0/24"],
        routed: false,
        assign_public_ip: "DISABLED",
        desired: 1,
        fetchable: false,
        force_delete: true,
    },
    Row {
        case: "a gatewayed estate whose one task runs, scaled back to zero before the delete",
        label: "gatewayed",
        vpc_cidr: "10.41.0.0/16",
        subnet_cidrs: ["10.41.1.0/24", "10.41.2.0/24"],
        routed: true,
        assign_public_ip: "ENABLED",
        desired: 1,
        fetchable: true,
        force_delete: false,
    },
    Row {
        case: "the same estate scaled to two running tasks, deleted with force",
        label: "gatewayedpair",
        vpc_cidr: "10.42.0.0/16",
        subnet_cidrs: ["10.42.1.0/24", "10.42.2.0/24"],
        routed: true,
        assign_public_ip: "ENABLED",
        desired: 2,
        fetchable: true,
        force_delete: true,
    },
];

/// The estate one row built, as the ids its own teardown has to take apart.
struct Estate {
    vpc: String,
    subnets: Vec<String>,
    /// The load balancer's own security group, and the tasks', whose rule names it.
    load_balancer_group: String,
    task_group: String,
    /// The internet gateway attached to the VPC, for a row whose placement has a route off it.
    gateway: Option<String>,
    load_balancer: String,
    target_group: String,
}

/// A VPC over `vpc_cidr` with one subnet per block of `subnet_cidrs`, each in its own zone, and
/// NO gateway and no route off it — [`gatewayed_vpc`] minus exactly the two calls that give a
/// placement its path to a public registry, which is the difference a row turns on.
async fn unrouted_vpc(
    router: &MultiServiceRouter,
    case: &str,
    vpc_cidr: &str,
    subnet_cidrs: [&str; 2],
) -> (String, Vec<String>) {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", vpc_cidr)], case).await,
        "vpcId",
        case,
    );
    let mut subnets = Vec::new();
    for (index, cidr) in subnet_cidrs.into_iter().enumerate() {
        let zone = format!("{SIGNED_REGION}{}", ["a", "b"][index]);
        subnets.push(ec2_element(
            &ec2_form(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", &zone),
                ],
                case,
            )
            .await,
            "subnetId",
            case,
        ));
    }
    (vpc, subnets)
}

/// The internet gateway Amazon EC2 reports attached to `vpc` — read back rather than kept,
/// because the attachment is what a teardown has to clear.
async fn attached_gateway(router: &MultiServiceRouter, vpc: &str, case: &str) -> String {
    ec2_element(
        &ec2(
            router,
            "DescribeInternetGateways",
            &[
                ("Filter.1.Name", "attachment.vpc-id"),
                ("Filter.1.Value.1", vpc),
            ],
            case,
        )
        .await,
        "internetGatewayId",
        case,
    )
}

/// One row's whole estate, every resource created through the owning service's own API: the
/// network, the two security groups, the load balancer with a listener forwarding to an `ip`
/// target group, the cluster, the revision, and the service bound to that group wanting NO tasks
/// yet — so nothing is placed until the scale-up asks for it.
async fn estate(router: &MultiServiceRouter, row: &Row) -> Estate {
    let case = row.case;
    let (vpc, subnets) = if row.routed {
        gatewayed_vpc(router, case, row.vpc_cidr, row.subnet_cidrs).await
    } else {
        unrouted_vpc(router, case, row.vpc_cidr, row.subnet_cidrs).await
    };
    let (load_balancer_group, task_group) =
        paired_security_groups(router, &vpc, row.label, case).await;
    let gateway = if row.routed {
        Some(attached_gateway(router, &vpc, case).await)
    } else {
        None
    };
    // A load balancer with no path off the VPC is an INTERNAL one, which is the shape a client
    // fronting a private service builds; a gatewayed estate fronts it the other way.
    let scheme = if row.routed {
        "internet-facing"
    } else {
        "internal"
    };
    let created = elb_ok(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", row.label),
            ("Scheme", scheme),
            ("Subnets.member.1", &subnets[0]),
            ("Subnets.member.2", &subnets[1]),
            ("SecurityGroups.member.1", &load_balancer_group),
        ],
        case,
    )
    .await;
    let load_balancer = first_text(&created, "LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {created}"));
    let group_body = elb_ok(
        router,
        "CreateTargetGroup",
        &[
            ("Name", row.label),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("TargetType", "ip"),
            ("VpcId", &vpc),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", "/"),
        ],
        case,
    )
    .await;
    let target_group = first_text(&group_body, "TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {group_body}"));
    elb_ok(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", &load_balancer),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &target_group),
        ],
        case,
    )
    .await;
    create_cluster(router, row.label, case).await;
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
                "image": IMAGE,
                "essential": true,
                "portMappings": [{ "containerPort": CONTAINER_PORT }],
            }],
        }),
        case,
    )
    .await;
    ok(
        router,
        "CreateService",
        json!({
            "cluster": row.label,
            "serviceName": row.label,
            "taskDefinition": row.label,
            "desiredCount": 0,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": subnets,
                    "securityGroups": [task_group],
                    "assignPublicIp": row.assign_public_ip,
                }
            },
            "loadBalancers": [{
                "targetGroupArn": target_group,
                "containerName": CONTAINER,
                "containerPort": CONTAINER_PORT,
            }],
        }),
        case,
    )
    .await;
    Estate {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
        gateway,
        load_balancer,
        target_group,
    }
}

/// One row's service, as `DescribeServices` reports it now.
async fn described_service(router: &MultiServiceRouter, row: &Row) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": row.label, "services": [row.label] }),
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
            "cluster": row.label,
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
        json!({ "cluster": row.label, "tasks": arns }),
        row.case,
    )
    .await
}

/// Every network interface Amazon VPC holds in `vpc`, as its ids — what a subnet or a group of
/// that VPC is held open by.
async fn interfaces_in(router: &MultiServiceRouter, vpc: &str, case: &str) -> Vec<String> {
    let described = ec2(
        router,
        "DescribeNetworkInterfaces",
        &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", vpc)],
        case,
    )
    .await;
    xml_elements(&described, "networkInterfaceId")
}

/// One Amazon EC2 call that must be REFUSED with `code`, as the body it answered.
async fn ec2_refused(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
    code: &str,
    case: &str,
    what: &str,
) -> String {
    let (status, body) = ec2_answered(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {action} to be refused while {what}, got {status} with {body}"
    );
    assert_eq!(
        xml_element(&body, "Code").as_deref(),
        Some(code),
        "case {case:?}: expected a {code} from {action} while {what}, got {body}"
    );
    body
}

/// One Amazon EC2 delete that must go through, reporting that it performed it.
async fn ec2_deleted(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
    case: &str,
) {
    let body = ec2(router, action, params, case).await;
    assert_eq!(
        xml_element(&body, "return").as_deref(),
        Some("true"),
        "case {case:?}: expected {action} to report it performed the delete, got {body}"
    );
}

/// RULE: a scaled-up load-balanced service settles on a terminal reading of every task it placed,
/// and the estate it was built in then comes apart — each delete performed once what held the
/// resource has been released, and refused with the modelled error naming that hold until then.
#[tokio::test]
async fn a_scaled_load_balanced_estate_settles_and_then_tears_down() {
    let router = emulator();
    for row in &ROWS {
        let case = row.case;
        let estate = estate(&router, row).await;
        let group = estate.target_group.as_str();
        let reported = registrations(&router, group, case).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a service with no tasks registers nothing, got {reported:?}"
        );

        // The scale-up, which is where the verdict belongs: "you can add to or subtract from the
        // number of instantiations of a task definition in a service by specifying the cluster
        // that the service is running in and a new desiredCount parameter".
        ok(
            &router,
            "UpdateService",
            json!({
                "cluster": row.label,
                "service": row.label,
                "desiredCount": row.desired,
            }),
            case,
        )
        .await;

        let wanted = usize::try_from(row.desired).unwrap_or_default();
        if row.fetchable {
            // The image can be fetched from this placement, so every task RUNS and is a target of
            // the bound group. BOTH sides are settled before anything is compared, so a
            // registration observable one read before its task is reported running is waited
            // through rather than read as a violation.
            let settled = poll_until_within(
                case,
                &format!("{wanted} running task(s) and {wanted} registration(s)"),
                SETTLE_BUDGET,
                || async {
                    let held: Vec<Value> = registrations(&router, group, case)
                        .await
                        .into_iter()
                        .map(|(id, port, state)| json!([id, port, state]))
                        .collect();
                    let running: Vec<Value> =
                        list(&tasks_of(&router, row, RUNNING).await, "tasks", case)
                            .into_iter()
                            .filter(|task| task["lastStatus"] == json!(RUNNING))
                            .collect();
                    json!({ "targets": held, "tasks": running })
                },
                |settled| {
                    settled["targets"]
                        .as_array()
                        .is_some_and(|held| held.len() == wanted)
                        && settled["tasks"]
                            .as_array()
                            .is_some_and(|tasks| tasks.len() == wanted)
                },
            )
            .await;
            for target in list(&settled, "targets", case) {
                assert_ne!(
                    target[2],
                    json!(TARGET_DRAINING),
                    "case {case:?}: a target of a running task is not draining, got {target}"
                );
            }
        } else {
            // The image cannot be fetched from this placement, so the task the scale-up
            // scheduled is STOPPED before it ever ran, and the group holds nothing at any instant
            // on the way there — which is the half a client cannot otherwise tell from "still
            // coming up".
            let described = poll_until_within(
                case,
                "the task the scale-up placed to be stopped for a failed image fetch",
                SETTLE_BUDGET,
                || async {
                    let reported = registrations(&router, group, case).await;
                    assert!(
                        reported.is_empty(),
                        "case {case:?}: no target may be registered for a task that never ran, \
                         got {reported:?}"
                    );
                    tasks_of(&router, row, STOPPED).await
                },
                |body| {
                    body["tasks"].as_array().is_some_and(|tasks| {
                        tasks.iter().any(|task| task["lastStatus"] == json!(STOPPED))
                    })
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
            let reason = string(&task, "stoppedReason", case);
            assert!(
                reason.starts_with(&format!("{CANNOT_PULL}: ")) && reason.contains(IMAGE),
                "case {case:?}: expected the runtime's {CANNOT_PULL} for {IMAGE}, got {reason:?}"
            );
        }

        // ---- the teardown a client runs once it has its answer ----

        // The cluster is held open by the service in it, whatever that service's tasks did.
        refused(
            &router,
            "DeleteCluster",
            json!({ "cluster": row.label }),
            "ClusterContainsServicesException",
            case,
        )
        .await;

        // A public address mapped in the VPC — the one a running task was given, and the load
        // balancer's own — reaches the internet THROUGH the gateway, so it holds the attachment.
        if let Some(gateway) = estate.gateway.as_deref() {
            ec2_refused(
                &router,
                "DetachInternetGateway",
                &[("InternetGatewayId", gateway), ("VpcId", &estate.vpc)],
                DEPENDENCY_VIOLATION,
                case,
                "the estate still maps a public address",
            )
            .await;
        }

        if !row.force_delete {
            // "You can delete a service if you have no running tasks in it and the desired task
            // count is zero": a service still wanting tasks is refused without `force`.
            refused(
                &router,
                "DeleteService",
                json!({ "cluster": row.label, "service": row.label }),
                "InvalidParameterException",
                case,
            )
            .await;
            ok(
                &router,
                "UpdateService",
                json!({
                    "cluster": row.label,
                    "service": row.label,
                    "desiredCount": 0,
                }),
                case,
            )
            .await;
        }
        let deleted = ok(
            &router,
            "DeleteService",
            json!({
                "cluster": row.label,
                "service": row.label,
                "force": row.force_delete,
            }),
            case,
        )
        .await;
        assert_eq!(
            string(&deleted["service"], "status", case),
            DRAINING,
            "case {case:?}: expected the delete to leave the service draining, got {deleted}"
        );

        // The clock finishes the drain: once every task is stopping or stopped the service is
        // INACTIVE, it runs nothing, and nothing it had registered is serving traffic any more.
        let drained = poll_until_within(
            case,
            "the deleted service to finish draining with nothing of it serving",
            SETTLE_BUDGET,
            || async {
                let held: Vec<Value> = registrations(&router, group, case)
                    .await
                    .into_iter()
                    .map(|(id, _, state)| json!([id, state]))
                    .collect();
                let service = described_service(&router, row).await;
                json!({
                    "status": service["status"],
                    "runningCount": service["runningCount"],
                    "targets": held,
                })
            },
            |reading| {
                reading["status"] == json!(INACTIVE)
                    && reading["runningCount"] == json!(0)
                    && reading["targets"].as_array().is_some_and(|held| {
                        held.iter()
                            .all(|target| target[1] == json!(TARGET_DRAINING))
                    })
            },
        )
        .await;
        assert_eq!(
            drained["status"],
            json!(INACTIVE),
            "case {case:?}: expected the drained service to be reported inactive, got {drained}"
        );
        assert_eq!(
            count(&drained, "runningCount", case),
            0,
            "case {case:?}: expected the drained service to run no task, got {drained}"
        );

        // A cluster the caller has emptied is one the caller can delete — looked for again
        // because the scheduler of a service that never ran its tasks may be placing another one
        // at the instant the delete arrives, which the stop it is given settles.
        let cluster_deleted = poll_until_within(
            case,
            "the emptied cluster to be deletable",
            SETTLE_BUDGET,
            || async {
                let (status, body) =
                    answered(&router, "DeleteCluster", json!({ "cluster": row.label })).await;
                json!({ "status": status, "body": body })
            },
            |answer| answer["status"] == json!(200),
        )
        .await;
        assert_eq!(
            cluster_deleted["body"]["cluster"]["status"],
            json!(INACTIVE),
            "case {case:?}: expected the deleted cluster to be reported inactive, got \
             {cluster_deleted}"
        );

        // The group is held by the listener that forwards to it, and the load balancer's own
        // interfaces hold the subnets they were placed in and the group they were given.
        let (status, body) =
            elb_call(&router, "DeleteTargetGroup", &[("TargetGroupArn", group)]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the forwarded-to group's delete to be refused, got {status} \
             with {body}"
        );
        assert_eq!(
            first_text(&body, "Code").as_deref(),
            Some(RESOURCE_IN_USE),
            "case {case:?}: expected a {RESOURCE_IN_USE} for the forwarded-to group, got {body}"
        );
        ec2_refused(
            &router,
            "DeleteSubnet",
            &[("SubnetId", &estate.subnets[0])],
            DEPENDENCY_VIOLATION,
            case,
            "the load balancer still holds an interface in it",
        )
        .await;
        ec2_refused(
            &router,
            "DeleteSecurityGroup",
            &[("GroupId", &estate.load_balancer_group)],
            DEPENDENCY_VIOLATION,
            case,
            "the load balancer's interfaces still hold it",
        )
        .await;

        elb_ok(
            &router,
            "DeleteLoadBalancer",
            &[("LoadBalancerArn", &estate.load_balancer)],
            case,
        )
        .await;
        // What was draining through a load balancer that is gone has no connection left to
        // finish, so the group empties — and with no listener forwarding to it, it is deletable.
        let left = poll_until_within(
            case,
            "the group to hold no registration once its load balancer is gone",
            SETTLE_BUDGET,
            || async {
                let held: Vec<Value> = registrations(&router, group, case)
                    .await
                    .into_iter()
                    .map(|(id, _, state)| json!([id, state]))
                    .collect();
                json!({ "targets": held })
            },
            |reading| {
                reading["targets"]
                    .as_array()
                    .is_some_and(|held| held.is_empty())
            },
        )
        .await;
        assert_eq!(
            left["targets"],
            json!([]),
            "case {case:?}: expected the group to be empty, got {left}"
        );
        elb_ok(
            &router,
            "DeleteTargetGroup",
            &[("TargetGroupArn", group)],
            case,
        )
        .await;

        // Amazon VPC holds no interface of the estate any more: the load balancer gave its own
        // back when it was deleted, and each task gave its own back when it stopped.
        let interfaces = poll_until_within(
            case,
            "every interface of the estate to be released",
            SETTLE_BUDGET,
            || async { json!({ "interfaces": interfaces_in(&router, &estate.vpc, case).await }) },
            |reading| {
                reading["interfaces"]
                    .as_array()
                    .is_some_and(|held| held.is_empty())
            },
        )
        .await;
        assert_eq!(
            interfaces["interfaces"],
            json!([]),
            "case {case:?}: expected the estate to hold no interface, got {interfaces}"
        );

        // The tasks' group names the load balancer's in its own rule, so it is a dependency of it
        // exactly as an interface was: the group another group references goes second.
        ec2_refused(
            &router,
            "DeleteSecurityGroup",
            &[("GroupId", &estate.load_balancer_group)],
            DEPENDENCY_VIOLATION,
            case,
            "another group of the VPC still references it",
        )
        .await;
        ec2_deleted(
            &router,
            "DeleteSecurityGroup",
            &[("GroupId", &estate.task_group)],
            case,
        )
        .await;
        ec2_deleted(
            &router,
            "DeleteSecurityGroup",
            &[("GroupId", &estate.load_balancer_group)],
            case,
        )
        .await;
        for subnet in &estate.subnets {
            ec2_deleted(&router, "DeleteSubnet", &[("SubnetId", subnet)], case).await;
        }
        if let Some(gateway) = estate.gateway.as_deref() {
            // Nothing maps a public address any more, so the attachment is clear — and the
            // gateway can only be deleted once it is.
            ec2_refused(
                &router,
                "DeleteInternetGateway",
                &[("InternetGatewayId", gateway)],
                DEPENDENCY_VIOLATION,
                case,
                "it is still attached to the VPC",
            )
            .await;
            ec2_deleted(
                &router,
                "DetachInternetGateway",
                &[("InternetGatewayId", gateway), ("VpcId", &estate.vpc)],
                case,
            )
            .await;
            ec2_deleted(
                &router,
                "DeleteInternetGateway",
                &[("InternetGatewayId", gateway)],
                case,
            )
            .await;
        }
        ec2_deleted(&router, "DeleteVpc", &[("VpcId", &estate.vpc)], case).await;
        // And the estate is gone: the VPC the whole flow was built in resolves to nothing.
        let (status, body) =
            ec2_answered(&router, "DescribeVpcs", &[("VpcId.1", &estate.vpc)]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the deleted VPC to resolve to nothing, got {status} with \
             {body}"
        );
    }
}
