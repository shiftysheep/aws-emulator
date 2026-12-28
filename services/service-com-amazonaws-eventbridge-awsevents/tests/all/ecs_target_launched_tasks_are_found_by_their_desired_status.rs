// SPDX-License-Identifier: CC0-1.0

//! The DISCOVERY path a client that holds nothing but the cluster takes to the tasks an
//! EventBridge rule's Amazon ECS targets launched: the cluster's own `ListTasks`, narrowed by
//! the desired status alone — and the addressing it then reads off each task it found.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task
//! its `EcsParameters` describe in that cluster ("contains the Amazon ECS task definition and
//! task count to be used, if the event target is an Amazon ECS task", `Target$EcsParameters`),
//! and what the target asked to RECEIVE is that run's `overrides` ("a list of container
//! overrides in JSON format that specify the name of a container in the specified task
//! definition and the overrides it should receive", `RunTask$overrides`) — so each launched
//! task is one ordinary task OF that cluster, which `ListTasks` reports under the narrowing
//! its own desired status answers: `ListTasks$desiredStatus` is "the task desired status to use
//! when filtering the `ListTasks` results", whose "default status filter is `RUNNING`", while
//! "although you can filter results based on a desired status of `PENDING`, this doesn't return
//! any results. Amazon ECS never sets the desired status of a task to that value". And
//! `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network interface
//! receives a public IP address", so the task a client finds under one target's override marker
//! runs on an interface Amazon EC2 holds a public address for exactly when THAT target asked
//! for one.
//!
//! What this pins that the sibling suites do not: each of them finds a launched task by a handle
//! the LAUNCH left behind — the rule's `startedBy` stamp
//! (`ecs_target_launched_tasks_are_found_by_the_rules_stamp`), the parameter block's own `Tags`
//! (`ecs_target_marker_tagged_tasks_carry_the_addressing_each_target_asked_for`), or a count over
//! the cluster (`ecs_target_identical_twins_differ_only_in_their_addressing`) — and reads the
//! interface back from there ([`crate::ecs_target_launched_interface_addressing`], whose helpers
//! this suite reads the two views of an interface through). None of them asks the question a
//! client that knows only its cluster asks: which DESIRED-STATUS narrowing of `ListTasks` answers
//! with a task a rule just launched, and which answers with nothing.
//!
//! The rows differ along what the rule generalises over: which value of `AssignPublicIp` each
//! target states, the order the values sit on the rule in, the member being left out altogether
//! (whose documented default is `DISABLED`), and how many tasks a target asks for.
//!
//! Every service the launch reaches — Amazon ECS, Amazon EC2 and IAM — is mounted beside
//! EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value asserted is
//! read back through the owning service's own API.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::{
    assert_globally_routable, association_public_ip, awaited_task, detail, ec2_interface,
    eni_attachment, given_routed_network, marker_of, marker_overrides,
};
use crate::target_dispatch::{
    ecs_ok, ecs_task_target, emulator, given_cluster, given_revision, given_role, given_rule,
    invocations, publish, tasks_until, Emulator,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The estate every row stands up, and the name IAM holds its one role under.
const CLUSTER: &str = "desired-status-discovery";
const FAMILY: &str = "ebecs-desired-status-discovery";
const ROLE_NAME: &str = "events-ecs-desired-status-discovery";

/// The rule the row's targets sit on.
const RULE: &str = "ecs-desired-status-discovery";

/// The two values `AwsVpcConfiguration$assignPublicIp` takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: an `AssignPublicIp` enum of
/// `ENABLED` and `DISABLED`), of which only the first asks for a public address.
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// The values `ListTasks$desiredStatus` takes
/// (`smithy_query(query="shape",shape="DesiredStatus")`: `PENDING`, `RUNNING` and `STOPPED`).
const DESIRED_RUNNING: &str = "RUNNING";
const DESIRED_STOPPED: &str = "STOPPED";
const DESIRED_PENDING: &str = "PENDING";

/// The `Attachment$status` an attachment whose interface is IN PLACE reports, out of the
/// member's own list ("`PRECREATED`, `CREATED`, `ATTACHING`, `ATTACHED`, `DETACHING`,
/// `DETACHED`, `DELETED`, and `FAILED`").
const ATTACHED: &str = "ATTACHED";

/// The `Attachment$details` key an attached interface reports its identity under, and the id
/// prefix of an elastic network interface, which Amazon EC2 spells `eni-<hex>`.
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";
const NETWORK_INTERFACE_ID_PREFIX: &str = "eni-";

/// One target of a row: how its launched task is told apart, what addressing it asks for, and
/// how many tasks it asks for.
#[derive(Debug, Clone, Copy)]
struct Target {
    /// The marker its `Input` carries into the run's container overrides.
    marker: &'static str,
    /// The `AssignPublicIp` its `awsvpcConfiguration` states, or `None` for the member left out
    /// of the configuration altogether.
    assign_public_ip: Option<&'static str>,
    /// `EcsParameters$TaskCount`: "the number of tasks to create based on `TaskDefinition`. The
    /// default is 1" — stated on the target only where a row asks for more than that default.
    task_count: i64,
}

impl Target {
    /// Whether this target asked for a public address at all: the member's documented default
    /// is `DISABLED`, so a target leaving it out asks for none.
    fn asks_for_a_public_address(self) -> bool {
        self.assign_public_ip == Some(ENABLED)
    }
}

/// One row: the targets of ONE rule, in the order the rule carries them.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    targets: &'static [Target],
}

/// The rows, spanning the class: both values of the member, each order, the member left out, and
/// a target asking for more than one task.
const ROWS: &[Row] = &[
    Row {
        case: "twin targets of one rule, the one asking for a public address first",
        targets: &[
            Target {
                marker: "public",
                assign_public_ip: Some(ENABLED),
                task_count: 1,
            },
            Target {
                marker: "private",
                assign_public_ip: Some(DISABLED),
                task_count: 1,
            },
        ],
    },
    Row {
        case: "twin targets of one rule, the one asking for none first and asking for two tasks",
        targets: &[
            Target {
                marker: "private",
                assign_public_ip: Some(DISABLED),
                task_count: 2,
            },
            Target {
                marker: "public",
                assign_public_ip: Some(ENABLED),
                task_count: 1,
            },
        ],
    },
    Row {
        case: "a target leaving the member out beside one asking for a public address",
        targets: &[
            Target {
                marker: "default",
                assign_public_ip: None,
                task_count: 1,
            },
            Target {
                marker: "public",
                assign_public_ip: Some(ENABLED),
                task_count: 1,
            },
        ],
    },
];

/// A client that knows only the cluster finds every task the rule's ECS targets launched through
/// the desired-status narrowings of `ListTasks`, and the interface of each task it found holds a
/// public address exactly when the target that launched it asked for one.
#[tokio::test]
async fn launched_tasks_answer_the_desired_status_narrowing_and_carry_their_targets_addressing() {
    for row in ROWS {
        assert_row(*row).await;
    }
}

/// Drive ONE row: launch its tasks, find them the way a client with nothing but the cluster
/// finds them, and read each one's addressing back through both services that hold a view of it.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;
    let revision = given_revision(&emulator, case, FAMILY, None).await;
    let role = given_role(
        &emulator,
        ROLE_NAME,
        SERVICE_PRINCIPAL,
        Some(RUN_TASK_ACTION),
    )
    .await;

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
            written["Input"] = json!(marker_overrides(target.marker).to_string());
            if target.task_count != 1 {
                written["EcsParameters"]["TaskCount"] = json!(target.task_count);
            }
            written
        })
        .collect();
    given_rule(&emulator, RULE, Value::Array(targets)).await;

    publish(&emulator).await;

    // The narrowing a client that names no desired status gets: "the default status filter is
    // RUNNING", which is what every task the publication just launched is wanted at.
    let wanted: usize = row
        .targets
        .iter()
        .map(|target| {
            usize::try_from(target.task_count).expect("a row states a positive task count")
        })
        .sum();
    let defaulted = tasks_until(&emulator, case, &cluster, wanted).await;
    assert_eq!(
        defaulted.len(),
        wanted,
        "case {case:?}: expected the default narrowing to answer one task per task the targets \
         asked for, got {defaulted:?} ({:?})",
        invocations(&emulator)
    );

    // The same question asked of each value of the member, once, from the cluster alone.
    let running = listed(&emulator, case, &cluster, Some(DESIRED_RUNNING)).await;
    let stopped = listed(&emulator, case, &cluster, Some(DESIRED_STOPPED)).await;
    let pending = listed(&emulator, case, &cluster, Some(DESIRED_PENDING)).await;
    assert_eq!(
        sorted(&running),
        sorted(&defaulted),
        "case {case:?}: expected the RUNNING narrowing to answer what naming no status answers, \
         got {running:?} against {defaulted:?}"
    );
    assert!(
        pending.is_empty(),
        "case {case:?}: a desired status of PENDING returns no results, got {pending:?}"
    );

    for arn in &defaulted {
        let launched = awaited_task(&emulator, case, &cluster, arn).await;
        // Which narrowing answers with this task is its OWN desired status, which a placed task
        // nothing has asked to stop holds at RUNNING.
        assert_eq!(
            launched["desiredStatus"].as_str(),
            Some(DESIRED_RUNNING),
            "case {case:?}: expected the launched task {arn} to be wanted {DESIRED_RUNNING}, got \
             {launched}"
        );
        assert!(
            running.contains(arn),
            "case {case:?}: expected the {DESIRED_RUNNING} narrowing to answer with {arn}, got \
             {running:?}"
        );
        assert!(
            !stopped.contains(arn),
            "case {case:?}: expected the {DESIRED_STOPPED} narrowing to answer with no task \
             nothing has asked to stop, got {stopped:?}"
        );

        // Which TARGET launched it is what the overrides its target's `Input` carried say.
        let marker = marker_of(&launched).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the launched task to run under the overrides its target \
                 named, got {launched}"
            )
        });
        let target = row
            .targets
            .iter()
            .find(|target| target.marker == marker)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no target of this row carries the marker {marker:?}")
            });

        // The interface that task runs on, through the attachment it reports it under.
        let attachment = eni_attachment(&launched);
        assert_eq!(
            attachment["status"].as_str(),
            Some(ATTACHED),
            "case {case:?}: expected the interface attachment of the {marker:?} target's task to \
             reach {ATTACHED}, got {attachment}"
        );
        let interface_id = detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
            panic!("case {case:?}: an attached interface reports its id, got {attachment}")
        });
        assert!(
            interface_id.starts_with(NETWORK_INTERFACE_ID_PREFIX),
            "case {case:?}: expected the attachment of the {marker:?} target's task to name an \
             elastic network interface, got {interface_id:?}"
        );

        // And the one thing `AssignPublicIp` governs: whether Amazon EC2's own record of that
        // interface holds a public address, and that the address is a globally routable one.
        let interface = ec2_interface(&emulator, case, &interface_id).await;
        let public_ip = association_public_ip(&interface);
        let asked_for_one = target.asks_for_a_public_address();
        assert_eq!(
            public_ip.is_some(),
            asked_for_one,
            "case {case:?}: expected the interface of the {marker:?} target's task to hold a \
             public address: {asked_for_one}, got {public_ip:?} in {interface}"
        );
        if let Some(public_ip) = public_ip {
            assert_globally_routable(case, &marker, &public_ip);
        }
    }
}

/// The task ARNs the cluster answers a client that narrows by nothing but the cluster and, where
/// it names one, the desired status.
///
/// The sibling helper of this directory ([`crate::target_dispatch::tasks_started_by`]) narrows by
/// the rule's `startedBy` stamp as well, which is the handle this suite is here to do WITHOUT:
/// what is asked here is which narrowing answers for a client that holds only its cluster.
async fn listed(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    desired_status: Option<&str>,
) -> Vec<String> {
    let mut request = json!({ "cluster": cluster });
    if let Some(desired_status) = desired_status {
        request["desiredStatus"] = json!(desired_status);
    }
    let answered = ecs_ok(emulator, case, "ListTasks", &request).await;
    answered["taskArns"]
        .as_array()
        .map(|arns| {
            arns.iter()
                .filter_map(|arn| arn.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// `arns` in one order, so two answers to the same question are compared as the SETS they are:
/// "the list of task ARNs" (`ListTasksResponse$taskArns`) states no order of its own.
fn sorted(arns: &[String]) -> Vec<String> {
    let mut sorted = arns.to_vec();
    sorted.sort();
    sorted
}
