// SPDX-License-Identifier: CC0-1.0

//! HOW MANY elastic network interfaces Amazon VPC holds for an `awsvpc` task.
//!
//! RULE: **an `awsvpc` task is allocated ONE elastic network interface per attachment, whatever
//! drove its launch and however many passes ran, and that interface is deleted when the task
//! stops — so Amazon EC2 holds exactly the interfaces the tasks' own attachments report while
//! they run and none at all once they are gone, and the subnet and security groups the launch
//! named are then free of them.**
//!
//! The grounds. "If the network mode is `awsvpc`, the task is allocated an elastic network
//! interface" (`RegisterTaskDefinition$networkMode`) — one, for the one attachment the task
//! carries — and `Attachment$details` "for elastic network interfaces ... includes the network
//! interface ID", so the id the attachment reports is the interface Amazon VPC holds for that
//! task and there is nothing else of it to hold. Amazon EC2's own rule decides what that
//! costs a client: `DeleteSecurityGroup` — "if you attempt to delete a security group that is
//! associated with an instance or network interface ... the operation fails with
//! `DependencyViolation`" — so an interface no task of the account names keeps the subnet and
//! the groups it was created with undeletable for good, and a client that waits for its tasks'
//! interfaces to go before taking its network down waits for ever.
//!
//! The rows differ along what the rule generalises over: HOW MANY attachments are given an
//! interface at once and by how many calls — one task, two tasks placed by two calls that
//! overlap (two allocation passes over the same store), and three tasks placed by one call —
//! each over its OWN network, so one row's interfaces cannot be read as another's.
//!
//! Driven through the real operations: the network is built with Amazon EC2's own API, the
//! tasks are placed through Amazon ECS's, and what is asserted is what Amazon EC2's own
//! `DescribeNetworkInterfaces` answers beside what `DescribeTasks` reports. Every wait is a
//! poll for the CONDITION with a generous deadline, never a sleep.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{ec2, ec2_element, list, ok, string, xml_elements, SIGNED_REGION};

/// The image every task of this suite runs and the container its revision declares.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";
const CONTAINER: &str = "app";

/// `Task$lastStatus` of a settled task.
const STOPPED: &str = "STOPPED";

/// The `Attachment$details` key an elastic-network-interface attachment reports its interface
/// under, as the member's own documentation lists it.
const NETWORK_INTERFACE_ID_DETAIL: &str = "networkInterfaceId";

/// How long a clock-owed move is waited for, and how often it is looked for again. Generous on
/// purpose: a row asserts that the move HAPPENS, not how fast this host runs.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
const LOOK: std::time::Duration = std::time::Duration::from_millis(50);

/// One row: the case, the network it runs in, and how its tasks are placed.
struct Row {
    case: &'static str,
    /// The CIDR blocks the row's own VPC and subnet take, so no two rows share a network.
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    /// The names its resources take.
    group_name: &'static str,
    cluster: &'static str,
    /// How many `RunTask` calls place the row's tasks, and how many tasks each asks for: two
    /// calls run AT ONCE, so two allocation passes read the same store.
    calls: usize,
    count_per_call: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "one task placed by one call",
        vpc_cidr: "10.71.0.0/16",
        subnet_cidr: "10.71.1.0/24",
        group_name: "eni-count-one",
        cluster: "enicountone",
        calls: 1,
        count_per_call: 1,
    },
    Row {
        case: "two tasks placed by two calls that overlap",
        vpc_cidr: "10.72.0.0/16",
        subnet_cidr: "10.72.1.0/24",
        group_name: "eni-count-overlapping",
        cluster: "enicountoverlapping",
        calls: 2,
        count_per_call: 1,
    },
    Row {
        case: "three tasks placed by one call",
        vpc_cidr: "10.73.0.0/16",
        subnet_cidr: "10.73.1.0/24",
        group_name: "eni-count-three",
        cluster: "enicountthree",
        calls: 1,
        count_per_call: 3,
    },
];

/// A router carrying Amazon ECS and Amazon EC2 over ONE shared engine, mounted the way the
/// production router mounts them, with the engine handed back so the store's own allocation
/// seam can be asked about the attachments the calls produced.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// The network one row's tasks run in.
struct Network {
    subnet: String,
    group: String,
}

/// Build that network through Amazon EC2's own API, so every id asserted against is one Amazon
/// EC2 minted: a VPC with one subnet that has a route off it (a task fetches its image before
/// it starts) and the security group the launch names.
async fn seed_network(router: &MultiServiceRouter, row: &Row) -> Network {
    let case = row.case;
    let vpc = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", row.vpc_cidr)], case).await,
        "vpcId",
        case,
    );
    let subnet = ec2_element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", row.subnet_cidr),
                ("AvailabilityZone", &format!("{SIGNED_REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let gateway = ec2_element(
        &ec2(router, "CreateInternetGateway", &[], case).await,
        "internetGatewayId",
        case,
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
        case,
    )
    .await;
    let table = ec2_element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())], case).await,
        "routeTableId",
        case,
    );
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", table.as_str()),
            // The destination every address outside the VPC falls under, percent-encoded as
            // the form body carries it.
            ("DestinationCidrBlock", "0.0.0.0%2F0"),
            ("GatewayId", gateway.as_str()),
        ],
        case,
    )
    .await;
    ec2(
        router,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.as_str()),
            ("SubnetId", subnet.as_str()),
        ],
        case,
    )
    .await;
    let group = ec2_element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", row.group_name),
                ("GroupDescription", "the group the tasks run in"),
                ("VpcId", vpc.as_str()),
            ],
            case,
        )
        .await,
        "groupId",
        case,
    );
    Network { subnet, group }
}

/// Place `count` tasks of `family` into `cluster` on that network, and answer their ARNs.
async fn run_task(
    router: &MultiServiceRouter,
    cluster: &str,
    network: &Network,
    count: i64,
    case: &str,
) -> Vec<String> {
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": cluster,
            "count": count,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnet],
                    "securityGroups": [network.group],
                    "assignPublicIp": "ENABLED",
                },
            },
        }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected RunTask to place every task, got {placed}"
    );
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len() as i64,
        count,
        "case {case:?}: expected {count} placed task(s), got {placed}"
    );
    tasks
        .iter()
        .map(|task| string(task, "taskArn", case))
        .collect()
}

/// Every interface Amazon EC2 holds that is governed by `group`, as that service reports its
/// own inventory.
async fn interfaces_in_group(
    router: &MultiServiceRouter,
    group: &str,
    case: &str,
) -> BTreeSet<String> {
    let described = ec2(
        router,
        "DescribeNetworkInterfaces",
        &[("Filter.1.Name", "group-id"), ("Filter.1.Value.1", group)],
        case,
    )
    .await;
    xml_elements(&described, "networkInterfaceId")
        .into_iter()
        .collect()
}

/// What `DescribeTasks` reports for `task_arns`.
async fn described(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arns: &[String],
    case: &str,
) -> Vec<Value> {
    let answered = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": task_arns }),
        case,
    )
    .await;
    list(&answered, "tasks", case)
}

/// The interface id each task's elastic-network-interface attachment reports, and the
/// attachment's own id beside it — empty for an attachment that reports none yet.
fn reported_interfaces(tasks: &[Value]) -> Vec<(String, String)> {
    tasks
        .iter()
        .filter_map(|task| {
            let attachment = task["attachments"].as_array()?.first()?;
            let id = attachment["id"].as_str()?.to_string();
            let interface = attachment["details"]
                .as_array()?
                .iter()
                .find(|detail| detail["name"].as_str() == Some(NETWORK_INTERFACE_ID_DETAIL))
                .and_then(|detail| detail["value"].as_str())?
                .to_string();
            Some((id, interface))
        })
        .collect()
}

/// Poll `read` until `holds` answers true, answering the last reading; the deadline is only the
/// backstop that turns something nothing will satisfy into a readable failure.
async fn until<Reading, Read, Fut, Holds>(read: Read, holds: Holds) -> Reading
where
    Read: Fn() -> Fut,
    Fut: std::future::Future<Output = Reading>,
    Holds: Fn(&Reading) -> bool,
{
    let deadline = std::time::Instant::now() + DEADLINE;
    loop {
        let reading = read().await;
        if holds(&reading) || std::time::Instant::now() >= deadline {
            return reading;
        }
        ::tokio::time::sleep(LOOK).await;
    }
}

/// RULE: however many attachments are given an interface at once, Amazon EC2 holds exactly the
/// interfaces the tasks' attachments report — never one more — and none once the tasks have
/// stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_awsvpc_attachment_is_given_exactly_one_interface() {
    let (router, engine) = emulator();
    for row in ROWS {
        let case = row.case;
        let network = seed_network(&router, row).await;
        ok(
            &router,
            "CreateCluster",
            json!({ "clusterName": row.cluster }),
            case,
        )
        .await;
        ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": row.cluster,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": IMAGE,
                    "essential": true,
                    "command": ["sh", "-c", "echo placed"],
                }],
            }),
            case,
        )
        .await;

        // The row's tasks, placed by as many calls as it names — the calls of a row that names
        // two run AT ONCE, so both allocation passes read the same unallocated attachments.
        let placed: Vec<String> = if row.calls == 2 {
            let (first, second) = ::tokio::join!(
                run_task(&router, row.cluster, &network, row.count_per_call, case),
                run_task(&router, row.cluster, &network, row.count_per_call, case),
            );
            first.into_iter().chain(second).collect()
        } else {
            run_task(&router, row.cluster, &network, row.count_per_call, case).await
        };
        let expected = placed.len();

        // Every attachment reports its own interface ...
        let tasks = until(
            || described(&router, row.cluster, &placed, case),
            |tasks| reported_interfaces(tasks).len() == expected,
        )
        .await;
        let reported = reported_interfaces(&tasks);
        assert_eq!(
            reported.len(),
            expected,
            "case {case:?}: expected every placed task to report its interface, got {reported:?} \
             for {tasks:?}"
        );

        // ... and Amazon EC2 holds exactly those, one per attachment and nothing besides.
        let named: BTreeSet<String> = reported
            .iter()
            .map(|(_, interface)| interface.clone())
            .collect();
        let held = interfaces_in_group(&router, &network.group, case).await;
        assert_eq!(
            held, named,
            "case {case:?}: expected Amazon EC2 to hold exactly the interfaces the {expected} \
             attachment(s) report, got {held:?} against {named:?}"
        );

        // An interface created for an attachment that already holds one stands for nothing, so
        // the store hands it back to be deleted rather than recording a second one over it.
        let state = service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::service_state(
            &*engine,
        )
        .expect("the shared engine carries the Amazon ECS store");
        let (attachment_id, interface_id) = reported[0].clone();
        let second = service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::AllocatedInterface {
            network_interface_id: "eni-0000000000000dup0".to_string(),
            mac_address: "02:00:00:00:0d:00".to_string(),
            private_dns_name: String::new(),
            private_ipv4_address: "10.0.0.250".to_string(),
        };
        let handed_back = state
            .lock()
            .record_allocated_interface(&placed[0], &attachment_id, second);
        assert_eq!(
            handed_back.as_deref(),
            Some("eni-0000000000000dup0"),
            "case {case:?}: expected the second interface of one attachment to be handed back \
             for deletion, got {handed_back:?}"
        );
        let still = reported_interfaces(&described(&router, row.cluster, &placed, case).await);
        assert_eq!(
            still.first().map(|(_, interface)| interface.as_str()),
            Some(interface_id.as_str()),
            "case {case:?}: expected the attachment to keep the interface it was given, got \
             {still:?}"
        );

        // Once every task is gone, Amazon EC2 holds no interface of theirs at all.
        for task_arn in &placed {
            ok(
                &router,
                "StopTask",
                json!({
                    "cluster": row.cluster,
                    "task": task_arn,
                    "reason": "the suite takes its own tasks down",
                }),
                case,
            )
            .await;
        }
        let settled = until(
            || described(&router, row.cluster, &placed, case),
            |tasks| {
                tasks
                    .iter()
                    .all(|task| task["lastStatus"].as_str() == Some(STOPPED))
            },
        )
        .await;
        assert!(
            settled
                .iter()
                .all(|task| task["lastStatus"].as_str() == Some(STOPPED)),
            "case {case:?}: expected every task to reach {STOPPED}, got {settled:?}"
        );
        let left = until(
            || interfaces_in_group(&router, &network.group, case),
            |left| left.is_empty(),
        )
        .await;
        assert!(
            left.is_empty(),
            "case {case:?}: expected Amazon EC2 to hold no interface for the stopped tasks, got \
             {left:?}"
        );
    }
}
