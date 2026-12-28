// SPDX-License-Identifier: CC0-1.0

//! HOW MANY tasks ONE delivery to an Amazon ECS task target runs, read where a client reads a
//! launch: the CloudWatch Logs group the launched containers deliver into.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe in that cluster, acting as the role the target names — which hands
//! Amazon ECS the roles that task assumes, so the invocation needs `iam:PassRole` on each of them
//! beside `ecs:RunTask` on the revision ("to pass a role to a service, a user must have permission
//! to pass the role to the service"), and that question is answered at every delivery. HOW MANY
//! tasks the delivery then runs is that same parameter block's own count —
//! `EcsParameters$TaskCount` is "the number of tasks to create based on `TaskDefinition`. The
//! default is 1" — so a permitted target launches exactly that many tasks for EVERY matching
//! event, each a task of its own whose container's `awslogs` driver delivers that container's line
//! into a stream of that task's own, while a target whose role may not hand the roles over
//! launches NONE of them, whatever count it asked for; granting exactly that permission launches
//! the full count for the next event, and never for the events published before it.
//!
//! What this suite adds over its siblings: `ecs_target_pass_role_differential_logs` and
//! `ecs_targets_sharing_one_invocation_role` read the group for targets that each ask for ONE
//! task, and `ecs_target_launched_tasks_are_found_by_the_rules_stamp` varies the count while
//! reading Amazon ECS's own listing rather than the container output. The count's effect on what
//! a client watching only the LOG GROUP sees — one stream per launched task, and none at all for
//! the target that may not hand the roles over however many it asked for — is pinned by neither.
//!
//! Every service the rule reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs — is mounted
//! beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value
//! asserted is read back through the owning service's own API.
//!
//! The rows differ along what the rule generalises over: the count the target's parameter block
//! asks for — absent, so the modelled default, and a count above it — and whether the role that
//! count is launched under may hand the run's roles over at all.

use std::collections::BTreeSet;
use std::time::Instant;

use serde_json::{json, Value};

use crate::ecs_target_pass_role_differential_logs::{
    family_arn, given_execution_role, given_target_role, overridden_commands, pass_role_grant,
    put_role_policy, run_task_grant,
};
use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    described, ecs_ok, emulator, events, given_cluster, given_rule, invocations, tasks_started_by,
    Emulator, DETAIL_TYPE, ECS_IMAGE, POLL_INTERVAL, REGION, SOURCE, TASK_LAUNCH_BUDGET,
};

/// The estate every target below stands on: the cluster they run in, the family they run, its one
/// container, and the group that container's driver delivers into.
const CLUSTER: &str = "task-count-launches";
const FAMILY: &str = "ebecs-task-count-launches";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/task-count-launches";

/// The `awslogs-stream-prefix` the container's configuration names, which with the container's
/// name and the task's id is the stream the driver delivers into — so one stream belongs to one
/// task.
const STREAM_PREFIX: &str = "proof";

/// The rule every target hangs off, and the task execution role the revision declares, which is
/// the role each run hands Amazon ECS.
const RULE: &str = "ecs-task-count-launches";
const EXECUTION_ROLE: &str = "ecs-task-count-launches-execution";

/// The events published while the gated target's role still lacks the hand-over grant.
const PRE_GRANT_TOKENS: &[&str] = &["t1", "t2"];

/// The event published after it is written.
const POST_GRANT_TOKEN: &str = "t3";

/// One row: ONE target of the rule, told apart by the marker its rendered command echoes.
struct Row {
    case: &'static str,
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// The name IAM holds this target's invocation role under.
    role_name: &'static str,
    /// The marker its command echoes, which is what a line in the group is read by.
    marker: &'static str,
    /// `EcsParameters$TaskCount` this target asks for, and `None` for a target whose parameter
    /// block carries no count at all.
    task_count: Option<i64>,
    /// How many tasks one delivery to it launches once its role may make the run: the count it
    /// asked for, or the modelled default for a target that asked for none.
    launched: usize,
    /// Whether its role carries `iam:PassRole` on the execution role from the start.
    passes_roles: bool,
}

/// The three targets: two permitted ones differing only in the count they ask for, and a twin of
/// the larger one whose role may not hand the execution role over.
const ROWS: &[Row] = &[
    Row {
        case: "a target whose parameter block carries no count at all",
        target_id: "default-count",
        role_name: "events-ecs-task-count-default",
        marker: "count-default",
        task_count: None,
        launched: 1,
        passes_roles: true,
    },
    Row {
        case: "a target asking for three tasks",
        target_id: "three",
        role_name: "events-ecs-task-count-three",
        marker: "count-three",
        task_count: Some(3),
        launched: 3,
        passes_roles: true,
    },
    Row {
        case: "its twin asking for three, whose role may not hand the execution role over",
        target_id: "gated-three",
        role_name: "events-ecs-task-count-gated",
        marker: "count-gated",
        task_count: Some(3),
        launched: 3,
        passes_roles: false,
    },
];

/// One `awsvpc`/Fargate revision whose single container delivers its own output through the
/// `awslogs` driver into [`GROUP`]; answers the ARN it was registered under.
///
/// The revision declares NO command: what each container runs is the override its own target hands
/// over, which is what carries the delivered event's token into the line the group then holds.
async fn given_logging_revision(emulator: &Emulator, execution_role: &str) -> String {
    let registered = ecs_ok(
        emulator,
        "setup",
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": ECS_IMAGE,
                "essential": true,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no taskDefinitionArn in {registered}"))
        .to_string()
}

/// The target one row writes: the shared cluster, revision and network, its own role and count,
/// and the transformer that renders its own marker and the event's token into the container's
/// command.
fn target(row: &Row, cluster_arn: &str, revision: &str, role: &str, subnet: &str) -> Value {
    let mut parameters = json!({
        "TaskDefinitionArn": revision,
        "LaunchType": "FARGATE",
        "NetworkConfiguration": {
            "awsvpcConfiguration": {
                "Subnets": [subnet],
                // The address the task's own interface holds, which is what lets the placement
                // reach the registry its container's image is held in.
                "AssignPublicIp": "ENABLED",
            },
        },
    });
    if let Some(count) = row.task_count {
        parameters["TaskCount"] = json!(count);
    }
    json!({
        "Id": row.target_id,
        "Arn": cluster_arn,
        "RoleArn": role,
        "InputTransformer": {
            "InputPathsMap": { "token": "$.detail.token" },
            "InputTemplate": json!({
                "containerOverrides": [{
                    "name": CONTAINER,
                    "command": ["sh", "-c", format!("echo {}-<token>", row.marker)],
                }],
            })
            .to_string(),
        },
        "EcsParameters": parameters,
    })
}

/// The line every task a target launched for the event carrying `token` writes.
fn proof_line(row: &Row, token: &str) -> String {
    format!("{}-{token}", row.marker)
}

/// The command a target's transformer renders for the event carrying `token`.
fn rendered_command(row: &Row, token: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("echo {}", proof_line(row, token)),
    ]
}

/// The command every task a target launched for the tokens `tokens` carries, one entry per task.
fn rendered_commands(row: &Row, tokens: &[&str]) -> Vec<Vec<String>> {
    let mut wanted: Vec<Vec<String>> = tokens
        .iter()
        .flat_map(|token| (0..row.launched).map(move |_| rendered_command(row, token)))
        .collect();
    wanted.sort();
    wanted
}

/// Publish one matching event carrying `token`.
async fn publish_token(emulator: &Emulator, token: &str) {
    let (status, body) = events(
        emulator,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "token": token }).to_string(),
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

/// Every event the group holds, as `(stream, message)` pairs — read the way a consumer of the
/// group reads it.
async fn group_lines(emulator: &Emulator) -> Vec<(String, String)> {
    let (status, body) = logs(emulator, "FilterLogEvents", &json!({ "logGroupName": GROUP })).await;
    if status != 200 {
        // The group holds no stream until a container's driver opens one, which is the poll's own
        // business rather than a failure of this read.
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

/// The streams the lines whose message is EXACTLY `wanted` arrived in, looked for again until
/// there are at least `count` of them.
///
/// The wait is for the CONDITION — the launch, each container's start and the driver's delivery
/// are all owed by the clock — and the budget is generous: what is asserted is that the lines
/// arrive, never how fast this host runs.
async fn delivered_streams(
    emulator: &Emulator,
    case: &str,
    wanted: &str,
    count: usize,
) -> Vec<String> {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let lines = group_lines(emulator).await;
        let streams: Vec<String> = lines
            .iter()
            .filter(|(_, message)| message == wanted)
            .map(|(stream, _)| stream.clone())
            .collect();
        if streams.len() >= count {
            return streams;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {count} line(s) {wanted:?} in {GROUP} within \
             {TASK_LAUNCH_BUDGET:?}, got {streams:?} of {lines:?}; EventBridge recorded {:?}",
            invocations(emulator)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every task this rule's deliveries placed in `cluster`, described — across both desired
/// statuses, because a container that echoes one line has ended by the time a reader looks, and a
/// task that RAN is still a task the rule launched.
async fn placed_tasks(emulator: &Emulator, case: &str, cluster: &str) -> Vec<Value> {
    let mut tasks: Vec<Value> = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let arns = tasks_started_by(emulator, case, cluster, RULE, Some(desired)).await;
        if arns.is_empty() {
            continue;
        }
        tasks.extend(described(emulator, case, cluster, &arns).await);
    }
    tasks
}

/// Whether `task` was launched by the target of `row`, which its own rendered command says.
fn launched_by(row: &Row, task: &Value) -> bool {
    overridden_commands(task)
        .iter()
        .flatten()
        .any(|word| word.contains(row.marker))
}

/// The commands the tasks of `tasks` that `row`'s target launched carry, one entry per task.
fn launched_commands(row: &Row, tasks: &[Value]) -> Vec<Vec<String>> {
    let mut launched: Vec<Vec<String>> = tasks
        .iter()
        .filter(|task| launched_by(row, task))
        .flat_map(overridden_commands)
        .collect();
    launched.sort();
    launched
}

#[tokio::test]
async fn the_task_count_decides_how_many_tasks_one_event_launches() {
    let emulator = emulator();
    let setup = "the estate every target shares";
    let subnet = given_routed_subnet(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    let (status, created) = logs(
        &emulator,
        "CreateLogGroup",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateLogGroup answered {status}: {created}"
    );
    let execution_role = given_execution_role(&emulator, EXECUTION_ROLE).await;
    let revision = given_logging_revision(&emulator, &execution_role).await;
    let run_grant = run_task_grant(&family_arn(&revision), &cluster);
    let pass_grant = pass_role_grant(&execution_role);

    // Every role may make the run; they differ only in whether the hand-over grant stands on them.
    let mut roles: Vec<String> = Vec::new();
    for row in ROWS {
        roles.push(given_target_role(&emulator, row.role_name).await);
        put_role_policy(&emulator, row.role_name, "run", &run_grant).await;
        if row.passes_roles {
            put_role_policy(&emulator, row.role_name, "pass", &pass_grant).await;
        }
    }
    let targets: Vec<Value> = ROWS
        .iter()
        .zip(roles.iter())
        .map(|(row, role)| target(row, &cluster, &revision, role, &subnet))
        .collect();
    given_rule(&emulator, RULE, json!(targets)).await;

    // Each permitted target launches exactly the count it asked for, for EVERY matching event, and
    // each of those tasks writes its own line into a stream of its own.
    let mut streams: BTreeSet<String> = BTreeSet::new();
    let mut delivered_lines = 0usize;
    for token in PRE_GRANT_TOKENS {
        publish_token(&emulator, token).await;
        for row in ROWS.iter().filter(|row| row.passes_roles) {
            let arrived =
                delivered_streams(&emulator, row.case, &proof_line(row, token), row.launched).await;
            assert_eq!(
                arrived.len(),
                row.launched,
                "case {:?}: the event {token:?} must launch exactly {} task(s), so exactly that \
                 many lines {:?} reach {GROUP}, got {arrived:?}",
                row.case,
                row.launched,
                proof_line(row, token)
            );
            delivered_lines += arrived.len();
            streams.extend(arrived);
            assert_eq!(
                streams.len(),
                delivered_lines,
                "case {:?}: every launched task delivers into a stream of its own, so {} line(s) \
                 so far occupy that many streams, got {streams:?}",
                row.case,
                delivered_lines
            );
        }
    }

    // The gated target launched nothing at all for either event — no line of its marker, and no
    // task — however many tasks its own parameter block asked for.
    let gated = ROWS
        .iter()
        .find(|row| !row.passes_roles)
        .expect("one row holds the target whose role may not hand the execution role over");
    let lines = group_lines(&emulator).await;
    assert!(
        !lines
            .iter()
            .any(|(_, message)| message.contains(gated.marker)),
        "case {:?}: no line of {:?} may reach {GROUP} before the grant, got {lines:?}; EventBridge \
         recorded {:?}",
        gated.case,
        gated.marker,
        invocations(&emulator)
    );
    let before = placed_tasks(&emulator, gated.case, &cluster).await;
    let gated_before = launched_commands(gated, &before);
    assert!(
        gated_before.is_empty(),
        "case {:?}: no task of the {} it asked for may be placed before the grant, got \
         {gated_before:?}; EventBridge recorded {:?}",
        gated.case,
        gated.launched,
        invocations(&emulator)
    );

    // And Amazon ECS holds exactly the tasks the permitted counts account for, each carrying the
    // command its own target's transformer rendered for the event it was launched for.
    for row in ROWS.iter().filter(|row| row.passes_roles) {
        assert_eq!(
            launched_commands(row, &before),
            rendered_commands(row, PRE_GRANT_TOKENS),
            "case {:?}: each of the {} event(s) must have launched {} task(s) for this target, \
             carrying the command its own transformer rendered; EventBridge recorded {:?}",
            row.case,
            PRE_GRANT_TOKENS.len(),
            row.launched,
            invocations(&emulator)
        );
    }

    // Granting exactly the missing statement makes the SAME target launch its whole count for the
    // next event, each task into a stream of its own.
    put_role_policy(&emulator, gated.role_name, "pass", &pass_grant).await;
    publish_token(&emulator, POST_GRANT_TOKEN).await;
    let repaired = delivered_streams(
        &emulator,
        gated.case,
        &proof_line(gated, POST_GRANT_TOKEN),
        gated.launched,
    )
    .await;
    assert_eq!(
        repaired.len(),
        gated.launched,
        "case {:?}: the event published after the grant must launch exactly {} task(s), got \
         {repaired:?}",
        gated.case,
        gated.launched
    );
    delivered_lines += repaired.len();
    streams.extend(repaired);
    assert_eq!(
        streams.len(),
        delivered_lines,
        "case {:?}: the repaired target's tasks deliver into streams of their own, got {streams:?}",
        gated.case
    );

    // Nothing is launched retroactively: the events published before the grant stay unlaunched for
    // that target, so exactly its post-grant count stands in Amazon ECS.
    let lines = group_lines(&emulator).await;
    for token in PRE_GRANT_TOKENS {
        let line = proof_line(gated, token);
        assert!(
            !lines.iter().any(|(_, message)| *message == line),
            "case {:?}: the event {token:?} was published before the grant, so no line {line:?} \
             may ever reach {GROUP}, got {lines:?}",
            gated.case
        );
    }
    let after = placed_tasks(&emulator, gated.case, &cluster).await;
    assert_eq!(
        launched_commands(gated, &after),
        rendered_commands(gated, &[POST_GRANT_TOKEN]),
        "case {:?}: exactly the post-grant event must have launched {} task(s) for this target; \
         EventBridge recorded {:?}",
        gated.case,
        gated.launched,
        invocations(&emulator)
    );
}
