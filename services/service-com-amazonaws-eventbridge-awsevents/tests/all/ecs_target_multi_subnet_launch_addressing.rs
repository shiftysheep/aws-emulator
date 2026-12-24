// SPDX-License-Identifier: CC0-1.0

//! The task an Amazon ECS task target launches when the target names SEVERAL subnets: that it
//! comes up at all, and that the interface it runs on is addressed by what the target asked
//! for, whichever of those subnets it was placed in.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe in that cluster, and `AwsVpcConfiguration$subnets` is "the subnets
//! associated with the task or service" — a LIST — so the task of an `awsvpc` revision, which
//! "is allocated an elastic network interface" (`RegisterTaskDefinition$networkMode`), is given
//! one interface in ONE of the subnets the target listed. That task therefore reaches
//! `RUNNING` and reports its one `ElasticNetworkInterface` attachment `ATTACHED` — one of the
//! values `Attachment$status` lists — naming, among its `Attachment$details` ("for elastic
//! network interfaces ... includes the network interface ID, the MAC address, the subnet ID,
//! and the private IPv4 address"), a subnet the target listed and the interface Amazon EC2
//! holds in that same subnet; and `AwsVpcConfiguration$assignPublicIp` is "whether the task's
//! elastic network interface receives a public IP address", so that interface carries a public
//! address exactly when the target asked for one. How MANY subnets the target listed changes
//! none of it.
//!
//! What this suite adds over `tests/all/ecs_target_launched_interface_addressing.rs`, which
//! asserts the same addressing across twin targets, and over
//! `tests/all/ecs_target_public_ip_in_force_at_each_delivery.rs`, which asserts it across
//! rewrites of one target: those name ONE subnet, so neither says what a target listing the
//! several subnets a client spreads its tasks over launches. Every service the launch reaches —
//! Amazon ECS, Amazon EC2 and IAM — is mounted beside EventBridge on ONE engine by
//! [`crate::target_dispatch::emulator`], so every value asserted is read back through the
//! owning service's own API.
//!
//! The rows differ along what the rule generalises over: how many subnets the target lists,
//! which value of `AssignPublicIp` it states, and the member being left out altogether (whose
//! default is `DISABLED`).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::{
    assert_globally_routable, association_public_ip, detail, ec2_interface, eni_attachment,
    given_routed_subnets,
};
use crate::target_dispatch::{
    described, emulator, fargate_parameters, given_cluster, given_revision, given_role, given_rule,
    invocations, publish, tasks_until, xml_text, Emulator, POLL_INTERVAL,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The `Attachment$status` an attachment whose interface is IN PLACE reports.
const ATTACHED: &str = "ATTACHED";

/// `Task$lastStatus` of a task whose containers are running, and of one that is on its way out
/// or never came up — the end of the documented task lifecycle either way, which is where the
/// wait below stops.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The `Attachment$details` keys this suite reads the placement back out of.
const SUBNET_ID: &str = "subnetId";
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";

/// The target id the one target of each row carries, which the assertions name it by.
const TARGET_ID: &str = "the-task";

/// How long the whole launch of a task — its interface created in one of the listed subnets,
/// attached and reported, and the task itself through the documented lifecycle — is given.
/// Generous: what the assertions below depend on is the launch reaching its documented end,
/// never how fast the host runs.
const LAUNCH_BUDGET: Duration = Duration::from_secs(120);

/// One row: the network the target names and the address it asks for.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the row is about.
    case: &'static str,
    /// How many of the VPC's subnets the target's `awsvpcConfiguration` lists.
    subnets: usize,
    /// The `AssignPublicIp` it states, or `None` for the member being left out.
    assign_public_ip: Option<&'static str>,
    /// Whether the interface the launched task runs on then holds a public address.
    expects_public: bool,
}

/// A task launched by a target naming any number of subnets comes up in one of them and holds a
/// public address exactly when the target asked for one.
#[tokio::test]
async fn a_launched_task_comes_up_addressed_as_asked_in_one_of_the_targets_subnets() {
    let rows: [Row; 5] = [
        Row {
            case: "one subnet, the member asking for a public address",
            subnets: 1,
            assign_public_ip: Some("ENABLED"),
            expects_public: true,
        },
        Row {
            case: "two subnets, the member asking for a public address",
            subnets: 2,
            assign_public_ip: Some("ENABLED"),
            expects_public: true,
        },
        Row {
            case: "two subnets, the member asking for none",
            subnets: 2,
            assign_public_ip: Some("DISABLED"),
            expects_public: false,
        },
        Row {
            case: "three subnets, the member asking for a public address",
            subnets: 3,
            assign_public_ip: Some("ENABLED"),
            expects_public: true,
        },
        Row {
            case: "three subnets, the member left out altogether",
            subnets: 3,
            assign_public_ip: None,
            expects_public: false,
        },
    ];

    for row in rows {
        assert_row(row).await;
    }
}

/// Drive ONE row: deliver the event to its target, and read the task it launched back through
/// both services that hold a view of the interface it runs on.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnets = given_routed_subnets(&emulator, case, row.subnets).await;
    assert_eq!(
        subnets.len(),
        row.subnets,
        "case {case:?}: expected the row's network to hold {} task subnets, got {subnets:?}",
        row.subnets
    );
    let cluster = given_cluster(&emulator, case, "eni-subnet-list").await;
    let revision = given_revision(&emulator, case, "ebecs-eni-subnet-list", None).await;
    let role = given_role(
        &emulator,
        "events-run-task",
        SERVICE_PRINCIPAL,
        Some(RUN_TASK_ACTION),
    )
    .await;

    let mut parameters = fargate_parameters(&revision, &subnets[0]);
    let configuration = parameters["NetworkConfiguration"]["awsvpcConfiguration"]
        .as_object_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the awsvpc configuration is an object"));
    configuration.insert("Subnets".to_string(), json!(subnets));
    match row.assign_public_ip {
        Some(value) => {
            configuration.insert("AssignPublicIp".to_string(), json!(value));
        }
        None => {
            configuration.remove("AssignPublicIp");
        }
    }
    given_rule(
        &emulator,
        "to-the-task",
        json!([{
            "Id": TARGET_ID,
            "Arn": cluster,
            "RoleArn": role,
            "EcsParameters": parameters,
        }]),
    )
    .await;

    publish(&emulator).await;

    let arns = tasks_until(&emulator, case, &cluster, 1).await;
    assert_eq!(
        arns.len(),
        1,
        "case {case:?}: expected the one task the delivery ran, got {arns:?} ({:?})",
        invocations(&emulator)
    );

    // The task the delivery launched is an ordinary task of Amazon ECS: it goes through the
    // documented lifecycle and comes up, which is the state its addressing is observed in.
    let launched = settled_task(&emulator, case, &cluster, &arns[0]).await;
    assert_eq!(
        launched["lastStatus"].as_str(),
        Some(RUNNING),
        "case {case:?}: expected the launched task to reach {RUNNING}, got {launched}"
    );

    let attachment = eni_attachment(&launched);
    assert_eq!(
        attachment["status"].as_str(),
        Some(ATTACHED),
        "case {case:?}: expected the launched task's interface attachment to reach {ATTACHED}, \
         got {attachment}"
    );
    // The interface was created in one of the subnets the target listed — any of them is a
    // placement the rule allows, and nothing outside the list is.
    let placed_in = detail(&attachment, SUBNET_ID).unwrap_or_else(|| {
        panic!("case {case:?}: an attachment reports the subnet it sits in, got {attachment}")
    });
    assert!(
        subnets.contains(&placed_in),
        "case {case:?}: expected the task to be placed in one of the subnets the target listed \
         ({subnets:?}), got {placed_in:?}"
    );
    let interface_id = detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
        panic!("case {case:?}: an attached interface reports its id, got {attachment}")
    });

    // And that interface is Amazon VPC's own record: the two views of it agree on where it
    // sits, and on the public address it holds.
    let interface = ec2_interface(&emulator, case, &interface_id).await;
    assert_eq!(
        xml_text(&interface, "subnetId").as_deref(),
        Some(placed_in.as_str()),
        "case {case:?}: expected Amazon EC2 to hold the interface {interface_id} in the subnet \
         the attachment named ({placed_in}), got {interface}"
    );
    match association_public_ip(&interface) {
        Some(published) => {
            assert!(
                row.expects_public,
                "case {case:?}: expected the interface of a task the target asked no public \
                 address for to hold none, got {published}"
            );
            assert_globally_routable(case, TARGET_ID, &published);
        }
        None => assert!(
            !row.expects_public,
            "case {case:?}: expected the interface of a task the target asked a public address \
             for to hold one, got {interface}"
        ),
    }
}

/// What `DescribeTasks` reports for `arn`, read again until the launch has settled: the task
/// `RUNNING` with its interface attachment `ATTACHED`, or the task `STOPPED`, which is where
/// the wait ends with whatever it found so the caller asserts on the launch that was made.
async fn settled_task(emulator: &Emulator, case: &str, cluster: &str, arn: &str) -> Value {
    let deadline = Instant::now() + LAUNCH_BUDGET;
    loop {
        let task = described(emulator, case, cluster, &[arn.to_string()])
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let status = task["lastStatus"].as_str().unwrap_or_default().to_string();
        let attached = eni_attachment(&task)["status"].as_str() == Some(ATTACHED);
        if status == STOPPED || (status == RUNNING && attached) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the launch of {arn} never settled, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
