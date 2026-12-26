// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` LAUNCH DIFFERENTIAL of two Amazon ECS task targets of one rule, read
//! across the DOCUMENT SHAPES a client may write the invocation role's permissions in.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task
//! its `EcsParameters` describe in that cluster (`Target$EcsParameters` "contains the Amazon
//! ECS task definition and task count to be used, if the event target is an Amazon ECS task";
//! `EcsParameters$TaskCount` "the number of tasks to create based on `TaskDefinition`. The
//! default is 1"), acting as the role the target names (`Target$RoleArn`, "the IAM role to be
//! used for this target when the rule is triggered") — which performs `ecs:RunTask` on the
//! revision the reference resolves to and HANDS Amazon ECS the roles that task assumes, so it
//! needs `iam:PassRole` on each of them ("to pass a role to a service, a user must have
//! permission to pass the role to the service"). The delivery is therefore made exactly when
//! the documents in force on that role PERMIT those two actions, decided as IAM decides any
//! request — a question about the permission GRANTED and never about the shape the document
//! states it in. So for every matching event the target whose documents carry both grants
//! launches one task, which Amazon ECS reports carrying the command the target handed over and
//! whose container's `awslogs` driver "sends container logs to Amazon CloudWatch Logs", while
//! the otherwise identical target whose documents carry only the run launches nothing at all —
//! and writing the hand-over grant makes that same target launch for the NEXT event, never for
//! the events published before it.
//!
//! What this suite adds over its siblings: `ecs_target_grant_wording_decides_nothing` varies
//! the condition OPERATOR and the resource spelling, and `ecs_target_pass_role_differential_logs`
//! reads the differential itself; both write the run and the hand-over as SEPARATE
//! single-statement inline policies whose every member is a single value. The rows here vary
//! what those hold fixed — how many statements carry the two grants, which members are lists,
//! how widely the resources are named and whether the hand-over is conditioned — on the estate
//! a client wires by hand: a routed network with a security group of its own, an execution role
//! carrying AWS's own managed policy for the purpose, a revision whose container is fetched
//! from the public gallery's MOVING tag, and targets that hand their command over as a constant
//! `Input` re-registered with each event's own token.
//!
//! The suite lives in this crate because the decision is EventBridge's own dispatch decision,
//! and every service it reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs — is mounted
//! beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value
//! asserted is read back where a client reads it: the group the launched container's driver
//! delivered into, and Amazon ECS's own listing of the cluster's tasks.

use std::time::Instant;

use serde_json::{json, Value};

use crate::ecs_target_pass_role_differential_logs::{
    family_arn, given_execution_role, given_target_role, overridden_commands, put_role_policy,
};
use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    described, ec2, ecs_ok, emulator, events, given_cluster, invocations, xml_text, Emulator,
    DETAIL_TYPE, POLL_INTERVAL, REGION, SOURCE, TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs, and the condition key IAM publishes
/// for the hand-over.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principal Amazon ECS assumes a task's roles as, which is the service the run
/// hands them to.
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// Another service a role may be passed to, which a listed condition value names beside the one
/// this hand-over is to: a clause whose list carries the service decides it.
const OTHER_SERVICE_PRINCIPAL: &str = "ecs.amazonaws.com";

/// The estate every row stands on: the cluster the runs place into, the family they run, its
/// one container, the group that container's driver delivers into, and the names IAM holds the
/// three roles under.
const CLUSTER: &str = "grant-documents";
const FAMILY: &str = "ebecs-grant-documents";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/grant-documents";
const EXECUTION_ROLE_NAME: &str = "grant-documents-execution";
const CONTROL_ROLE_NAME: &str = "grant-documents-good";
const GATED_ROLE_NAME: &str = "grant-documents-bad";

/// The one inline document each invocation role of this suite carries.
const POLICY_NAME: &str = "invoke";

/// The `awslogs-stream-prefix` the container's configuration names.
const STREAM_PREFIX: &str = "proof";

/// The image that container starts from: the public gallery's `busybox`, on the MOVING tag a
/// client names when it wants the current release, whose shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";

/// The markers the two targets' commands echo, which is what a line in the group is read by.
const CONTROL_MARKER: &str = "documents-good";
const GATED_MARKER: &str = "documents-bad";

/// The rule both targets hang off, and the two `Target$Id`s.
const RULE: &str = "ecs-grant-documents";
const CONTROL_TARGET: &str = "good";
const GATED_TARGET: &str = "bad";

/// How a row states the permissions an invocation role holds.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// One statement per action, each naming its one resource; every member a single value.
    StatementPerAction,
    /// ONE statement granting both actions over both resources, each stated as a list.
    OneStatementBothActions,
    /// The hand-over's condition value stated as a LIST of services, one of which is the
    /// service this run hands the roles to.
    ListedConditionValue,
    /// Both grants written on every resource (`*`).
    EveryResource,
    /// The run granted on the family by a trailing wildcard, and the hand-over on the role's
    /// name by one.
    TrailingWildcard,
    /// The hand-over stated with no condition at all, which grants it for every service.
    NoCondition,
}

/// One row: the document shape both roles are written in, and the tokens its two events carry.
/// Every row grants the control target both actions and the gated target only the run, so each
/// asserts the same outcomes.
struct Row {
    case: &'static str,
    shape: Shape,
    /// The token the row's first event carries, and the one its post-repair event carries.
    tokens: (&'static str, &'static str),
}

const ROWS: &[Row] = &[
    Row {
        case: "a statement per action, every member a single value",
        shape: Shape::StatementPerAction,
        tokens: ("per-action-1", "per-action-2"),
    },
    Row {
        case: "one statement granting both actions over both resources, as lists",
        shape: Shape::OneStatementBothActions,
        tokens: ("one-statement-1", "one-statement-2"),
    },
    Row {
        case: "the hand-over condition stated with a list of services",
        shape: Shape::ListedConditionValue,
        tokens: ("listed-value-1", "listed-value-2"),
    },
    Row {
        case: "both grants written on every resource",
        shape: Shape::EveryResource,
        tokens: ("every-resource-1", "every-resource-2"),
    },
    Row {
        case: "the resources named by a trailing wildcard",
        shape: Shape::TrailingWildcard,
        tokens: ("trailing-1", "trailing-2"),
    },
    Row {
        case: "the hand-over stated with no condition",
        shape: Shape::NoCondition,
        tokens: ("no-condition-1", "no-condition-2"),
    },
];

/// RULE (see the module docs): whichever shape the documents state the two grants in, each
/// matching event launches the permitted target's task — reported by Amazon ECS and read back
/// in the group its container delivered into — and launches nothing for the target whose
/// documents withhold the hand-over, until that grant is written.
#[tokio::test]
async fn the_granted_permission_decides_the_launch_however_the_document_states_it() {
    for row in ROWS {
        assert_row(row).await;
    }
}

/// Drive ONE row against an emulator of its own, so a row's roles, tasks and lines are its own.
async fn assert_row(row: &Row) {
    let case = row.case;
    let emulator = emulator();
    // The placement a Fargate task that pulls a public image has to be made into, built by the
    // helper every suite of this crate places through, plus a security group of its network.
    let subnet = given_routed_subnet(&emulator, case).await;
    let security_group = given_security_group(&emulator, case, &subnet).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;
    let (status, created) = logs(
        &emulator,
        "CreateLogGroup",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLogGroup answered {status}: {created}"
    );
    let execution_role = given_execution_role(&emulator, EXECUTION_ROLE_NAME).await;
    let revision = given_logging_revision(&emulator, case, &execution_role).await;

    // The two roles differ in ONE grant and in nothing else: both documents are written in the
    // shape this row states.
    let control = given_target_role(&emulator, CONTROL_ROLE_NAME).await;
    put_role_policy(
        &emulator,
        CONTROL_ROLE_NAME,
        POLICY_NAME,
        &invocation_document(row.shape, &revision, &execution_role, true),
    )
    .await;
    let gated = given_target_role(&emulator, GATED_ROLE_NAME).await;
    put_role_policy(
        &emulator,
        GATED_ROLE_NAME,
        POLICY_NAME,
        &invocation_document(row.shape, &revision, &execution_role, false),
    )
    .await;
    given_rule(&emulator, case).await;

    let placement = json!({
        "Subnets": [subnet],
        "SecurityGroups": [security_group],
        // The address the task's own interface holds, which is what lets the placement reach
        // the registry its container's image is held in.
        "AssignPublicIp": "ENABLED",
    });
    let (first, second) = row.tokens;

    // Both targets are STORED, whatever their roles may do: the hand-over is decided when the
    // rule fires, not when a target is written.
    put_targets(
        &emulator,
        case,
        json!([
            target(CONTROL_TARGET, &cluster, &control, &revision, &placement, CONTROL_MARKER, first),
            target(GATED_TARGET, &cluster, &gated, &revision, &placement, GATED_MARKER, first),
        ]),
    )
    .await;
    publish(&emulator, case, first).await;

    // The control target launched a task that wrote its own line into the group.
    let line = proof_line(CONTROL_MARKER, first);
    delivered(&emulator, case, CONTROL_MARKER, &line).await;

    // The gated target launched nothing at all: no line of its marker is in the group, read as
    // a consumer reads it — the read itself has to be answered, so an unanswered one is a
    // failure of this assertion rather than an absence it could conclude from.
    let lines = held_lines(&emulator, case).await;
    assert!(
        !lines
            .iter()
            .any(|(_, message)| message.contains(GATED_MARKER)),
        "case {case:?}: no line of {GATED_MARKER:?} may reach {GROUP} before the grant, got \
         {lines:?}; EventBridge recorded {:?}",
        invocations(&emulator)
    );

    // The same two facts where Amazon ECS itself reports them: the control target's run is a
    // task of the cluster carrying the command its own input handed over, and the gated target
    // has no task at all.
    let commands = launched_commands(&emulator, case, &cluster).await;
    assert_eq!(
        commands,
        vec![vec![overridden_command(CONTROL_MARKER, first)]],
        "case {case:?}: exactly the control target's task may be placed, carrying the command \
         its input handed over; EventBridge recorded {:?}",
        invocations(&emulator)
    );

    // Writing the hand-over grant — in the same shape — makes the SAME target launch for the
    // next event, whose own token each target's input now carries.
    put_role_policy(
        &emulator,
        GATED_ROLE_NAME,
        POLICY_NAME,
        &invocation_document(row.shape, &revision, &execution_role, true),
    )
    .await;
    put_targets(
        &emulator,
        case,
        json!([
            target(CONTROL_TARGET, &cluster, &control, &revision, &placement, CONTROL_MARKER, second),
            target(GATED_TARGET, &cluster, &gated, &revision, &placement, GATED_MARKER, second),
        ]),
    )
    .await;
    publish(&emulator, case, second).await;
    let repaired = proof_line(GATED_MARKER, second);
    delivered(&emulator, case, GATED_MARKER, &repaired).await;

    // Amazon ECS now reports a task for it, carrying the post-repair command — and the event it
    // was refused for launched nothing retroactively.
    let commands = launched_commands(&emulator, case, &cluster).await;
    assert!(
        commands.contains(&vec![overridden_command(GATED_MARKER, second)]),
        "case {case:?}: the repaired target's task must carry the command its input handed \
         over, got {commands:?}; EventBridge recorded {:?}",
        invocations(&emulator)
    );
    assert!(
        !commands.contains(&vec![overridden_command(GATED_MARKER, first)]),
        "case {case:?}: no task may carry the command of the event the gated target was \
         refused for, got {commands:?}"
    );
    let lines = held_lines(&emulator, case).await;
    let withheld = proof_line(GATED_MARKER, first);
    assert!(
        !lines.iter().any(|(_, message)| message == &withheld),
        "case {case:?}: the event the gated target was refused for must leave no line \
         retroactively, got {withheld:?} in {lines:?}"
    );
}

/// The document a row writes on one role: the RUN always, the HAND-OVER only when `passes`,
/// stated in the shape the row names.
fn invocation_document(shape: Shape, revision: &str, execution_role: &str, passes: bool) -> String {
    let run_resource = match shape {
        Shape::EveryResource => json!("*"),
        // `family_arn` answers the revision ARN without its revision number, which is the
        // family every revision of it is named under.
        Shape::TrailingWildcard => json!(format!("{}*", family_arn(revision))),
        _ => json!(revision),
    };
    let passed_resource = match shape {
        Shape::EveryResource => json!("*"),
        Shape::TrailingWildcard => json!(format!("{execution_role}*")),
        _ => json!(execution_role),
    };
    let condition = match shape {
        Shape::NoCondition | Shape::EveryResource => Value::Null,
        Shape::ListedConditionValue => json!({
            "StringLike": {
                PASSED_TO_SERVICE_KEY: [OTHER_SERVICE_PRINCIPAL, TASKS_SERVICE_PRINCIPAL],
            },
        }),
        _ => json!({ "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL } }),
    };
    let statements = if passes && matches!(shape, Shape::OneStatementBothActions) {
        vec![json!({
            "Effect": "Allow",
            "Action": [RUN_TASK_ACTION, PASS_ROLE_ACTION],
            "Resource": [run_resource, passed_resource],
        })]
    } else {
        let mut statements = vec![json!({
            "Effect": "Allow",
            "Action": RUN_TASK_ACTION,
            "Resource": run_resource,
        })];
        if passes {
            let mut handover = json!({
                "Effect": "Allow",
                "Action": PASS_ROLE_ACTION,
                "Resource": passed_resource,
            });
            if !condition.is_null() {
                handover["Condition"] = condition;
            }
            statements.push(handover);
        }
        statements
    };
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// A security group of the network `subnet` is in, created the way a client creates one — a new
/// group admits every outbound connection and no inbound one — and answered by its id.
async fn given_security_group(emulator: &Emulator, case: &str, subnet: &str) -> String {
    let (status, described) = ec2(emulator, "DescribeSubnets", &[("SubnetId.1", subnet)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSubnets answered {status}: {described}"
    );
    let vpc = xml_text(&described, "vpcId")
        .filter(|vpc| !vpc.is_empty())
        .unwrap_or_else(|| panic!("case {case:?}: DescribeSubnets reported no vpcId: {described}"));
    let (status, created) = ec2(
        emulator,
        "CreateSecurityGroup",
        &[
            ("GroupName", "grant-documents-egress"),
            (
                "GroupDescription",
                "the group the placements of this suite name",
            ),
            ("VpcId", &vpc),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSecurityGroup answered {status}: {created}"
    );
    xml_text(&created, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup reported no groupId: {created}"))
}

/// One `awsvpc`/Fargate revision whose single container delivers its own output through the
/// `awslogs` driver into [`GROUP`]; answers the ARN it was registered under.
///
/// The revision declares NO command: what the container runs is the override each target hands
/// over.
async fn given_logging_revision(emulator: &Emulator, case: &str, execution_role: &str) -> String {
    let registered = ecs_ok(
        emulator,
        case,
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
        .unwrap_or_else(|| {
            panic!("case {case:?}: RegisterTaskDefinition reported no ARN: {registered}")
        })
        .to_string()
}

/// The rule both targets hang off, matching the event every row publishes.
async fn given_rule(emulator: &Emulator, case: &str) {
    let (status, body) = events(
        emulator,
        "PutRule",
        &json!({
            "Name": RULE,
            "EventPattern":
                json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] }).to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRule answered {status}: {body}"
    );
}

/// One target: the shared cluster, revision and placement, the role of this leg, and the
/// constant `Input` ("valid JSON text passed to the target") that hands the container the
/// command echoing this leg's marker and the event's own token.
fn target(
    id: &str,
    cluster_arn: &str,
    role: &str,
    revision: &str,
    placement: &Value,
    marker: &str,
    token: &str,
) -> Value {
    json!({
        "Id": id,
        "Arn": cluster_arn,
        "RoleArn": role,
        "Input": json!({
            "containerOverrides": [{
                "name": CONTAINER,
                "command": overridden_command(marker, token),
            }],
        })
        .to_string(),
        "EcsParameters": {
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": { "awsvpcConfiguration": placement },
        },
    })
}

/// Register the rule's targets, which has to be accepted for every role whatever it may do.
async fn put_targets(emulator: &Emulator, case: &str, targets: Value) {
    let (status, body) = events(
        emulator,
        "PutTargets",
        &json!({ "Rule": RULE, "Targets": targets }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutTargets answered {status}: {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {body}"
    );
}

/// Publish one matching event carrying `token`.
async fn publish(emulator: &Emulator, case: &str, token: &str) {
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
    assert_eq!(
        status, 200,
        "case {case:?}: PutEvents answered {status}: {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents reported a failed entry: {body}"
    );
}

/// The line the container of the target told apart by `marker` writes for the event carrying
/// `token`.
fn proof_line(marker: &str, token: &str) -> String {
    format!("{marker}-{token}")
}

/// The command that target's input hands the container over for that event.
fn overridden_command(marker: &str, token: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("echo {}", proof_line(marker, token)),
    ]
}

/// Every event the group holds, as `(stream, message)` pairs, with the read's own status — read
/// the way a consumer of the group reads it, with `filter_pattern` narrowing the scan when one
/// is given.
async fn read_group(
    emulator: &Emulator,
    filter_pattern: Option<&str>,
) -> (u16, Vec<(String, String)>) {
    let mut request = json!({ "logGroupName": GROUP });
    if let Some(pattern) = filter_pattern {
        request["filterPattern"] = json!(pattern);
    }
    let (status, body) = logs(emulator, "FilterLogEvents", &request).await;
    let lines = body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| {
            Some((
                event["logStreamName"].as_str()?.to_string(),
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect();
    (status, lines)
}

/// Every event the group holds, for an assertion about what is NOT there: the read itself has
/// to be ANSWERED, so an absence is concluded from a listing rather than from a read that
/// failed.
async fn held_lines(emulator: &Emulator, case: &str) -> Vec<(String, String)> {
    let (status, lines) = read_group(emulator, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: FilterLogEvents over {GROUP} answered {status}"
    );
    lines
}

/// Look again until the group carries a line whose message is EXACTLY `wanted`, read through
/// the quoted term a consumer narrows the scan of that marker's lines by.
///
/// The wait is for the CONDITION — the launch, the container's start and the driver's delivery
/// are all owed by the clock — and the budget is generous: what is asserted is that the line
/// arrives, never how fast this host runs. The group holds no stream until a container's driver
/// opens one, so a read answered with anything else is the poll's own business here.
async fn delivered(emulator: &Emulator, case: &str, marker: &str, wanted: &str) {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let (_, lines) = read_group(emulator, Some(&format!("\"{marker}-\""))).await;
        if lines.iter().any(|(_, message)| message == wanted) {
            return;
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

/// The container commands of every task the cluster holds, one list per task — read across BOTH
/// desired statuses, because a container that echoes one line has ended by the time a reader
/// looks, and a task that RAN is still a task the rule launched.
async fn launched_commands(emulator: &Emulator, case: &str, cluster: &str) -> Vec<Vec<Vec<String>>> {
    let mut commands: Vec<Vec<Vec<String>>> = Vec::new();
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
        commands.extend(
            described(emulator, case, cluster, &arns)
                .await
                .iter()
                .map(overridden_commands),
        );
    }
    commands
}
