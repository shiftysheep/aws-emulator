// SPDX-License-Identifier: CC0-1.0

//! TWO Amazon ECS task targets of ONE rule that name THE SAME invocation role, read where a
//! client reads a launch: the CloudWatch Logs group the launched tasks' containers deliver into.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe, acting as the role the target names ("the ARN of the IAM role to be
//! used for this target when the rule is triggered", `Target$RoleArn`) — which HANDS Amazon ECS
//! the roles that task assumes, so the invocation needs `iam:PassRole` on each of them besides
//! `ecs:RunTask` on the revision ("to pass a role to a service, a user must have permission to
//! pass the role to the service"). That decision is about the ROLE's documents and not about the
//! target naming it, and EVERY matching target of a matched rule is invoked. Therefore, while one
//! shared role lacks the hand-over grant, neither target launches anything; once it carries it,
//! every matching event launches ONE task per target, each running the command its own
//! `InputTransformer` rendered and each delivering its container's line into the configured group
//! in that task's OWN stream — so one grant repairs both targets at once, and only for the events
//! published after it.
//!
//! The sibling suites hold the other halves of the same decision: `ecs_target_pass_role_gate` how
//! the grant may be written, `ecs_target_pass_role_differential_logs` two targets with DIFFERENT
//! roles (one permitted, one not), `ecs_target_pass_role_in_force_at_each_delivery` that the
//! question is asked again per event, and `ecs_target_pass_role_delivery_accounting` what the
//! rule's counters report. This one holds the role-shaped half: the verdict follows the documents
//! on the role, so targets sharing a role answer alike, and a rule fans one event out to each of
//! them.
//!
//! Every service the rule reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs — is mounted
//! beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value
//! asserted is read back through the owning service's own API.
//!
//! The rows differ along what the rule generalises over: which target of the rule the launch
//! belongs to, with the documents in force on the one role they share taken through both of its
//! states and the deliveries after the grant taken over a series of events.

use std::collections::BTreeSet;
use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{InvocationOutcome, NO_PERMISSIONS};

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

/// The estate the two targets share: the cluster they run in, the family they run, its one
/// container, and the group that container's driver delivers into.
const CLUSTER: &str = "shared-invocation-role";
const FAMILY: &str = "ebecs-shared-invocation-role";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/shared-invocation-role";

/// The `awslogs-stream-prefix` the container's configuration names, which with the container's
/// name and the task's id is the stream the driver delivers into.
const STREAM_PREFIX: &str = "proof";

/// The rule both targets hang off, and the ONE role both of them name.
const RULE: &str = "ecs-shared-invocation-role";
const SHARED_ROLE: &str = "events-ecs-shared-invocation";

/// The task execution role the revision declares, which is the role each run hands Amazon ECS.
const EXECUTION_ROLE: &str = "ecs-shared-invocation-execution";

/// The events published after the grant is written, which the targets launch for.
const POST_GRANT_TOKENS: &[&str] = &["t2", "t3"];

/// The event published BEFORE it, which they launch nothing for.
const PRE_GRANT_TOKEN: &str = "t1";

/// One row: ONE target of the rule, told apart by the marker its rendered command echoes.
struct Row {
    case: &'static str,
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// The marker its command echoes, which is what a line in the group is read by.
    marker: &'static str,
}

/// The two targets: identical but for their id and the marker their own transformer renders —
/// the same cluster, the same revision, the same network, and the SAME `RoleArn`.
const ROWS: &[Row] = &[
    Row {
        case: "the first target of the rule",
        target_id: "first",
        marker: "proof-first",
    },
    Row {
        case: "the second target, naming the same role",
        target_id: "second",
        marker: "proof-second",
    },
];

/// One `awsvpc`/Fargate revision whose single container delivers its own output through the
/// `awslogs` driver into [`GROUP`]; answers the ARN it was registered under.
///
/// The revision declares NO command: what the container runs is the override each target hands
/// over, which is what carries the delivered event's own token into the line the group holds.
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

/// The target one row writes: the shared cluster, revision, network and role, and the transformer
/// that renders its own marker and the event's token into the container's command.
fn target(row: &Row, cluster_arn: &str, revision: &str, role: &str, subnet: &str) -> Value {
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
        "EcsParameters": {
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": {
                "awsvpcConfiguration": {
                    // The address the task's own interface holds, which is what lets the
                    // placement reach the registry its container's image is held in.
                    "Subnets": [subnet],
                    "AssignPublicIp": "ENABLED",
                },
            },
        },
    })
}

/// The line a target's container writes for the event carrying `token`.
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

/// Look again until the group carries a line whose message is EXACTLY `wanted`, and answer the
/// stream it arrived in.
///
/// The wait is for the CONDITION — the launch, the container's start and the driver's delivery
/// are all owed by the clock — and the budget is generous: what is asserted is that the line
/// arrives, never how fast this host runs.
async fn delivered_stream(emulator: &Emulator, case: &str, wanted: &str) -> String {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let lines = group_lines(emulator).await;
        if let Some((stream, _)) = lines.iter().find(|(_, message)| message == wanted) {
            return stream.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a line {wanted:?} in {GROUP} within \
             {TASK_LAUNCH_BUDGET:?}, got {lines:?}; EventBridge recorded {:?}",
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

/// What EventBridge recorded for this rule's deliveries, read again until it holds at least
/// `wanted` of them or the budget runs out.
async fn recorded_outcomes(emulator: &Emulator, wanted: usize) -> Vec<InvocationOutcome> {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let outcomes: Vec<InvocationOutcome> = invocations(emulator)
            .into_iter()
            .filter(|(rule, _, _)| rule == RULE)
            .map(|(_, _, outcome)| outcome)
            .collect();
        if outcomes.len() >= wanted || Instant::now() >= deadline {
            return outcomes;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn one_shared_role_decides_every_ecs_target_that_names_it() {
    let emulator = emulator();
    let setup = "the estate both targets share";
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

    // ONE role, named by BOTH targets, allowed to make the run but not yet to hand the execution
    // role over.
    let role = given_target_role(&emulator, SHARED_ROLE).await;
    put_role_policy(
        &emulator,
        SHARED_ROLE,
        "run",
        &run_task_grant(&family_arn(&revision), &cluster),
    )
    .await;
    let targets: Vec<Value> = ROWS
        .iter()
        .map(|row| target(row, &cluster, &revision, &role, &subnet))
        .collect();
    given_rule(&emulator, RULE, json!(targets)).await;

    // While the shared role lacks the hand-over grant, EVERY target naming it launches nothing:
    // the rule still invokes both, and both invocations are refused for want of a permission.
    publish_token(&emulator, PRE_GRANT_TOKEN).await;
    let refused = recorded_outcomes(&emulator, ROWS.len()).await;
    assert_eq!(
        refused.len(),
        ROWS.len(),
        "case {RULE:?}: each matching target must be invoked once per event, got {refused:?}"
    );
    for outcome in &refused {
        match outcome {
            InvocationOutcome::Failed { code, .. } => assert_eq!(
                code, NO_PERMISSIONS,
                "case {RULE:?}: a delivery the shared role may not hand the execution role over \
                 for is refused as a permission, got {outcome:?}"
            ),
            other => panic!(
                "case {RULE:?}: expected every delivery to be refused before the grant, got \
                 {other:?}"
            ),
        }
    }
    let before = placed_tasks(&emulator, "before the grant", &cluster).await;
    assert!(
        before.is_empty(),
        "case {RULE:?}: no task may be placed for a target whose role may not hand the execution \
         role over, got {before:?}"
    );
    let lines = group_lines(&emulator).await;
    assert!(
        lines.is_empty(),
        "case {RULE:?}: no container line may reach {GROUP} before the grant, got {lines:?}"
    );

    // The ONE grant repairs BOTH targets: every event published after it launches one task per
    // target, each delivering its own rendered line in its own stream.
    put_role_policy(
        &emulator,
        SHARED_ROLE,
        "pass",
        &pass_role_grant(&execution_role),
    )
    .await;
    let mut streams: Vec<String> = Vec::new();
    for token in POST_GRANT_TOKENS {
        publish_token(&emulator, token).await;
        for row in ROWS {
            streams.push(delivered_stream(&emulator, row.case, &proof_line(row, token)).await);
        }
    }
    let distinct: BTreeSet<&String> = streams.iter().collect();
    assert_eq!(
        distinct.len(),
        streams.len(),
        "case {RULE:?}: each delivery launches its own task, so each line arrives in that task's \
         own stream, got {streams:?}"
    );

    // Each target's tasks carry the command ITS own transformer rendered, for exactly the events
    // published after the grant: nothing is launched retroactively for the one before it.
    let after = placed_tasks(&emulator, "after the grant", &cluster).await;
    for row in ROWS {
        let mut launched: Vec<Vec<String>> = after
            .iter()
            .filter(|task| launched_by(row, task))
            .flat_map(overridden_commands)
            .collect();
        launched.sort();
        let mut wanted: Vec<Vec<String>> = POST_GRANT_TOKENS
            .iter()
            .map(|token| rendered_command(row, token))
            .collect();
        wanted.sort();
        assert_eq!(
            launched,
            wanted,
            "case {:?}: exactly the events published after the grant must have launched one task \
             each for this target, carrying the command its own transformer rendered; EventBridge \
             recorded {:?}",
            row.case,
            invocations(&emulator)
        );
    }
}
