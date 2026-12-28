// SPDX-License-Identifier: CC0-1.0

//! EVERY matching event launches a task of its own per Amazon ECS task target, and the
//! addressing of each of those tasks is the one ITS target asked for — over a client that keeps
//! publishing, which is what a scheduled-work client does.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe in that cluster ("contains the Amazon ECS task definition and task
//! count to be used, if the event target is an Amazon ECS task", `Target$EcsParameters`), and a
//! rule is invoked once per event it matches — so after `n` matching publications a rule carrying
//! `t` such targets has launched `n` tasks per target, each a task of its own. "If the network
//! mode is `awsvpc`, the task is allocated an elastic network interface"
//! (`RegisterTaskDefinition$networkMode`), so each of those tasks is allocated one of its own,
//! driven to `ATTACHED` (one of the values `Attachment$status` lists) and naming that interface
//! in its details; and `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network
//! interface receives a public IP address", so Amazon EC2 holds a globally routable address for
//! the interface of a task whose target asked for one and none for every other — per target, not
//! per rule, and per task, not per generation: a later publication leaves the interface and the
//! address of every task already launched exactly as they were.
//!
//! What this pins that the sibling suites do not: they publish ONCE
//! ([`crate::ecs_target_launched_interface_addressing`],
//! [`crate::ecs_target_identical_twins_differ_only_in_their_addressing`]), or publish repeatedly
//! onto a single target that is REWRITTEN between deliveries
//! ([`crate::ecs_target_public_ip_in_force_at_each_delivery`]). Here one UNCHANGED rule carrying
//! several targets is published to several times, so what is asserted is the per-event, per-target
//! launch count together with each generation's addressing and the immutability of the generations
//! before it — the shape a client that waits for its scheduled task by republishing and polling
//! actually drives.
//!
//! The rows differ along what the rule generalises over: how many matching events are published
//! (one, two, three), how many targets the rule carries (two, three), the order the values sit on
//! the rule in, and the member being left out altogether (whose documented default is `DISABLED`).
//!
//! Every service the launch reaches — Amazon ECS, Amazon EC2 and IAM — is mounted beside
//! EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value asserted is
//! read back through the owning service's own API.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::{
    given_routed_network, marker_of, marker_overrides,
};
use crate::ecs_target_public_ip_in_force_at_each_delivery::{
    assert_globally_routable, attached_interface, public_ip_of,
};
use crate::target_dispatch::{
    described, ecs_task_target, emulator, given_cluster, given_revision, given_role, given_rule,
    invocations, publish, tasks_until, Emulator,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The estate every row stands up, and the name IAM holds its one role under.
const CLUSTER: &str = "launch-per-event";
const FAMILY: &str = "ebecs-launch-per-event";
const ROLE_NAME: &str = "events-ecs-launch-per-event";

/// The rule the row's targets sit on, unchanged across every publication of the row.
const RULE: &str = "ecs-launch-per-event";

/// The two values the member under test takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: `assignPublicIp` is an
/// `AssignPublicIp` enum of `ENABLED` and `DISABLED`).
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// One target of a row: the marker its `Input` carries into the run's container overrides, which
/// is what says WHICH target a launched task came from, and the `AssignPublicIp` its
/// `awsvpcConfiguration` states — `None` leaving the member out altogether.
#[derive(Debug, Clone, Copy)]
struct TargetSpec {
    marker: &'static str,
    assign_public_ip: Option<&'static str>,
}

/// One row: the targets the one rule carries, and how many matching events the client publishes.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    targets: &'static [TargetSpec],
    events: usize,
}

impl Row {
    /// The target of this row carrying `marker`, which every launched task has to come from.
    fn target_of(&self, case: &str, marker: &str) -> TargetSpec {
        *self
            .targets
            .iter()
            .find(|target| target.marker == marker)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no target of this row carries the marker {marker:?}")
            })
    }
}

/// The rows: one publication and several, two targets and three, both orders of the two values,
/// and the member left out.
const ROWS: &[Row] = &[
    Row {
        case: "two targets, the one asking for a public address first, one matching event",
        targets: &[
            TargetSpec {
                marker: "public",
                assign_public_ip: Some(ENABLED),
            },
            TargetSpec {
                marker: "private",
                assign_public_ip: Some(DISABLED),
            },
        ],
        events: 1,
    },
    Row {
        case: "two targets, the one asking for none first, two matching events",
        targets: &[
            TargetSpec {
                marker: "private",
                assign_public_ip: Some(DISABLED),
            },
            TargetSpec {
                marker: "public",
                assign_public_ip: Some(ENABLED),
            },
        ],
        events: 2,
    },
    Row {
        case: "three targets, one leaving the member out, three matching events",
        targets: &[
            TargetSpec {
                marker: "public",
                assign_public_ip: Some(ENABLED),
            },
            TargetSpec {
                marker: "private",
                assign_public_ip: Some(DISABLED),
            },
            TargetSpec {
                marker: "default",
                assign_public_ip: None,
            },
        ],
        events: 3,
    },
];

/// What one launched task is to this rule: the target it came from, the interface it runs on and
/// the public address Amazon EC2 holds for that interface, if any.
#[derive(Debug, Clone)]
struct Launched {
    marker: String,
    interface: String,
    public_ip: Option<String>,
}

/// Each matching event launches one task per Amazon ECS target of the rule, addressed as that
/// target asked, and leaves every task the events before it launched untouched.
#[tokio::test]
async fn every_matching_event_launches_one_task_per_target_addressed_as_that_target_asked() {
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
        .targets
        .iter()
        .map(|target| {
            let mut written = ecs_task_target(
                target.marker,
                &cluster,
                &revision,
                &role,
                &subnet,
                target.assign_public_ip,
            );
            // What the target asks to RECEIVE is the run's container overrides, which is the
            // handle a client tells one target's task from another's by.
            written["Input"] = json!(marker_overrides(target.marker).to_string());
            written
        })
        .collect();
    given_rule(&emulator, RULE, Value::Array(targets)).await;

    // Every task launched so far, keyed by its ARN: what it came from, what it runs on and the
    // address that interface holds.
    let mut launched: BTreeMap<String, Launched> = BTreeMap::new();

    for generation in 1..=row.events {
        publish(&emulator).await;

        let wanted = generation * row.targets.len();
        let arns = tasks_until(&emulator, case, &cluster, wanted).await;
        assert_eq!(
            arns.len(),
            wanted,
            "case {case:?}: expected {wanted} tasks after {generation} matching event(s) — one \
             per target per event — got {arns:?}; EventBridge recorded {:?}",
            invocations(&emulator)
        );

        for arn in &arns {
            if launched.contains_key(arn) {
                continue;
            }
            let interface = attached_interface(&emulator, case, &cluster, arn).await;
            let marker = launched_marker(&emulator, case, &cluster, arn).await;
            let target = row.target_of(case, &marker);
            let public_ip = public_ip_of(&emulator, case, &interface).await;
            let asked_for_one = target.assign_public_ip == Some(ENABLED);
            assert_eq!(
                public_ip.is_some(),
                asked_for_one,
                "case {case:?}: expected the interface {interface} of the {marker:?} target's \
                 task launched by event {generation} to hold a public address: {asked_for_one}, \
                 got {public_ip:?}"
            );
            if let Some(public_ip) = public_ip.as_deref() {
                assert_globally_routable(case, public_ip);
            }
            launched.insert(
                arn.clone(),
                Launched {
                    marker,
                    interface,
                    public_ip,
                },
            );
        }

        // One task per target per event: the targets ask for no task count, and "the default is
        // 1" (`EcsParameters$TaskCount`).
        for target in row.targets {
            let of_target = launched
                .values()
                .filter(|held| held.marker == target.marker)
                .count();
            assert_eq!(
                of_target,
                generation,
                "case {case:?}: expected the {:?} target to have launched one task per matching \
                 event ({generation} so far), got {of_target} of {:?}",
                target.marker,
                launched.values().collect::<Vec<_>>()
            );
        }

        // And the generations already launched are untouched: a later event is a task of its
        // own, not a change to the tasks before it.
        for (arn, held) in &launched {
            let interface = attached_interface(&emulator, case, &cluster, arn).await;
            assert_eq!(
                interface, held.interface,
                "case {case:?}: expected the task {arn} of the {:?} target to keep running on the \
                 interface it reported, after {generation} matching event(s)",
                held.marker
            );
            let public_ip = public_ip_of(&emulator, case, &interface).await;
            assert_eq!(
                public_ip, held.public_ip,
                "case {case:?}: expected the interface {interface} of the {:?} target's task to \
                 keep the address it held, after {generation} matching event(s)",
                held.marker
            );
        }
    }

    // Each task its own interface, and each addressed interface its own address: no two tasks of
    // any generation were handed one resource.
    let mut interfaces: Vec<&String> = launched.values().map(|held| &held.interface).collect();
    let held_count = interfaces.len();
    interfaces.sort();
    interfaces.dedup();
    assert_eq!(
        interfaces.len(),
        held_count,
        "case {case:?}: expected each launched task its own interface, got {:?}",
        launched.values().collect::<Vec<_>>()
    );
    let mut addresses: Vec<&String> = launched
        .values()
        .filter_map(|held| held.public_ip.as_ref())
        .collect();
    let addressed = addresses.len();
    addresses.sort();
    addresses.dedup();
    assert_eq!(
        addresses.len(),
        addressed,
        "case {case:?}: expected each addressed interface its own public address, got {:?}",
        launched.values().collect::<Vec<_>>()
    );
}

/// The marker the task `arn` runs under, which says which target of the rule launched it.
async fn launched_marker(emulator: &Emulator, case: &str, cluster: &str, arn: &str) -> String {
    let task = described(emulator, case, cluster, &[arn.to_string()])
        .await
        .first()
        .cloned()
        .unwrap_or(Value::Null);
    marker_of(&task).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the launched task {arn} to run under the overrides its \
             target named, got {task}"
        )
    })
}
