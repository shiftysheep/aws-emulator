// SPDX-License-Identifier: CC0-1.0

//! How a client FINDS the tasks an Amazon ECS task target launched, and what it reads off each
//! one: `ListTasks` narrowed by the stamp the launching rule left, then that task's interface.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe in that cluster, as many of them as `EcsParameters$TaskCount` asks for
//! ("the number of tasks to create based on `TaskDefinition`. The default is 1"), stamped with the
//! rule that made the run — `Task$startedBy` is "the tag specified when a task is started" and
//! `ListTasks$startedBy` is "the `startedBy` value to filter the task results with. Specifying a
//! `startedBy` value limits the results to tasks that were started with that value" — so narrowing
//! a cluster's tasks by one rule's stamp reports exactly the tasks that rule launched and none of
//! the tasks beside them. `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic
//! network interface receives a public IP address", so each of those tasks runs on an interface
//! Amazon EC2 holds a public address for exactly when the target that launched IT asked for one,
//! whatever the other targets of the same cluster asked for.
//!
//! The sibling suites hold the other halves of this area: `ecs_task_target_delivery` the input
//! forms and the launched task's lifecycle, `ecs_target_launched_interface_addressing` the
//! attachment and the two views of the interface for twin targets told apart by their overrides,
//! and `ecs_target_public_ip_in_force_at_each_delivery` one target rewritten between deliveries.
//! What is pinned HERE is the discovery path a scheduled-workload client takes — the stamp as the
//! only thing it knows about the tasks it is waiting for — over a cluster several rules launch
//! into from ONE event.
//!
//! The rows differ along what the rule generalises over: the value of `AssignPublicIp` a rule's
//! target states, that member being left out altogether, and how many tasks one target launches.
//! Every service the launch reaches — Amazon ECS, Amazon EC2 and IAM — is mounted beside
//! EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value asserted is
//! read back through the owning service's own API.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::given_routed_network;
use crate::ecs_target_public_ip_in_force_at_each_delivery::{
    assert_globally_routable, attached_interface, public_ip_of,
};
use crate::target_dispatch::{
    described, emulator, fargate_parameters, given_cluster, given_revision, given_role, given_rule,
    invocations, publish, started_by_rule, tasks_of, tasks_started_by, Emulator, POLL_INTERVAL,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The estate every rule of this suite launches into, and the name IAM holds the one role under.
const CLUSTER: &str = "stamped-launches";
const FAMILY: &str = "ebecs-stamped-launches";
const ROLE_NAME: &str = "events-ecs-stamped-launches";

/// The two values `AwsVpcConfiguration$assignPublicIp` takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: an `AssignPublicIp` enum of
/// `ENABLED` and `DISABLED`).
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// A stamp no task of the cluster carries: the name of a rule this suite never created, which is
/// what says the narrowing is a FILTER rather than the cluster's tasks under another name.
const UNUSED_RULE: &str = "ecs-stamp-nobody-launched-for";

/// How long the launches of the one publication are given to be reported. Generous: what the
/// assertions below depend on is each run having been made and its interface put in place, never
/// how fast the host runs.
const LAUNCH_BUDGET: Duration = Duration::from_secs(90);

/// One row: a rule carrying one ECS task target, and what the tasks that target launches must
/// therefore be.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// The rule, named for what its target asks for.
    rule: &'static str,
    /// The `AssignPublicIp` its `awsvpcConfiguration` states, or `None` for the member left out
    /// altogether — whose default is `DISABLED`.
    assign_public_ip: Option<&'static str>,
    /// `EcsParameters$TaskCount`: "the number of tasks to create based on `TaskDefinition`. The
    /// default is 1."
    task_count: i64,
    /// Whether the interface of every task this target launches must hold a public address.
    addressed: bool,
}

/// The rules, every one of them matching the one published event and launching into the one
/// cluster.
const ROWS: &[Row] = &[
    Row {
        rule: "ecs-stamp-public-one",
        assign_public_ip: Some(ENABLED),
        task_count: 1,
        addressed: true,
    },
    Row {
        rule: "ecs-stamp-private-pair",
        assign_public_ip: Some(DISABLED),
        task_count: 2,
        addressed: false,
    },
    Row {
        rule: "ecs-stamp-default",
        assign_public_ip: None,
        task_count: 1,
        addressed: false,
    },
    Row {
        rule: "ecs-stamp-public-pair",
        assign_public_ip: Some(ENABLED),
        task_count: 2,
        addressed: true,
    },
];

/// The one target of the row `row`, placed in `subnet` and run as `role`.
fn target(row: Row, cluster: &str, revision: &str, role: &str, subnet: &str) -> Value {
    let mut parameters = fargate_parameters(revision, subnet);
    let configuration = parameters["NetworkConfiguration"]["awsvpcConfiguration"]
        .as_object_mut()
        .unwrap_or_else(|| panic!("the Fargate parameters carry an awsvpcConfiguration object"));
    match row.assign_public_ip {
        Some(value) => {
            configuration.insert("AssignPublicIp".to_string(), json!(value));
        }
        None => {
            configuration.remove("AssignPublicIp");
        }
    }
    parameters["TaskCount"] = json!(row.task_count);
    json!({
        "Id": "task",
        "Arn": cluster,
        "RoleArn": role,
        "EcsParameters": parameters,
    })
}

/// How many tasks the row's target launches, as a count.
fn wanted(row: Row) -> usize {
    usize::try_from(row.task_count).expect("a row states a positive task count")
}

/// The tasks the rule of `row` launched, as the stamp narrows them: read again until there are as
/// many as its target asked for, or [`LAUNCH_BUDGET`] runs out.
///
/// The wait is for the CONDITION — the delivery is made inside `PutEvents`, so the first read
/// usually answers.
async fn stamped_tasks(emulator: &Emulator, row: Row, cluster: &str) -> Vec<String> {
    let case = row.rule;
    let deadline = Instant::now() + LAUNCH_BUDGET;
    loop {
        let listed = tasks_started_by(emulator, case, cluster, row.rule, None).await;
        if listed.len() >= wanted(row) {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the rule's delivery to launch {} task(s) within \
             {LAUNCH_BUDGET:?}, got {listed:?}; EventBridge recorded {:?}",
            wanted(row),
            invocations(emulator)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every rule's ECS target launches the tasks it asked for, each findable by that rule's stamp
/// alone, and each running on an interface addressed as that rule's own target asked.
#[tokio::test]
async fn each_rules_launched_tasks_are_narrowed_by_its_stamp_and_addressed_by_its_target() {
    let emulator = emulator();
    let setup = "the estate every rule launches into";
    let subnet = given_routed_network(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    let revision = given_revision(&emulator, setup, FAMILY, None).await;
    let role = given_role(&emulator, ROLE_NAME, SERVICE_PRINCIPAL, Some(RUN_TASK_ACTION)).await;

    for row in ROWS {
        given_rule(
            &emulator,
            row.rule,
            json!([target(*row, &cluster, &revision, &role, &subnet)]),
        )
        .await;
    }

    publish(&emulator).await;

    // What each rule's stamp narrows the cluster's tasks to, and the interface and public address
    // of every task in it.
    let mut partitions: Vec<(Row, Vec<String>)> = Vec::new();
    let mut interfaces: Vec<String> = Vec::new();
    let mut addresses: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.rule;
        let listed = stamped_tasks(&emulator, *row, &cluster).await;
        assert_eq!(
            listed.len(),
            wanted(*row),
            "case {case:?}: expected the stamp to narrow to exactly the {} task(s) this rule's \
             target asked for, got {listed:?}",
            wanted(*row)
        );

        for task in &listed {
            // The stamp the narrowing matched on is the one the task itself reports.
            let reported = described(&emulator, case, &cluster, std::slice::from_ref(task))
                .await
                .first()
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                reported["startedBy"].as_str(),
                Some(started_by_rule(row.rule).as_str()),
                "case {case:?}: expected the launched task to report the stamp of the rule that \
                 ran it, got {reported}"
            );

            let interface = attached_interface(&emulator, case, &cluster, task).await;
            let public_ip = public_ip_of(&emulator, case, &interface).await;
            assert_eq!(
                public_ip.is_some(),
                row.addressed,
                "case {case:?}: expected the interface {interface} of {task} to hold a public \
                 address: {}, got {public_ip:?}",
                row.addressed
            );
            if let Some(public_ip) = public_ip {
                assert_globally_routable(case, &public_ip);
                addresses.push(public_ip);
            }
            interfaces.push(interface);
        }
        partitions.push((*row, listed));
    }

    // The stamps PARTITION the cluster's tasks: no task is reported for two rules, and together
    // they account for every task the cluster holds.
    for (row, listed) in &partitions {
        for (other, theirs) in &partitions {
            if other.rule == row.rule {
                continue;
            }
            let shared: Vec<&String> = listed.iter().filter(|arn| theirs.contains(arn)).collect();
            assert!(
                shared.is_empty(),
                "case {:?}: expected no task of this rule to be reported for {:?} as well, got \
                 {shared:?}",
                row.rule,
                other.rule
            );
        }
    }
    let mut stamped: Vec<String> = partitions
        .iter()
        .flat_map(|(_, listed)| listed.iter().cloned())
        .collect();
    stamped.sort();
    let mut held = tasks_of(&emulator, "the cluster's own tasks", &cluster).await;
    held.sort();
    assert_eq!(
        stamped, held,
        "expected the rules' stamps to account for every task the cluster holds, got {stamped:?} \
         against {held:?}; EventBridge recorded {:?}",
        invocations(&emulator)
    );

    // And a stamp nothing was launched under narrows to nothing, so the narrowing is a filter
    // rather than the cluster's tasks under another name.
    let none = tasks_started_by(&emulator, UNUSED_RULE, &cluster, UNUSED_RULE, None).await;
    assert!(
        none.is_empty(),
        "expected the stamp of a rule that launched nothing to narrow to no task, got {none:?}"
    );

    // One task runs on one interface of its own, and an addressed interface holds one address of
    // its own.
    let mut held = interfaces.clone();
    held.sort();
    held.dedup();
    assert_eq!(
        held.len(),
        interfaces.len(),
        "expected each launched task its own interface, got {interfaces:?}"
    );
    let mut unique = addresses.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        addresses.len(),
        "expected each addressed interface its own public address, got {addresses:?}"
    );
    let expected: usize = ROWS
        .iter()
        .filter(|row| row.addressed)
        .map(|row| wanted(*row))
        .sum();
    assert_eq!(
        addresses.len(),
        expected,
        "expected a public address on exactly the tasks whose own target asked for one, got \
         {addresses:?}"
    );
}
