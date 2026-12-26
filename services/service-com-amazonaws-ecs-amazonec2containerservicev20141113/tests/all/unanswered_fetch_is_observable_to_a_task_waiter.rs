// SPDX-License-Identifier: CC0-1.0

//! What a client that reads a task back THE WAY AWS TELLS IT TO observes of a launch whose
//! image fetch nothing answers — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`], with Amazon EC2 mounted beside this service so the network every
//! placement names and the interface each task is allocated are that service's own records.
//!
//! RULE: a task whose placement has no path to the registry its image is held in is STILL
//! COMING UP for the whole fetch attempt — "If the network mode is `awsvpc`, the task is
//! allocated an elastic network interface" (`RegisterTaskDefinition$networkMode`), that
//! interface is attached before the task runs and is torn down with the task, so while the
//! attempt is being waited out the task reports it `ATTACHED` (one of the values
//! `Attachment$status` lists) with the `networkInterfaceId` Amazon EC2 still resolves. The
//! attempt therefore has to OUTLAST the cadence a client reads a task back at — the
//! `tasks-running`/`tasks-stopped` waiters the AWS CLI and the SDKs ship for this service poll
//! `DescribeTasks` every six seconds (`state::TASK_READ_INTERVAL`) — twice over
//! (`state::OBSERVABLE_TASK_READS`): once for a read to LAND on the interface in place, and
//! once more so the call that resolves that interface still answers when it is made. A shorter
//! attempt puts the whole attached phase of such a launch between two consecutive reads of that
//! client, which then reads the released attachment of a task that has already stopped and
//! holds an interface id that resolves to nothing.
//!
//! The rows differ along what the rule generalises over: the way the placement's path to the
//! registry is closed (a subnet with no route off its VPC, a subnet routed to an internet
//! gateway by a task that was given no public address to use it with, a subnet routed to a
//! private NAT gateway, which "can't" carry internet-bound traffic), and the
//! `AwsVpcConfiguration$assignPublicIp` the launch states. The last test is the shape a client
//! comparing TWO such tasks takes: it reads one to its interface, then the other, and resolves
//! both interfaces only then — so the second task's interface has to outlive the reads the
//! first one took.
//!
//! Every wait here is a POLL at that documented cadence, and the deadline around it is
//! generous: nothing asserts on how long anything took, only on what a client reading at that
//! cadence is able to see.

use std::time::{Duration, Instant};

use serde_json::Value;
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    FAILED_IMAGE_FETCH_TIMEOUT, TASK_READ_INTERVAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ec2, ec2_element, emulator_with_ec2, string};
use crate::image_pull_placement::{
    assert_failed_to_start, describe, network, register, run_in, settled, Network, CLUSTER, STOPPED,
};

/// The image every revision below runs: a reference into a PUBLIC container registry, which is
/// no AWS service and so is reached only over the internet — which is what none of the
/// placements here has.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// `Attachment$type` of the interface an `awsvpc` task is allocated — "the type of the
/// attachment, such as `ElasticNetworkInterface`".
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// `Attachment$status` of an attachment whose resource is in place, out of the member's own
/// list ("`PRECREATED`, `CREATED`, `ATTACHING`, `ATTACHED`, `DETACHING`, `DETACHED`,
/// `DELETED`, and `FAILED`").
const ATTACHED: &str = "ATTACHED";

/// The `Attachment$details` key the interface's own id is reported under — the join key a
/// client resolves in Amazon EC2.
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";

/// How long a wait at the documented cadence keeps reading before it gives up. Generous: the
/// fetch attempt it reads inside of is `FAILED_IMAGE_FETCH_TIMEOUT` long and the wait ends the
/// instant its condition holds, so the deadline only turns a failure into a failure rather than
/// a hang.
const WAIT_BUDGET: Duration = FAILED_IMAGE_FETCH_TIMEOUT
    .saturating_mul(4)
    .saturating_add(Duration::from_secs(60));

/// One row: the placement whose path to the registry is closed, and how.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The family the row registers and places.
    family: &'static str,
    /// Which subnet of the estate the row places into.
    subnet: fn(&Network) -> String,
    /// The `assignPublicIp` the launch states.
    assign_public_ip: &'static str,
}

const ROWS: [Row; 3] = [
    Row {
        case: "a subnet routed to an internet gateway, placed with no public address",
        family: "unansweredgateway",
        subnet: |network| network.routed_by_gateway.clone(),
        assign_public_ip: "DISABLED",
    },
    Row {
        case: "a subnet with no route off its VPC, placed with a public address",
        family: "unansweredisolated",
        subnet: |network| network.isolated.clone(),
        assign_public_ip: "ENABLED",
    },
    Row {
        case: "a subnet routed to a private NAT gateway",
        family: "unansweredprivatenat",
        subnet: |network| network.routed_by_private_nat.clone(),
        assign_public_ip: "DISABLED",
    },
];

/// RULE: a client reading such a task back at the cadence AWS's own waiters keep SEES the
/// interface in place, resolves it in Amazon EC2, and only then reads the stop the failed fetch
/// earned.
#[tokio::test]
async fn a_waiter_reading_at_the_documented_cadence_sees_the_interface_of_an_unanswered_fetch() {
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, "unanswered").await;
    let network = network(&router).await;

    for row in ROWS {
        let case = row.case;
        register(&router, row.family, IMAGE, case).await;
        let subnet = (row.subnet)(&network);
        let task = run_in(
            &router,
            row.family,
            std::slice::from_ref(&subnet),
            row.assign_public_ip,
            case,
        )
        .await;

        let interface = awaited_interface(&router, case, &task).await;
        assert_resolves_in_the_subnet(&router, case, &interface, &subnet).await;

        // The fetch really was the one nothing answered: what the row is about is the window
        // such a launch is observable for, so the launch has to be one that FAILED.
        let stopped = settled(&router, &task, case).await;
        assert_failed_to_start(&stopped, IMAGE, case);
    }
}

/// RULE, over the shape a client comparing two such tasks takes: it waits out one task's
/// interface before it even looks at the other's, and resolves both only then — so neither
/// task's interface is gone by the time it is read.
#[tokio::test]
async fn two_such_tasks_are_read_one_after_the_other_and_both_interfaces_still_resolve() {
    let case = "two launches read one after the other";
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router).await;
    register(&router, "unansweredtwins", IMAGE, case).await;

    // Both placed before either is read, which is what makes the second one's window the one
    // the first one's reads were taken out of.
    let mut placed: Vec<(String, String)> = Vec::new();
    for (subnet, assign_public_ip) in [
        (network.routed_by_gateway.clone(), "DISABLED"),
        (network.isolated.clone(), "ENABLED"),
    ] {
        let task = run_in(
            &router,
            "unansweredtwins",
            std::slice::from_ref(&subnet),
            assign_public_ip,
            case,
        )
        .await;
        placed.push((task, subnet));
    }

    let mut interfaces: Vec<(String, String)> = Vec::new();
    for (task, subnet) in &placed {
        let interface = awaited_interface(&router, case, task).await;
        interfaces.push((interface, subnet.clone()));
    }
    for (interface, subnet) in &interfaces {
        assert_resolves_in_the_subnet(&router, case, interface, subnet).await;
    }
    assert_ne!(
        interfaces[0].0, interfaces[1].0,
        "case {case:?}: expected each task its own interface, got {interfaces:?}"
    );
}

/// The id of the interface `task_arn` holds, read back the way a client waiting on a task reads
/// it: `DescribeTasks` every [`TASK_READ_INTERVAL`] until the attachment reports the interface
/// in place.
///
/// A read that finds the task already `STOPPED` is the failure this is about: the attached
/// phase of the launch fell between two of these reads, so the client never had an interface to
/// resolve.
async fn awaited_interface(router: &MultiServiceRouter, case: &str, task_arn: &str) -> String {
    let deadline = Instant::now() + WAIT_BUDGET;
    loop {
        let task = describe(router, task_arn, case).await;
        let attachment = interface_attachment(&task, case);
        let status = attachment["status"].as_str().unwrap_or_default();
        if status == ATTACHED {
            return detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
                panic!("case {case:?}: an attached interface reports its id, got {attachment}")
            });
        }
        assert_ne!(
            string(&task, "lastStatus", case),
            STOPPED,
            "case {case:?}: a client reading {task_arn} back every {TASK_READ_INTERVAL:?} found \
             it {STOPPED} without ever having seen its interface {ATTACHED}: {attachment}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the interface of {task_arn} to reach {ATTACHED}, last \
             {attachment}"
        );
        tokio::time::sleep(TASK_READ_INTERVAL).await;
    }
}

/// The one `ElasticNetworkInterface` attachment a task reports, or `Value::Null` while it
/// carries none.
fn interface_attachment(task: &Value, case: &str) -> Value {
    task["attachments"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: an awsvpc task carries attachments, got {task}"))
        .iter()
        .find(|attachment| attachment["type"].as_str() == Some(ELASTIC_NETWORK_INTERFACE))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The value of the `Attachment$details` entry called `name`, where the attachment reports one.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    attachment["details"]
        .as_array()?
        .iter()
        .find(|detail| detail["name"].as_str() == Some(name))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
}

/// Assert that Amazon EC2 still holds `interface_id`, in the subnet the placement named: the id
/// a task's attachment reports is a join key, and it resolves only while the task holds it.
async fn assert_resolves_in_the_subnet(
    router: &MultiServiceRouter,
    case: &str,
    interface_id: &str,
    subnet_id: &str,
) {
    let reported = ec2(
        router,
        "DescribeNetworkInterfaces",
        &[("NetworkInterfaceId.1", interface_id)],
        case,
    )
    .await;
    assert_eq!(
        ec2_element(&reported, "networkInterfaceId", case),
        interface_id,
        "case {case:?}: expected Amazon EC2 to resolve {interface_id}, got {reported}"
    );
    assert_eq!(
        ec2_element(&reported, "subnetId", case),
        subnet_id,
        "case {case:?}: expected {interface_id} to sit in the subnet the placement named, got \
         {reported}"
    );
}
