// SPDX-License-Identifier: CC0-1.0

//! An Amazon ECS task target of a rule LAUNCHES a task, and nothing but
//! `AwsVpcConfiguration$assignPublicIp` decides whether that task's interface is addressed —
//! asserted over targets of ONE rule that are otherwise IDENTICAL, so the member under test is
//! the only thing that differs between them.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe in that cluster ("contains the Amazon ECS task definition and task
//! count to be used, if the event target is an Amazon ECS task", `Target$EcsParameters`), so every
//! such target of a matched rule places a task of its own on the cluster; and
//! `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network interface receives a
//! public IP address", so of the tasks one event launched exactly as many hold a public address as
//! there were targets asking for one, each on its own interface and each address a globally
//! routable one.
//!
//! What this pins that the sibling suites do not: they tell one target's task from another's by a
//! marker carried in the target's `Input`, which is itself a difference between the targets. Here
//! the targets carry NO input and differ in nothing but their `Id` (which `PutTargets` keys them by)
//! and the member under test, so what is asserted is a COUNT over the cluster — how many of the
//! tasks one publication launched are addressed — which no per-target difference can account for.
//! The attachment, the two views of one interface and the rewriting of a stored target between
//! deliveries stay with those suites: [`crate::ecs_target_launched_interface_addressing`] and
//! [`crate::ecs_target_public_ip_in_force_at_each_delivery`].
//!
//! The rows differ along what the rule generalises over: which value each twin states, the order
//! the values sit on the rule in, how many twins the rule carries, whether the twins agree, and the
//! member being left out altogether (whose documented default is `DISABLED`).
//!
//! Every service the launch reaches — Amazon ECS, Amazon EC2 and IAM — is mounted beside
//! EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value asserted is
//! read back through the owning service's own API.

use serde_json::Value;
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::given_routed_network;
use crate::ecs_target_public_ip_in_force_at_each_delivery::{
    assert_globally_routable, attached_interface, public_ip_of,
};
use crate::target_dispatch::{
    ecs_task_target, emulator, given_cluster, given_revision, given_role, given_rule, invocations,
    publish, tasks_until,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The estate every row stands up, and the name IAM holds its one role under.
const CLUSTER: &str = "identical-twins";
const FAMILY: &str = "ebecs-identical-twins";
const ROLE_NAME: &str = "events-ecs-identical-twins";

/// The rule the twins sit on.
const RULE: &str = "ecs-identical-twins";

/// The two values the member the twins differ in takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: `assignPublicIp` is an
/// `AssignPublicIp` enum of `ENABLED` and `DISABLED`).
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// One row: the `AssignPublicIp` each twin target of the one rule states, in the order the rule
/// carries them, where `None` is the member left out of the `awsvpcConfiguration` altogether.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    twins: &'static [Option<&'static str>],
}

/// The rows, spanning the class: both values, each order, agreement either way, a rule carrying
/// more than two twins, and the member's absence.
const ROWS: &[Row] = &[
    Row {
        case: "two identical twins, the one asking for a public address first",
        twins: &[Some(ENABLED), Some(DISABLED)],
    },
    Row {
        case: "two identical twins, the one asking for none first",
        twins: &[Some(DISABLED), Some(ENABLED)],
    },
    Row {
        case: "two identical twins that both ask for a public address",
        twins: &[Some(ENABLED), Some(ENABLED)],
    },
    Row {
        case: "two identical twins that both ask for none",
        twins: &[Some(DISABLED), Some(DISABLED)],
    },
    Row {
        case: "three twins: one asking for a public address, one for none, one leaving the \
               member out",
        twins: &[Some(ENABLED), Some(DISABLED), None],
    },
];

/// One twin, keyed by the `Id` `PutTargets` registers it under and differing from its twins in
/// nothing else but `assign`: the same cluster, the same revision, the same role, the same subnet,
/// and no `Input` of its own ([`ecs_task_target`] is the one target builder of this directory).
fn twin(
    index: usize,
    cluster: &str,
    revision: &str,
    role: &str,
    subnet: &str,
    assign: Option<&str>,
) -> Value {
    ecs_task_target(
        &format!("twin-{index}"),
        cluster,
        revision,
        role,
        subnet,
        assign,
    )
}

/// Each Amazon ECS task target of a matched rule launches a task of its own, and exactly the
/// tasks of the targets that asked for a public address hold one.
#[tokio::test]
async fn identical_twin_targets_launch_tasks_addressed_only_as_each_asked() {
    for row in ROWS {
        assert_row(*row).await;
    }
}

/// Drive ONE row on an emulator of its own.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;
    let revision = given_revision(&emulator, case, FAMILY, None).await;
    let role = given_role(&emulator, ROLE_NAME, SERVICE_PRINCIPAL, Some(RUN_TASK_ACTION)).await;

    let targets: Vec<Value> = row
        .twins
        .iter()
        .enumerate()
        .map(|(index, assign)| twin(index, &cluster, &revision, &role, &subnet, *assign))
        .collect();
    given_rule(&emulator, RULE, Value::Array(targets)).await;

    publish(&emulator).await;

    // One task per target: the targets ask for no task count, and "the default is 1"
    // (`EcsParameters$TaskCount`).
    let wanted = row.twins.len();
    let arns = tasks_until(&emulator, case, &cluster, wanted).await;
    assert_eq!(
        arns.len(),
        wanted,
        "case {case:?}: expected one task per target of the rule, got {arns:?}; EventBridge \
         recorded {:?}",
        invocations(&emulator)
    );

    // What each launched task runs on, and the address that interface holds.
    let mut interfaces: Vec<String> = Vec::new();
    let mut addresses: Vec<String> = Vec::new();
    for arn in &arns {
        let interface = attached_interface(&emulator, case, &cluster, arn).await;
        if let Some(public_ip) = public_ip_of(&emulator, case, &interface).await {
            assert_globally_routable(case, &public_ip);
            addresses.push(public_ip);
        }
        interfaces.push(interface);
    }

    // The count the member governs: as many addressed tasks as there were targets asking for one.
    let asked_for_one = row
        .twins
        .iter()
        .filter(|assign| **assign == Some(ENABLED))
        .count();
    assert_eq!(
        addresses.len(),
        asked_for_one,
        "case {case:?}: expected {asked_for_one} of the {wanted} launched tasks to hold a public \
         address, got {addresses:?} on {interfaces:?}"
    );

    // Each task its own interface, and each addressed interface its own address.
    let mut held = interfaces.clone();
    held.sort();
    held.dedup();
    assert_eq!(
        held.len(),
        interfaces.len(),
        "case {case:?}: expected each launched task its own interface, got {interfaces:?}"
    );
    let mut distinct = addresses.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        addresses.len(),
        "case {case:?}: expected each addressed interface its own public address, got {addresses:?}"
    );
}
