// SPDX-License-Identifier: CC0-1.0

//! WHAT a delivery to an AMAZON ECS TASK TARGET depends on, and what it does NOT: the
//! permission the documents in force on the target's role GRANT, never the way those
//! documents are worded or the rest of the wiring around them.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe, acting as the role the target names — which performs
//! `ecs:RunTask` on the revision the reference resolves to, in the cluster the target names,
//! and HANDS Amazon ECS the roles that task assumes ("to pass a role to a service, a user must
//! have permission to pass the role to the service"). So the delivery is made exactly when the
//! role's documents allow those two actions, decided as IAM decides any request: whichever
//! condition OPERATOR a clause states its key with, whichever spelling of the resource it names
//! (a family's revisions by wildcard, or the one revision), and whatever else the rule and the
//! placement carry beside it — the security groups the interface takes, and the ORDER the
//! targets of the rule were registered in, the refused one first included.
//!
//! The suite lives in this crate because the decision is EventBridge's own dispatch decision,
//! and every service it reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs — is mounted
//! beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so each row is
//! read back where a client reads it: the group the launched container's `awslogs` driver
//! delivers into.
//!
//! The rows differ along what the rule generalises over: the condition operator each grant is
//! written with, the resource spelling the run is granted on, whether the placement names a
//! security group, and which of the rule's two targets was registered first.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    ec2, ecs_ok, emulator, events, given_cluster, given_rule, iam, invocations, trust_policy,
    xml_text, Emulator, DETAIL_TYPE, POLL_INTERVAL, REGION, SOURCE, TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition keys Amazon ECS and IAM publish for those two actions.
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principal Amazon ECS assumes a task's roles as.
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The managed policy AWS publishes for a task execution role, which is how the
/// `logs:CreateLogStream` / `logs:PutLogEvents` the `awslogs` driver is initialised with are
/// granted.
const EXECUTION_ROLE_POLICY_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The estate every row stands on: the cluster the runs place into, the family they run, its
/// one container, and the group that container's driver delivers into.
const CLUSTER: &str = "grant-wording";
const FAMILY: &str = "ebecs-grant-wording";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/grant-wording";

/// The `awslogs-stream-prefix` the container's configuration names.
const STREAM_PREFIX: &str = "proof";

/// The image that container starts from: a release of the public gallery's `busybox`, whose
/// shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// Which resource a row's run grant names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunResource {
    /// Every revision of the family, by the wildcard a grant is usually scoped with.
    FamilyRevisions,
    /// The one revision the target pins, named in full.
    OneRevision,
}

/// One row: one rule carrying two targets that differ only in the hand-over grant, with the
/// wording and the wiring this row varies.
struct Row {
    case: &'static str,
    /// What this row's rule, roles and markers are named after, so rows cannot collide.
    slug: &'static str,
    /// The IAM condition operator the run grant states `ecs:cluster` with.
    cluster_operator: &'static str,
    /// The operator the hand-over grant states `iam:PassedToService` with.
    passed_to_service_operator: &'static str,
    /// The resource the run grant names.
    run_resource: RunResource,
    /// Whether the placement names the account's security group beside the subnet.
    names_security_group: bool,
    /// Whether the target whose role may NOT hand the execution role over was registered
    /// first.
    gated_first: bool,
}

/// The wordings and wirings a delivery must not depend on. Every row grants the control target
/// both permissions and the gated target only the run, so each asserts the same pair of
/// outcomes.
const ROWS: &[Row] = &[
    Row {
        case: "each grant scoped with the ARN operator for the cluster and a pattern for the \
               service",
        slug: "arn-equals",
        cluster_operator: "ArnEquals",
        passed_to_service_operator: "StringLike",
        run_resource: RunResource::FamilyRevisions,
        names_security_group: false,
        gated_first: false,
    },
    Row {
        case: "both grants scoped with the string operator",
        slug: "string-equals",
        cluster_operator: "StringEquals",
        passed_to_service_operator: "StringEquals",
        run_resource: RunResource::FamilyRevisions,
        names_security_group: false,
        gated_first: false,
    },
    Row {
        case: "the run granted on the one revision the target pins",
        slug: "one-revision",
        cluster_operator: "ArnEquals",
        passed_to_service_operator: "StringEquals",
        run_resource: RunResource::OneRevision,
        names_security_group: false,
        gated_first: false,
    },
    Row {
        case: "the placement naming a security group of the subnet's network",
        slug: "with-group",
        cluster_operator: "StringEquals",
        passed_to_service_operator: "StringLike",
        run_resource: RunResource::FamilyRevisions,
        names_security_group: true,
        gated_first: false,
    },
    Row {
        case: "the gated target registered ahead of the control target",
        slug: "gated-first",
        cluster_operator: "ArnEquals",
        passed_to_service_operator: "StringLike",
        run_resource: RunResource::FamilyRevisions,
        names_security_group: false,
        gated_first: true,
    },
];

/// The document allowing the RUN itself, worded as this row states it.
fn run_task_grant(row: &Row, resource: &str, cluster_arn: &str) -> String {
    let operator = row.cluster_operator;
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [RUN_TASK_ACTION],
            "Resource": resource,
            "Condition": { operator: { CLUSTER_CONDITION_KEY: cluster_arn } },
        }],
    })
    .to_string()
}

/// The document allowing the HAND-OVER, worded as this row states it.
fn pass_role_grant(row: &Row, execution_role_arn: &str) -> String {
    let operator = row.passed_to_service_operator;
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [PASS_ROLE_ACTION],
            "Resource": execution_role_arn,
            "Condition": {
                operator: { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL },
            },
        }],
    })
    .to_string()
}

/// Write one inline document onto a role.
async fn put_role_policy(emulator: &Emulator, role_name: &str, name: &str, document: &str) {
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

/// The task execution role every launch below names, carrying AWS's own managed policy for
/// the purpose; answers the ARN IAM minted for it.
async fn given_execution_role(emulator: &Emulator, name: &str) -> String {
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
async fn given_target_role(emulator: &Emulator, name: &str) -> String {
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

/// The ARN of the FAMILY one revision ARN belongs to, which a grant scoped to every revision
/// of the family names with the wildcard this appends.
fn family_revisions(revision_arn: &str) -> String {
    let family = revision_arn
        .rsplit_once(':')
        .map(|(family, _)| family.to_string())
        .unwrap_or_else(|| revision_arn.to_string());
    format!("{family}:*")
}

/// A security group of the network `subnet` is in, created the way a client creates one — a
/// new group admits every outbound connection and no inbound one — and answered by its id.
async fn given_security_group(emulator: &Emulator, subnet: &str) -> String {
    let (status, described) = ec2(emulator, "DescribeSubnets", &[("SubnetId.1", subnet)]).await;
    assert_eq!(
        status, 200,
        "setup: DescribeSubnets answered {status}: {described}"
    );
    let vpc = xml_text(&described, "vpcId")
        .filter(|vpc| !vpc.is_empty())
        .unwrap_or_else(|| panic!("setup: no vpcId in {described}"));
    let (status, created) = ec2(
        emulator,
        "CreateSecurityGroup",
        &[
            ("GroupName", "grant-wording-egress"),
            ("GroupDescription", "the group the placements of this suite name"),
            ("VpcId", &vpc),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSecurityGroup answered {status}: {created}"
    );
    xml_text(&created, "groupId").unwrap_or_else(|| panic!("setup: no groupId in {created}"))
}

/// The marker the target of `row` told apart by `leg` echoes.
fn marker(row: &Row, leg: &str) -> String {
    format!("{}-{leg}", row.slug)
}

/// The line that target's container writes for the event carrying `token`.
fn proof_line(row: &Row, leg: &str, token: &str) -> String {
    format!("{}-{token}", marker(row, leg))
}

/// One target of a row's rule: the shared cluster, revision and placement, the role of this
/// leg, and the transformer that renders this leg's marker and the event's token into the
/// container's command.
fn target(row: &Row, leg: &str, cluster_arn: &str, revision: &str, role: &str, placement: &Value) -> Value {
    json!({
        "Id": leg,
        "Arn": cluster_arn,
        "RoleArn": role,
        "InputTransformer": {
            "InputPathsMap": { "token": "$.detail.token" },
            "InputTemplate": json!({
                "containerOverrides": [{
                    "name": CONTAINER,
                    "command": ["sh", "-c", format!("echo {}-<token>", marker(row, leg))],
                }],
            })
            .to_string(),
        },
        "EcsParameters": {
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": { "awsvpcConfiguration": placement },
        },
    })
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

/// Every event the group holds, as `(stream, message)` pairs, read the way a consumer of the
/// group reads it.
async fn group_lines(emulator: &Emulator) -> Vec<(String, String)> {
    let (status, body) = logs(
        emulator,
        "FilterLogEvents",
        &json!({ "logGroupName": GROUP }),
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

/// Look again until the group carries a line whose message is EXACTLY `wanted`.
///
/// The wait is for the CONDITION — the launch, the container's start and the driver's delivery
/// are all owed by the clock — and the budget is generous: what is asserted is that the line
/// arrives, never how fast this host runs.
async fn delivered(emulator: &Emulator, case: &str, wanted: &str) {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let lines = group_lines(emulator).await;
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

/// The streams the group holds, as `DescribeLogStreams` reports them — the listing a consumer
/// that reads a group stream by stream starts from.
async fn group_streams(emulator: &Emulator, case: &str) -> Vec<String> {
    let (status, body) = logs(
        emulator,
        "DescribeLogStreams",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeLogStreams answered {status} {body}"
    );
    body["logStreams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
        .collect()
}

/// Every message one stream of the group holds, as `GetLogEvents` reports them.
async fn stream_messages(emulator: &Emulator, case: &str, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        emulator,
        "GetLogEvents",
        &json!({ "logGroupName": GROUP, "logStreamName": stream }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetLogEvents answered {status} {body}"
    );
    body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn the_grant_decides_the_launch_however_the_documents_and_the_rule_are_written() {
    let emulator = emulator();
    let setup = "the estate every row shares";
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
    let execution_role = given_execution_role(&emulator, "grant-wording-execution").await;
    let revision = given_logging_revision(&emulator, &execution_role).await;
    let group = given_security_group(&emulator, &subnet).await;

    for row in ROWS {
        let placement = if row.names_security_group {
            json!({
                "Subnets": [subnet.clone()],
                "SecurityGroups": [group.clone()],
                "AssignPublicIp": "ENABLED",
            })
        } else {
            json!({ "Subnets": [subnet.clone()], "AssignPublicIp": "ENABLED" })
        };
        let resource = match row.run_resource {
            RunResource::FamilyRevisions => family_revisions(&revision),
            RunResource::OneRevision => revision.clone(),
        };
        let run_grant = run_task_grant(row, &resource, &cluster);
        let pass_grant = pass_role_grant(row, &execution_role);

        // The two roles differ in ONE statement, and in nothing else.
        let mut targets: Vec<Value> = Vec::new();
        let mut legs = vec!["good", "bad"];
        if row.gated_first {
            legs.reverse();
        }
        for leg in legs {
            let role_name = format!("{}-{leg}", row.slug);
            let role = given_target_role(&emulator, &role_name).await;
            put_role_policy(&emulator, &role_name, "run", &run_grant).await;
            if leg == "good" {
                put_role_policy(&emulator, &role_name, "pass", &pass_grant).await;
            }
            targets.push(target(row, leg, &cluster, &revision, &role, &placement));
        }
        given_rule(&emulator, row.slug, json!(targets)).await;

        let token = row.slug;
        publish_token(&emulator, token).await;
        let line = proof_line(row, "good", token);
        delivered(&emulator, row.case, &line).await;

        // The same line is there for a consumer that reads the group stream by stream, which
        // is the other way a client of the group reads what a container wrote.
        let streams = group_streams(&emulator, row.case).await;
        let mut held: Vec<String> = Vec::new();
        for stream in &streams {
            held.extend(stream_messages(&emulator, row.case, stream).await);
        }
        assert!(
            held.contains(&line),
            "case {:?}: expected {line:?} in the streams {GROUP} holds, got {held:?} over \
             {streams:?}",
            row.case
        );

        let lines = group_lines(&emulator).await;
        let gated = marker(row, "bad");
        assert!(
            !lines.iter().any(|(_, message)| message.contains(&gated)),
            "case {:?}: no line of {gated:?} may reach {GROUP}, got {lines:?}; EventBridge \
             recorded {:?}",
            row.case,
            invocations(&emulator)
        );
    }
}
