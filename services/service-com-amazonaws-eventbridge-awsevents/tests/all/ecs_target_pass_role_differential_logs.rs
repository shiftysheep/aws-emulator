// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` DIFFERENTIAL of two AMAZON ECS TASK TARGETS of ONE rule, read where a
//! client reads it: the CloudWatch Logs group the launched task's container delivers into.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe, acting as the role the target names — which HANDS Amazon ECS the
//! roles that task assumes, so the invocation needs `iam:PassRole` on each of them besides
//! `ecs:RunTask` on the revision ("to pass a role to a service, a user must have permission to
//! pass the role to the service"). Therefore, for every matching event: a target whose role
//! carries both grants launches ONE task, whose container runs the command the target's
//! `InputTransformer` rendered and whose `awslogs` driver "sends container logs to Amazon
//! CloudWatch Logs" — one event per line, as the container wrote it, in that task's OWN stream,
//! so two deliveries occupy two streams — while an otherwise identical target whose role lacks
//! the hand-over grant launches nothing at all, leaving neither a task nor a line; and granting
//! exactly that permission makes the same target launch for the NEXT event, never for the events
//! published before the grant.
//!
//! The suite lives in this crate because the rule is EventBridge's own dispatch decision, and
//! every service it reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs — is mounted
//! beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value
//! asserted is read back through the owning service's own API.
//!
//! The rows differ along what the rule generalises over: whether the target's role carries the
//! hand-over grant, which decides whether its own marker ever reaches the group — and, for the
//! repaired target, that the same role answers differently once the grant is written.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    described, ecs_ok, emulator, events, given_cluster, given_rule, iam, invocations, trust_policy,
    xml_text, Emulator, DETAIL_TYPE, POLL_INTERVAL, REGION, SOURCE, TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition keys Amazon ECS and IAM publish for those two actions: the cluster a run places
/// its task in, and the service a role is handed to.
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principal Amazon ECS assumes a task's roles as.
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The managed policy AWS publishes for a task execution role, which is how the
/// `logs:CreateLogStream` / `logs:PutLogEvents` the `awslogs` driver is initialised with are
/// granted.
const EXECUTION_ROLE_POLICY_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The estate the differential stands on: the cluster both targets run in, the family they run,
/// its one container, and the group that container's driver delivers into.
const CLUSTER: &str = "passrole-differential";
const FAMILY: &str = "ebecs-passrole-differential";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/passrole-differential";

/// The `awslogs-stream-prefix` the container's configuration names, which with the container's
/// name and the task's id is the stream the driver delivers into.
const STREAM_PREFIX: &str = "proof";

/// The image that container starts from: a release of the public gallery's `busybox`, whose
/// shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// One row: ONE target of the rule, told apart by the marker its rendered command echoes.
struct Row {
    case: &'static str,
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// The name IAM holds this target's role under.
    role_name: &'static str,
    /// The marker its command echoes, which is what a line in the group is read by.
    marker: &'static str,
    /// Whether its role carries `iam:PassRole` on the execution role from the start.
    passes_roles: bool,
}

/// The two targets: one permitted to hand the execution role over and one not, identical in
/// everything else — the same cluster, the same revision, the same network, the same
/// transformer shape.
const ROWS: &[Row] = &[
    Row {
        case: "the control target, whose role may hand the execution role over",
        target_id: "good",
        role_name: "events-ecs-passrole-good",
        marker: "proof-good",
        passes_roles: true,
    },
    Row {
        case: "its twin, whose role may not",
        target_id: "bad",
        role_name: "events-ecs-passrole-bad",
        marker: "proof-bad",
        passes_roles: false,
    },
];

/// The rule both targets hang off.
const RULE: &str = "ecs-passrole-differential";

/// The document allowing the RUN itself: `ecs:RunTask` on every revision of the family, scoped
/// to the one cluster the run places into.
///
/// `pub(crate)` because the sibling suite that reads the same hand-over decision for TWO targets
/// sharing ONE role (`ecs_targets_sharing_one_invocation_role`) writes exactly these documents on
/// the role it reads it for, and one spelling of each serves them both.
pub(crate) fn run_task_grant(family_arn: &str, cluster_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [RUN_TASK_ACTION],
            "Resource": format!("{family_arn}:*"),
            "Condition": { "ArnEquals": { CLUSTER_CONDITION_KEY: cluster_arn } },
        }],
    })
    .to_string()
}

/// The document allowing the HAND-OVER: `iam:PassRole` on the execution role, scoped to the
/// service the run hands it to.
///
/// `pub(crate)` for the reason [`run_task_grant`] gives.
pub(crate) fn pass_role_grant(execution_role_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [PASS_ROLE_ACTION],
            "Resource": execution_role_arn,
            "Condition": {
                "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL },
            },
        }],
    })
    .to_string()
}

/// Write one inline document onto a role.
pub(crate) async fn put_role_policy(
    emulator: &Emulator,
    role_name: &str,
    name: &str,
    document: &str,
) {
    let (status, written) = iam(
        emulator,
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", name),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: PutRolePolicy answered {status}: {written}"
    );
}

/// The task execution role every launch below names, carrying AWS's own managed policy for the
/// purpose; answers the ARN IAM minted for it.
pub(crate) async fn given_execution_role(emulator: &Emulator, name: &str) -> String {
    let document = trust_policy(TASKS_SERVICE_PRINCIPAL);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &document)],
    )
    .await;
    assert_eq!(status, 200, "setup: CreateRole answered {status}: {created}");
    let arn = xml_text(&created, "Arn").unwrap_or_else(|| panic!("setup: no Arn in {created}"));
    let (status, attached) = iam(
        emulator,
        "AttachRolePolicy",
        &[("RoleName", name), ("PolicyArn", EXECUTION_ROLE_POLICY_ARN)],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: AttachRolePolicy answered {status}: {attached}"
    );
    arn
}

/// A role trusting `events.amazonaws.com` with no document of its own yet; answers its ARN.
pub(crate) async fn given_target_role(emulator: &Emulator, name: &str) -> String {
    let document = trust_policy(SERVICE_PRINCIPAL);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &document)],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole {name} answered {status}: {created}"
    );
    xml_text(&created, "Arn").unwrap_or_else(|| panic!("setup: no Arn in {created}"))
}

/// One `awsvpc`/Fargate revision whose single container delivers its own output through the
/// `awslogs` driver into [`GROUP`]; answers the ARN it was registered under.
///
/// The revision declares NO command: what the container runs is the override each target hands
/// over, which is what carries a rendered event value into the line the group then holds.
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
                "image": IMAGE,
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

/// The ARN of the FAMILY one revision ARN belongs to: the revision ARN without its revision
/// number, which is what a grant scoped to every revision of the family names.
pub(crate) fn family_arn(revision_arn: &str) -> String {
    revision_arn
        .rsplit_once(':')
        .map(|(family, _)| family.to_string())
        .unwrap_or_else(|| revision_arn.to_string())
}

/// The target one row writes: the shared cluster, revision and network, its own role, and the
/// transformer that renders its own marker and the event's token into the container's command.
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
                    "Subnets": [subnet],
                    // The address the task's own interface holds, which is what lets the
                    // placement reach the registry its container's image is held in.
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
/// group reads it, with `filter_pattern` narrowing the scan when one is given.
async fn group_lines(emulator: &Emulator, filter_pattern: Option<&str>) -> Vec<(String, String)> {
    let mut request = json!({ "logGroupName": GROUP });
    if let Some(pattern) = filter_pattern {
        request["filterPattern"] = json!(pattern);
    }
    let (status, body) = logs(emulator, "FilterLogEvents", &request).await;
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
        let lines = group_lines(emulator, None).await;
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

/// Every task the cluster holds, described — across both desired statuses, because a container
/// that echoes one line has ended by the time a reader looks, and a task that RAN is still a
/// task the rule launched.
async fn placed_tasks(emulator: &Emulator, case: &str, cluster: &str) -> Vec<Value> {
    let mut tasks: Vec<Value> = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let listed = ecs_ok(
            emulator,
            case,
            "ListTasks",
            &json!({ "cluster": cluster, "desiredStatus": desired }),
        )
        .await;
        let arns: Vec<String> = listed["taskArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        if arns.is_empty() {
            continue;
        }
        tasks.extend(described(emulator, case, cluster, &arns).await);
    }
    tasks
}

/// The commands one task's container overrides carry, one list per overridden container.
pub(crate) fn overridden_commands(task: &Value) -> Vec<Vec<String>> {
    task["overrides"]["containerOverrides"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            entry["command"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|word| word.as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// Whether `task` was launched by the target of `row`, which its own rendered command says.
fn launched_by(row: &Row, task: &Value) -> bool {
    overridden_commands(task)
        .iter()
        .flatten()
        .any(|word| word.contains(row.marker))
}

#[tokio::test]
async fn the_pass_role_grant_decides_which_ecs_target_logs_its_launched_task() {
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
    let execution_role = given_execution_role(&emulator, "ecs-passrole-execution").await;
    let revision = given_logging_revision(&emulator, &execution_role).await;
    let run_grant = run_task_grant(&family_arn(&revision), &cluster);
    let pass_grant = pass_role_grant(&execution_role);

    // The two roles differ in ONE statement, and in nothing else.
    let mut roles: Vec<String> = Vec::new();
    for row in ROWS {
        roles.push(given_target_role(&emulator, row.role_name).await);
        put_role_policy(&emulator, row.role_name, "run", &run_grant).await;
        if row.passes_roles {
            put_role_policy(&emulator, row.role_name, "pass", &pass_grant).await;
        }
    }

    // Both targets are STORED: the hand-over is decided when the rule fires, not when a target
    // is written (`given_rule` asserts `FailedEntryCount` 0 for the whole batch).
    let targets: Vec<Value> = ROWS
        .iter()
        .zip(roles.iter())
        .map(|(row, role)| target(row, &cluster, &revision, role, &subnet))
        .collect();
    given_rule(&emulator, RULE, json!(targets)).await;

    // The control target launched a task that wrote its own line into the group, and a second
    // event launched ANOTHER task — so its line arrived in another stream.
    let control = &ROWS[0];
    publish_token(&emulator, "t1").await;
    let first = delivered_stream(&emulator, control.case, &proof_line(control, "t1")).await;
    publish_token(&emulator, "t2").await;
    let second = delivered_stream(&emulator, control.case, &proof_line(control, "t2")).await;
    assert_ne!(
        first, second,
        "case {:?}: each delivery launches its own task, so each line arrives in its own \
         stream, got {first:?} twice",
        control.case
    );

    // A consumer that narrows the scan to the marker reads exactly those lines, which is the
    // reading the group's own filter syntax gives a quoted term.
    let narrowed = group_lines(&emulator, Some(&format!("\"{}-\"", control.marker))).await;
    let mut messages: Vec<String> = narrowed
        .iter()
        .map(|(_, message)| message.clone())
        .collect();
    messages.sort();
    assert_eq!(
        messages,
        vec![proof_line(control, "t1"), proof_line(control, "t2")],
        "case {:?}: the group must hold exactly the two lines the control target's containers \
         wrote, got {narrowed:?}",
        control.case
    );

    // The gated target launched NOTHING for either event: no line of its marker, and no task.
    let gated = &ROWS[1];
    let lines = group_lines(&emulator, None).await;
    assert!(
        !lines
            .iter()
            .any(|(_, message)| message.contains(gated.marker)),
        "case {:?}: no line of {:?} may reach {GROUP} before the grant, got {lines:?}; \
         EventBridge recorded {:?}",
        gated.case,
        gated.marker,
        invocations(&emulator)
    );
    let tasks = placed_tasks(&emulator, gated.case, &cluster).await;
    let gated_tasks: Vec<&Value> = tasks.iter().filter(|task| launched_by(gated, task)).collect();
    assert!(
        gated_tasks.is_empty(),
        "case {:?}: no task may be placed for the gated target before the grant, got \
         {gated_tasks:?}; EventBridge recorded {:?}",
        gated.case,
        invocations(&emulator)
    );
    let control_tasks = tasks.iter().filter(|task| launched_by(control, task)).count();
    assert_eq!(
        control_tasks, 2,
        "case {:?}: the two events must have launched one task each, got {control_tasks}; \
         EventBridge recorded {:?}",
        control.case,
        invocations(&emulator)
    );

    // Granting exactly the missing statement makes the SAME target launch for the next event,
    // and only for it: no pre-repair token is launched retroactively.
    put_role_policy(&emulator, gated.role_name, "pass", &pass_grant).await;
    publish_token(&emulator, "t3").await;
    delivered_stream(&emulator, gated.case, &proof_line(gated, "t3")).await;
    let repaired: Vec<Vec<Vec<String>>> = placed_tasks(&emulator, gated.case, &cluster)
        .await
        .iter()
        .filter(|task| launched_by(gated, task))
        .map(overridden_commands)
        .collect();
    assert_eq!(
        repaired,
        vec![vec![rendered_command(gated, "t3")]],
        "case {:?}: exactly the post-repair event must have launched one task, carrying the \
         command its own transformer rendered; EventBridge recorded {:?}",
        gated.case,
        invocations(&emulator)
    );
}
