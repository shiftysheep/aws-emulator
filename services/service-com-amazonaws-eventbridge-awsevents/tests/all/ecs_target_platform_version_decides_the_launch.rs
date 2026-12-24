// SPDX-License-Identifier: CC0-1.0

//! WHICH Fargate platform an Amazon ECS task target's launch runs on, and what the task that
//! launch produced then reports — the member of `EcsParameters` that travels into the run
//! beside the network configuration a client reads the launched task's address from.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task
//! its `EcsParameters` describe in that cluster, and EVERY member of that parameter block is a
//! member of that run — so `EcsParameters$PlatformVersion` ("specifies the platform version for
//! the task. Specify only the numeric portion of the platform version, such as `1.1.0`") is the
//! platform the launched task is placed on, which the task reports RESOLVED
//! (`Task$platformVersion`: "the platform version where your task runs on … If you didn't
//! specify one, the `LATEST` platform version is used"), and a target naming a platform Fargate
//! no longer runs — or one it never published — launches NOTHING: the run Amazon ECS refuses
//! places no task, and the delivery is recorded as the failure it was rather than passed over.
//! What `AwsVpcConfiguration$assignPublicIp` decides is unaffected by any of it: "whether the
//! task's elastic network interface receives a public IP address", so each launched task's
//! interface holds a public address exactly when its own target asked for one, whichever
//! platform version that target named.
//!
//! What this suite adds over its siblings: `ecs_target_launched_interface_addressing` and
//! `ecs_target_default_network_addressing` pin the ADDRESSING across twin targets, and
//! `ecs_target_pass_role_gate` pins WHICH grants authorize the run; none of them varies the
//! platform the run asks for, which is the one member of a Fargate target's parameter block a
//! client pins a workload to. The rows here differ along the value class that member spans —
//! left out altogether, the `LATEST` alias, the published Linux version named outright, a
//! version Fargate has retired, and a value that never named a platform — with the twin
//! `AssignPublicIp` targets of the recorded wiring carried through every row, and every value
//! read back through the owning service's own API.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{InvocationOutcome, SERVICE_PRINCIPAL};

use crate::ecs_target_launched_interface_addressing::given_routed_network;
use crate::ecs_target_public_ip_in_force_at_each_delivery::{
    assert_globally_routable, attached_interface, public_ip_of,
};
use crate::target_dispatch::{
    described, emulator, fargate_parameters, given_cluster, given_revision, given_rule, iam,
    invocations, publish, tasks_started_by, trust_policy, xml_text, Emulator, POLL_INTERVAL,
    TASK_LAUNCH_BUDGET,
};

/// The two actions the invoking role performs for an Amazon ECS task target: the run itself,
/// and the hand-over of each role that run gives Amazon ECS.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The service principal Amazon ECS assumes a task's roles as, which the role the revision
/// declares has to trust.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The container the revision of this suite declares, which the targets' overrides name.
const CONTAINER_NAME: &str = "app";

/// The environment pair a target's `Input` carries into the run's overrides, which says WHICH
/// target a launched task came from.
const MARKER_NAME: &str = "PLATFORM_TARGET";

/// The Fargate platform version `LATEST` resolves to for a Linux task, and the alias itself.
/// Written out here rather than imported from the owning crate, so a wrong constant in the
/// implementation cannot make a row pass. Source: the `platformVersion` doc's "Fargate platform
/// versions" page, whose current Linux version is `1.4.0`, and `Task$platformVersion` ("If you
/// didn't specify one, the `LATEST` platform version is used").
const LATEST_ALIAS: &str = "LATEST";
const CURRENT_LINUX_PLATFORM_VERSION: &str = "1.4.0";

/// A platform version Fargate PUBLISHED and has since retired, and a value it never published
/// at all. Source: the same page's deprecation notice (the Linux versions before the current
/// one) and `PlatformUnknownException` ("The specified platform version doesn't exist.").
const RETIRED_PLATFORM_VERSION: &str = "1.3.0";
const UNPUBLISHED_PLATFORM_VERSION: &str = "9.9.9";

/// One row: the `PlatformVersion` both targets of the rule state, and what the rule's deliveries
/// must come to.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// What the targets' `EcsParameters` state, or `None` for the member left out.
    stated: Option<&'static str>,
    /// The `Task$platformVersion` each launched task must report, or `None` where the row's
    /// targets launch nothing at all.
    reported: Option<&'static str>,
}

/// The two targets every row carries: the twins of the recorded wiring, telling each other apart
/// by their marker and by the address their interface holds.
#[derive(Debug, Clone, Copy)]
struct Target {
    marker: &'static str,
    assign_public_ip: &'static str,
    addressed: bool,
}

const TARGETS: [Target; 2] = [
    Target {
        marker: "public",
        assign_public_ip: "ENABLED",
        addressed: true,
    },
    Target {
        marker: "private",
        assign_public_ip: "DISABLED",
        addressed: false,
    },
];

/// The platform version a target states decides the platform its launched task reports, and a
/// version no task could be placed on launches nothing — while the addressing of every task that
/// WAS launched follows its own target's `AssignPublicIp`.
#[tokio::test]
async fn the_platform_a_target_states_decides_the_launch_it_makes() {
    let rows: [Row; 5] = [
        Row {
            case: "the member left out altogether",
            stated: None,
            reported: Some(CURRENT_LINUX_PLATFORM_VERSION),
        },
        Row {
            case: "the LATEST alias, which names no version of its own",
            stated: Some(LATEST_ALIAS),
            reported: Some(CURRENT_LINUX_PLATFORM_VERSION),
        },
        Row {
            case: "the published Linux version named outright",
            stated: Some(CURRENT_LINUX_PLATFORM_VERSION),
            reported: Some(CURRENT_LINUX_PLATFORM_VERSION),
        },
        Row {
            case: "a platform version Fargate has retired",
            stated: Some(RETIRED_PLATFORM_VERSION),
            reported: None,
        },
        Row {
            case: "a value that never named a platform",
            stated: Some(UNPUBLISHED_PLATFORM_VERSION),
            reported: None,
        },
    ];

    for row in rows {
        assert_row(row).await;
    }
}

/// Drive ONE row against an emulator of its own.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, "ecs-target-platform").await;
    // The role the revision hands Amazon ECS, and the invoking role allowed to make the run and
    // to hand that role over — the least-privilege pair a client writes for this wiring.
    let task_role = given_role(
        &emulator,
        case,
        "platform-task-role",
        ECS_TASKS_PRINCIPAL,
        &[],
    )
    .await;
    let revision = given_revision(&emulator, case, "ebecs-platform", Some(&task_role)).await;
    let invoking_role = given_role(
        &emulator,
        case,
        "platform-events-role",
        SERVICE_PRINCIPAL,
        &[
            json!({
                "Effect": "Allow",
                "Action": RUN_TASK_ACTION,
                "Resource": family_revisions(&revision),
            }),
            json!({
                "Effect": "Allow",
                "Action": PASS_ROLE_ACTION,
                "Resource": task_role,
            }),
        ],
    )
    .await;

    let rule = "to-the-platform-targets";
    let targets: Vec<Value> = TARGETS
        .iter()
        .map(|target| {
            let mut parameters = fargate_parameters(&revision, &subnet);
            parameters["NetworkConfiguration"]["awsvpcConfiguration"]["AssignPublicIp"] =
                json!(target.assign_public_ip);
            if let Some(stated) = row.stated {
                parameters["PlatformVersion"] = json!(stated);
            }
            json!({
                "Id": target.marker,
                "Arn": cluster,
                "RoleArn": invoking_role,
                "Input": marker_overrides(target.marker).to_string(),
                "EcsParameters": parameters,
            })
        })
        .collect();
    given_rule(&emulator, rule, Value::Array(targets)).await;

    publish(&emulator).await;

    let Some(reported) = row.reported else {
        // A run Amazon ECS refuses places no task, and the delivery is recorded as the failure
        // it was: the publisher is not told the event went nowhere, but the rule's own
        // accounting is, which is what tells a dropped delivery from a refused one.
        stays_empty(&emulator, case, &cluster, rule).await;
        let outcomes = invocations(&emulator);
        assert_eq!(
            outcomes.len(),
            TARGETS.len(),
            "case {case:?}: expected one recorded handover per target of the rule, got \
             {outcomes:?}"
        );
        for (rule_name, target_arn, outcome) in &outcomes {
            assert!(
                matches!(outcome, InvocationOutcome::Failed { .. }),
                "case {case:?}: expected the handover of {target_arn} by {rule_name} to be \
                 recorded as failed, got {outcome:?}"
            );
        }
        return;
    };

    // Both targets launched: one task each, told apart by the marker its overrides carry.
    let launched = launched_until(&emulator, case, &cluster, rule, TARGETS.len()).await;
    assert_eq!(
        launched.len(),
        TARGETS.len(),
        "case {case:?}: expected one task per target of the rule, got {launched:?} ({:?})",
        invocations(&emulator)
    );
    let mut seen: Vec<&str> = Vec::new();
    for arn in &launched {
        let task = described(&emulator, case, &cluster, std::slice::from_ref(arn))
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let marker = marker_of(&task).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the launched task to run under the overrides its target \
                 named, got {task}"
            )
        });
        let target = TARGETS
            .iter()
            .find(|target| target.marker == marker)
            .unwrap_or_else(|| panic!("case {case:?}: no target carries the marker {marker:?}"));
        seen.push(target.marker);

        // The one member this suite varies: the platform the run was placed on, as the task
        // reports it.
        assert_eq!(
            task["platformVersion"].as_str(),
            Some(reported),
            "case {case:?}: expected the task of the {marker:?} target to report the platform \
             version the launch resolved, got {task}"
        );

        // And the member the twins differ in, which that platform decides nothing about.
        let interface = attached_interface(&emulator, case, &cluster, arn).await;
        let public_ip = public_ip_of(&emulator, case, &interface).await;
        assert_eq!(
            public_ip.is_some(),
            target.addressed,
            "case {case:?}: expected the interface {interface} of the {marker:?} target's task to \
             hold a public address: {}, got {public_ip:?}",
            target.addressed
        );
        if let Some(public_ip) = public_ip.as_deref() {
            assert_globally_routable(case, public_ip);
        }
    }
    seen.sort_unstable();
    let mut expected: Vec<&str> = TARGETS.iter().map(|target| target.marker).collect();
    expected.sort_unstable();
    assert_eq!(
        seen, expected,
        "case {case:?}: expected one launched task per target, each carrying its own marker"
    );
}

/// The resource a grant written over a FAMILY's revisions names: the revision ARN with its
/// revision number replaced by the wildcard, which is how a client scopes `ecs:RunTask` to the
/// family a target runs.
fn family_revisions(revision: &str) -> String {
    revision
        .rsplit_once(':')
        .map_or_else(|| revision.to_string(), |(stem, _)| format!("{stem}:*"))
}

/// A role called `name` trusting `principal`, carrying `statements` as its one inline policy
/// where a caller states any; answers the ARN IAM persisted.
async fn given_role(
    emulator: &Emulator,
    case: &str,
    name: &str,
    principal: &str,
    statements: &[Value],
) -> String {
    let trust = trust_policy(principal);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole answered {status}: {created}"
    );
    let arn =
        xml_text(&created, "Arn").unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"));
    if !statements.is_empty() {
        let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
        let (status, written) = iam(
            emulator,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "delivery"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy answered {status}: {written}"
        );
    }
    arn
}

/// The `TaskOverride` document a target's `Input` carries: the marker that says which target a
/// run was made from, as an environment pair of the revision's one container.
fn marker_overrides(marker: &str) -> Value {
    json!({
        "containerOverrides": [{
            "name": CONTAINER_NAME,
            "environment": [{ "name": MARKER_NAME, "value": marker }],
        }],
    })
}

/// The marker the overrides `task` runs under carry, which says which target launched it.
fn marker_of(task: &Value) -> Option<String> {
    task["overrides"]["containerOverrides"]
        .as_array()?
        .iter()
        .flat_map(|container| container["environment"].as_array().into_iter().flatten())
        .find(|pair| pair["name"] == json!(MARKER_NAME))
        .and_then(|pair| pair["value"].as_str().map(str::to_string))
}

/// The tasks of `cluster` the rule `rule` ran, in whichever status they are now: EventBridge
/// stamps `RunTask$startedBy` with the rule, and a task on its way out is one the run still
/// placed — what a row asserts about is whether the RUN was made.
async fn launched_by(emulator: &Emulator, case: &str, cluster: &str, rule: &str) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for desired_status in [None, Some("STOPPED")] {
        for arn in tasks_started_by(emulator, case, cluster, rule, desired_status).await {
            if !arns.contains(&arn) {
                arns.push(arn);
            }
        }
    }
    arns
}

/// [`launched_by`] read again until it holds `wanted` tasks or the budget runs out: a delivery is
/// made inside `PutEvents`, so the first read usually answers, and the loop is what keeps the
/// assertion about the run rather than about the host.
async fn launched_until(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    rule: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    let mut seen = launched_by(emulator, case, cluster, rule).await;
    while seen.len() < wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL_INTERVAL).await;
        seen = launched_by(emulator, case, cluster, rule).await;
    }
    seen
}

/// How many times a row that expects no launch looks for one: a delivery is made INSIDE
/// `PutEvents`, so a run that was made has already been made when that call answers and the
/// first look would see it; the looks after it are what keeps a late write from passing
/// unnoticed.
const LOOKS_FOR_AN_ABSENT_LAUNCH: usize = 20;

/// Assert that the rule `rule` launched nothing into `cluster`, looked for
/// [`LOOKS_FOR_AN_ABSENT_LAUNCH`] times.
async fn stays_empty(emulator: &Emulator, case: &str, cluster: &str, rule: &str) {
    for look in 0..LOOKS_FOR_AN_ABSENT_LAUNCH {
        let launched = launched_by(emulator, case, cluster, rule).await;
        assert!(
            launched.is_empty(),
            "case {case:?}: expected a platform no task can be placed on to launch nothing, got \
             {launched:?} at look {look}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
