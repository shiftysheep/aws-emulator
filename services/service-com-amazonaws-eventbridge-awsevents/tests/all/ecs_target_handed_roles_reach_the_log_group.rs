// SPDX-License-Identifier: CC0-1.0

//! What a client watching ONLY the log group sees of an Amazon ECS task target's launch, for
//! each set of roles the run HANDS Amazon ECS.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe in that cluster, acting as the role the target names — and that run
//! hands Amazon ECS the roles the task assumes, so it is made once the documents in force on that
//! role allow `ecs:RunTask` on the revision and `iam:PassRole` on EVERY role handed over ("to pass
//! a role to a service, a user must have permission to pass the role to the service"). WHICH roles
//! a revision declares decides only what the hand-over covers: once the run is made, the task is
//! brought up and its containers run the command the target's input overrode, and the `awslogs`
//! driver "sends container logs to Amazon CloudWatch Logs" — so the line that container wrote
//! reaches the group its configuration names, in a stream of that task's own, for a revision
//! declaring no task role, one declaring one, and one whose TARGET overrides the task role alike.
//!
//! What this suite adds over its siblings:
//! [`crate::ecs_target_pass_role_differential_logs`] reads the group for twin targets whose
//! revision declares an EXECUTION role alone, and
//! [`crate::ecs_target_public_address_under_a_handed_task_role`] drives a revision that declares a
//! TASK role while asserting where the launched task is reachable rather than what it wrote. The
//! case the recorded wiring builds — a revision whose containers assume a task role AND whose agent
//! acts as an execution role, read back through the LOG GROUP — is pinned by neither.
//!
//! Every value is read where a client of this pattern reads it: the group's own
//! `logs:FilterLogEvents`. Between the publication and the line this suite calls NEITHER Amazon ECS
//! nor EventBridge, because a client that waits for a task's output calls neither — so what carries
//! the launch from `RunTask` to the container's first line is the emulator's own clock rather than
//! a later call of this suite's.
//!
//! The rows differ along what the rule generalises over: which roles the run HANDS over — the
//! execution role every Fargate revision with an `awslogs` driver declares ("Fargate requires task
//! definition to have execution role ARN to support log driver awslogs"), the task role the
//! revision declares beside it, and the task role the TARGET's own input overrides it with — and so
//! how many `iam:PassRole` grants the invocation role needs.

use std::time::Instant;

use serde_json::{json, Value};

use crate::ecs_target_pass_role_differential_logs::{
    family_arn, given_execution_role, given_target_role, pass_role_grant, put_role_policy,
    run_task_grant,
};
use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    ecs_ok, emulator, events, given_cluster, given_rule, invocations, Emulator, DETAIL_TYPE,
    ECS_IMAGE, POLL_INTERVAL, REGION, SOURCE, TASK_LAUNCH_BUDGET,
};

/// The cluster every row's target runs its task in, and the rule they all hang off.
const CLUSTER: &str = "handed-roles-to-the-group";
const RULE: &str = "ecs-handed-roles-to-the-group";

/// The container every revision below declares, which each target's input overrides.
const CONTAINER: &str = "work";

/// The `awslogs-stream-prefix` every configuration names: with the container's name and the
/// task's id it is the stream the driver delivers into, so a stream a line arrived in begins
/// with it.
const STREAM_PREFIX: &str = "proof";

/// ONE row: a revision declaring its own set of roles, the group its container delivers into,
/// and the marker its overridden command echoes.
struct Row {
    case: &'static str,
    /// `Target$Id`, this row's own target within the shared rule.
    target_id: &'static str,
    /// The family its revision is registered under.
    family: &'static str,
    /// The log group its container's `awslogs` configuration names.
    group: &'static str,
    /// The marker its command echoes, which is what the line in that group is read by.
    marker: &'static str,
    /// The name IAM holds its invocation role under.
    role_name: &'static str,
    /// Whether its revision declares `taskRoleArn` — the role its containers assume.
    declares_task_role: bool,
    /// Whether its target's own `Input` names a `taskRoleArn`, which is the role the run hands
    /// over instead of the revision's.
    overrides_task_role: bool,
}

/// The three sets of roles a run of a Fargate revision hands over.
const ROWS: &[Row] = &[
    Row {
        case: "a revision declaring the execution role alone",
        target_id: "execution-only",
        family: "ebecs-handed-execution",
        group: "/ecs/handed-execution",
        marker: "handed-execution",
        role_name: "events-ecs-handed-execution",
        declares_task_role: false,
        overrides_task_role: false,
    },
    Row {
        case: "a revision declaring a task role beside it",
        target_id: "revision-task-role",
        family: "ebecs-handed-task",
        group: "/ecs/handed-task",
        marker: "handed-task",
        role_name: "events-ecs-handed-task",
        declares_task_role: true,
        overrides_task_role: false,
    },
    Row {
        case: "a target overriding the task role the revision declares",
        target_id: "overridden-task-role",
        family: "ebecs-handed-overridden",
        group: "/ecs/handed-overridden",
        marker: "handed-overridden",
        role_name: "events-ecs-handed-overridden",
        declares_task_role: true,
        overrides_task_role: true,
    },
];

/// One Fargate revision of `row`'s family whose single container delivers its own output through
/// the `awslogs` driver into that row's group; answers the ARN it was registered under.
///
/// The revision declares NO command: what the container runs is the override the target hands
/// over, which is what carries this row's marker into the line the group then holds.
async fn given_revision(
    emulator: &Emulator,
    row: &Row,
    execution_role: &str,
    task_role: &str,
) -> String {
    let mut request = json!({
        "family": row.family,
        "executionRoleArn": execution_role,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        "cpu": "256",
        "memory": "512",
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": ECS_IMAGE,
            "essential": true,
            "logConfiguration": {
                "logDriver": "awslogs",
                "options": {
                    "awslogs-group": row.group,
                    "awslogs-region": REGION,
                    "awslogs-stream-prefix": STREAM_PREFIX,
                },
            },
        }],
    });
    if row.declares_task_role {
        request["taskRoleArn"] = json!(task_role);
    }
    let registered = ecs_ok(emulator, row.case, "RegisterTaskDefinition", &request).await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {}: no taskDefinitionArn in {registered}", row.case))
        .to_string()
}

/// The target `row` writes: its own revision, its own invocation role, the shared cluster and
/// network, and the constant `Input` that overrides the container's command — the input form the
/// recorded wiring uses, read as the run's `overrides`.
fn target(
    row: &Row,
    cluster_arn: &str,
    revision: &str,
    role: &str,
    subnet: &str,
    overridden_task_role: &str,
) -> Value {
    let mut input = json!({
        "containerOverrides": [{
            "name": CONTAINER,
            "command": ["sh", "-c", format!("echo {}", row.marker)],
        }],
    });
    if row.overrides_task_role {
        input["taskRoleArn"] = json!(overridden_task_role);
    }
    json!({
        "Id": row.target_id,
        "Arn": cluster_arn,
        "RoleArn": role,
        "Input": input.to_string(),
        "EcsParameters": {
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": {
                "awsvpcConfiguration": {
                    "Subnets": [subnet],
                    // The address the task's own interface holds, which is what lets the
                    // placement reach the registry its container's image is held in.
                    "AssignPublicIp": "ENABLED",
                },
            },
        },
    })
}

/// Every event `row`'s group holds, as `(stream, message)` pairs, read the way a consumer of that
/// group reads it.
async fn group_lines(emulator: &Emulator, row: &Row) -> Vec<(String, String)> {
    let (status, body) = logs(
        emulator,
        "FilterLogEvents",
        &json!({ "logGroupName": row.group }),
    )
    .await;
    if status != 200 {
        // The group holds no stream until a container's driver opens one, which is the poll's
        // own business rather than a failure of this read.
        return Vec::new();
    }
    body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| {
            Some((
                event["logStreamName"].as_str()?.to_string(),
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Look again until `row`'s group carries a line whose message is EXACTLY its marker, and answer
/// the stream it arrived in.
///
/// The wait is for the CONDITION — the launch, the container's start and the driver's delivery are
/// all owed by the clock — and the budget is generous: what is asserted is that the line arrives,
/// never how fast this host runs. Nothing but the GROUP is read while it waits.
async fn delivered_stream(emulator: &Emulator, row: &Row) -> String {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let lines = group_lines(emulator, row).await;
        if let Some((stream, _)) = lines.iter().find(|(_, message)| message == row.marker) {
            return stream.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected a line {:?} in {} within {TASK_LAUNCH_BUDGET:?}, got {lines:?}; \
             EventBridge recorded {:?}",
            row.case,
            row.marker,
            row.group,
            invocations(emulator)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Publish the one event every target of the rule matches.
async fn publish_event(emulator: &Emulator) {
    let (status, body) = events(
        emulator,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "launch": "now" }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(status, 200, "PutEvents answered {status} {body}");
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "PutEvents reported a failed entry: {body}"
    );
}

#[tokio::test]
async fn every_set_of_handed_roles_still_reaches_the_configured_log_group() {
    let emulator = emulator();
    let setup = "the estate every row shares";
    let subnet = given_routed_subnet(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    // The two roles a run may hand over, each trusting the service Amazon ECS assumes a task's
    // roles as.
    let execution_role = given_execution_role(&emulator, "ecs-handed-execution-role").await;
    let task_role = given_execution_role(&emulator, "ecs-handed-task-role").await;
    // And the task role a target overrides the revision's with, which is the one such a run hands
    // over in its place.
    let overridden_task_role = given_execution_role(&emulator, "ecs-handed-overridden-role").await;

    let mut targets: Vec<Value> = Vec::new();
    for row in ROWS {
        let (status, created) = logs(
            &emulator,
            "CreateLogGroup",
            &json!({ "logGroupName": row.group }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateLogGroup answered {status}: {created}",
            row.case
        );
        let revision = given_revision(&emulator, row, &execution_role, &task_role).await;
        // The invocation role: the run on every revision of that family, the hand-over of the
        // execution role every such revision declares, and the hand-over of whichever task role
        // the run gives Amazon ECS — and of nothing else.
        let role = given_target_role(&emulator, row.role_name).await;
        put_role_policy(
            &emulator,
            row.role_name,
            "run",
            &run_task_grant(&family_arn(&revision), &cluster),
        )
        .await;
        put_role_policy(
            &emulator,
            row.role_name,
            "pass-execution",
            &pass_role_grant(&execution_role),
        )
        .await;
        if row.overrides_task_role {
            put_role_policy(
                &emulator,
                row.role_name,
                "pass-task",
                &pass_role_grant(&overridden_task_role),
            )
            .await;
        } else if row.declares_task_role {
            put_role_policy(
                &emulator,
                row.role_name,
                "pass-task",
                &pass_role_grant(&task_role),
            )
            .await;
        }
        targets.push(target(
            row,
            &cluster,
            &revision,
            &role,
            &subnet,
            &overridden_task_role,
        ));
    }
    given_rule(&emulator, RULE, json!(targets)).await;

    // ONE event, matched by the rule all three targets hang off.
    publish_event(&emulator).await;

    // Each row's own container wrote its own marker into its own group, in a stream the driver
    // named from the prefix its configuration gave — and no two rows share a stream, because no
    // two rows share a task.
    let mut streams: Vec<String> = Vec::new();
    for row in ROWS {
        let stream = delivered_stream(&emulator, row).await;
        assert!(
            stream.starts_with(&format!("{STREAM_PREFIX}/{CONTAINER}/")),
            "case {:?}: expected the line in a stream the driver named \
             {STREAM_PREFIX}/{CONTAINER}/<task id>, got {stream:?}",
            row.case
        );
        assert!(
            !streams.contains(&stream),
            "case {:?}: each row's own task has its own stream, got {stream:?} twice",
            row.case
        );
        streams.push(stream);
    }
}
