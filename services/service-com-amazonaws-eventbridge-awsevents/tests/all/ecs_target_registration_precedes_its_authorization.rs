// SPDX-License-Identifier: CC0-1.0

//! WHEN the authorization of a delivery to an AMAZON ECS TASK TARGET is decided — driven end to
//! end over the wire through the real `MultiServiceRouter`, with Amazon ECS, Amazon EC2 and IAM
//! mounted beside EventBridge on one engine, so every value asserted is read back through the
//! owning service's own API.
//!
//! RULE: `PutTargets` stores a rule's target on the strength of the REQUEST's own members alone.
//! A target naming an Amazon ECS cluster carries "the ARN of the IAM role to be used for this
//! target when the rule is triggered" (`Target$RoleArn`) and the `EcsParameters` describing the
//! run, and the actions that run performs — `ecs:RunTask` on the revision, and `iam:PassRole` on
//! each role the run hands Amazon ECS — are performed WHEN THE RULE IS TRIGGERED. So nothing the
//! documents in force on that role say about either action, and nothing about whether that role
//! even exists, can refuse the write: every such target is accepted (`FailedEntryCount` 0 and no
//! `FailedEntries`) and read back by `ListTargetsByRule` with the members the request wrote, and
//! writing one launches no task and records no invocation of its own.
//!
//! The rows differ along what the rule generalises over: what the documents in force on the
//! target's role say about the two actions (both granted, only the run, the hand-over denied
//! beside its own grant, no document at all), whether IAM holds that role at all, which principal
//! the role trusts, and the shape of the parameter block the target carries (a Fargate run with
//! the `awsvpc` networking a Fargate task needs, and an Amazon EC2 run of several tasks with no
//! networking of its own).
//!
//! What those documents DO decide is WHICH delivery launches a task, which the sibling suites pin
//! where a client reads it: `ecs_target_pass_role_gate` (how the grant may be written),
//! `ecs_target_handed_role_provenance` (which roles the grant has to cover) and
//! `ecs_target_pass_role_differential_logs` (the launched container's own output, and that a
//! grant written later takes effect on the next event).

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_task_target_delivery::given_subnet;
use crate::target_dispatch::{
    emulator, events, given_cluster, given_revision, iam, invocations, tasks_of, trust_policy,
    xml_text, Emulator, DETAIL_TYPE, SOURCE,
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

/// Another service principal entirely, for the row whose role trusts no event of this service.
const OTHER_SERVICE_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The estate every row stands on: the cluster each target names, the family each run names a
/// revision of, and the execution role that revision declares.
const CLUSTER: &str = "registration-defers";
const FAMILY: &str = "ebecs-registration-defers";
const EXECUTION_ROLE: &str = "ecs-registration-execution";

/// The prefix of the rule each row's target is written onto: a rule carries at most five
/// targets (`MAX_TARGETS_PER_RULE`), so each row gets its own rather than crowding one.
const RULE_PREFIX: &str = "ecs-registration-defers-";

/// What the documents in force on one row's role say about the two actions a delivery performs,
/// and whether IAM holds that role at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoleState {
    /// Both actions allowed: the role a delivery would launch a task under.
    BothGranted,
    /// The run alone: the hand-over of the task's execution role is withheld.
    RunTaskOnly,
    /// Both allowed and the hand-over explicitly denied beside its own grant.
    PassRoleDenied,
    /// A role carrying no identity-based document at all.
    NoDocument,
    /// A role ARN IAM holds no role for.
    Absent,
    /// A role carrying both grants whose trust policy names another service principal, so this
    /// service could never open a session on it.
    TrustsAnotherService,
}

/// One row: ONE target of the rule, told apart by its own `Id`.
struct Row {
    case: &'static str,
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// The name IAM holds this target's role under — also the name the ARN of the absent row is
    /// composed with, which IAM holds nothing for.
    role_name: &'static str,
    /// What the documents in force on that role say.
    role: RoleState,
    /// Whether the target's parameter block describes a Fargate run with `awsvpc` networking
    /// ("this structure is required if `LaunchType` is `FARGATE`", `EcsParameters`) rather than an
    /// Amazon EC2 run with no networking of its own.
    awsvpc: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a role carrying both the run and the hand-over",
        target_id: "both-granted",
        role_name: "events-ecs-registration-both",
        role: RoleState::BothGranted,
        awsvpc: true,
    },
    Row {
        case: "a role carrying the run alone",
        target_id: "run-only",
        role_name: "events-ecs-registration-run-only",
        role: RoleState::RunTaskOnly,
        awsvpc: true,
    },
    Row {
        case: "a role whose documents deny the hand-over beside its own grant",
        target_id: "pass-denied",
        role_name: "events-ecs-registration-denied",
        role: RoleState::PassRoleDenied,
        awsvpc: false,
    },
    Row {
        case: "a role carrying no identity document at all",
        target_id: "no-document",
        role_name: "events-ecs-registration-bare",
        role: RoleState::NoDocument,
        awsvpc: false,
    },
    Row {
        case: "a role ARN IAM holds no role for",
        target_id: "absent-role",
        role_name: "events-ecs-registration-absent",
        role: RoleState::Absent,
        awsvpc: true,
    },
    Row {
        case: "a role trusting another service entirely",
        target_id: "other-trust",
        role_name: "events-ecs-registration-other-trust",
        role: RoleState::TrustsAnotherService,
        awsvpc: false,
    },
];

/// One statement of an identity-based document.
fn statement(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut written = json!({
        "Effect": effect,
        "Action": [action],
        "Resource": resource,
    });
    if let Some(condition) = condition {
        written["Condition"] = condition;
    }
    written
}

/// The document one row's role carries, or `None` for a row whose role carries none: the run is
/// scoped to every revision of the family in the one cluster, and the hand-over to the execution
/// role under the key naming the service it is handed to.
fn role_document(row: &Row, family_arn: &str, cluster_arn: &str, execution_role: &str) -> Option<String> {
    let run = statement(
        "Allow",
        RUN_TASK_ACTION,
        &format!("{family_arn}:*"),
        Some(json!({ "ArnEquals": { CLUSTER_CONDITION_KEY: cluster_arn } })),
    );
    let pass = |effect: &str| {
        statement(
            effect,
            PASS_ROLE_ACTION,
            execution_role,
            Some(json!({
                "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL },
            })),
        )
    };
    let statements = match row.role {
        RoleState::BothGranted | RoleState::TrustsAnotherService => {
            vec![run, pass("Allow")]
        }
        RoleState::RunTaskOnly => vec![run],
        RoleState::PassRoleDenied => vec![run, pass("Allow"), pass("Deny")],
        RoleState::NoDocument | RoleState::Absent => return None,
    };
    Some(
        json!({ "Version": "2012-10-17", "Statement": statements })
            .to_string(),
    )
}

/// A role called `name` trusting `principal`, carrying `document` when a row states one; answers
/// the ARN IAM persisted.
///
/// The document-taking variant of the shared harness's `given_role`, which takes one action to
/// allow rather than the whole document these rows differ along.
async fn given_role_with(
    emulator: &Emulator,
    case: &str,
    name: &str,
    principal: &str,
    document: Option<&str>,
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
    let arn = xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"));
    if let Some(document) = document {
        let (status, written) = iam(
            emulator,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "delivery"),
                ("PolicyDocument", document),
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

/// The ARN a role called `name` of this account would carry, composed off an ARN IAM itself
/// minted — which is how the absent row names a role nothing holds without inventing an account.
fn sibling_role_arn(minted: &str, name: &str) -> String {
    let (prefix, _) = minted
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("the ARN IAM minted names a role path: {minted}"));
    format!("{prefix}/{name}")
}

/// The ARN of the FAMILY one revision ARN belongs to: the revision ARN without its revision
/// number, which is what a grant scoped to every revision of the family names.
fn family_arn(revision_arn: &str) -> String {
    revision_arn
        .rsplit_once(':')
        .map_or_else(|| revision_arn.to_string(), |(family, _)| family.to_string())
}

/// The parameter block one row's target carries.
fn parameters(row: &Row, revision: &str, subnet: &str) -> Value {
    if row.awsvpc {
        json!({
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": {
                "awsvpcConfiguration": { "Subnets": [subnet], "AssignPublicIp": "DISABLED" },
            },
        })
    } else {
        json!({
            "TaskDefinitionArn": revision,
            "TaskCount": 2,
            "LaunchType": "EC2",
        })
    }
}

/// The rule one row's target is written onto.
fn rule_of(row: &Row) -> String {
    format!("{RULE_PREFIX}{}", row.target_id)
}

/// The targets `ListTargetsByRule` reports for one row's rule.
async fn listed_targets(emulator: &Emulator, row: &Row) -> Vec<Value> {
    let (status, listed) = events(
        emulator,
        "ListTargetsByRule",
        &json!({ "Rule": rule_of(row) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: ListTargetsByRule answered {status}: {listed}",
        row.case
    );
    listed["Targets"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn an_ecs_target_is_stored_whatever_its_role_may_do() {
    let emulator = emulator();
    let setup = "the estate every row shares";
    let subnet = given_subnet(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    let execution_role = given_role_with(
        &emulator,
        setup,
        EXECUTION_ROLE,
        TASKS_SERVICE_PRINCIPAL,
        None,
    )
    .await;
    let revision = given_revision(&emulator, setup, FAMILY, Some(&execution_role)).await;
    let family = family_arn(&revision);

    // Every row is written on its own rule, so the answer about it is its own.
    for row in ROWS {
        let rule = rule_of(row);
        let (status, created) = events(
            &emulator,
            "PutRule",
            &json!({
                "Name": rule,
                "EventPattern": json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] })
                    .to_string(),
                "State": "ENABLED",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: PutRule answered {status}: {created}",
            row.case
        );
        let document = role_document(row, &family, &cluster, &execution_role);
        let role_arn = match row.role {
            RoleState::Absent => sibling_role_arn(&execution_role, row.role_name),
            RoleState::TrustsAnotherService => {
                given_role_with(
                    &emulator,
                    row.case,
                    row.role_name,
                    OTHER_SERVICE_PRINCIPAL,
                    document.as_deref(),
                )
                .await
            }
            _ => {
                given_role_with(
                    &emulator,
                    row.case,
                    row.role_name,
                    SERVICE_PRINCIPAL,
                    document.as_deref(),
                )
                .await
            }
        };
        let block = parameters(row, &revision, &subnet);
        let target = json!({
            "Id": row.target_id,
            "Arn": cluster,
            "RoleArn": role_arn,
            "EcsParameters": block,
        });
        let (status, answered) = events(
            &emulator,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": [target] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: PutTargets answered {status}: {answered}",
            row.case
        );
        assert_eq!(
            answered["FailedEntryCount"],
            json!(0),
            "case {:?}: expected FailedEntryCount 0, got {answered}",
            row.case
        );
        assert_eq!(
            answered["FailedEntries"],
            json!([]),
            "case {:?}: expected no failed entry, got {answered}",
            row.case
        );

        // The stored target carries the members this request wrote, read back through the
        // service's own projection of the rule's targets.
        let listed = listed_targets(&emulator, row).await;
        let stored = listed
            .iter()
            .find(|stored| stored["Id"] == json!(row.target_id))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: no target {:?} among {listed:?}",
                    row.case, row.target_id
                )
            });
        assert_eq!(
            stored["Arn"],
            json!(&cluster),
            "case {:?}: expected the cluster the request named, got {stored}",
            row.case
        );
        assert_eq!(
            stored["RoleArn"],
            json!(&role_arn),
            "case {:?}: expected the role the request named, got {stored}",
            row.case
        );
        for (member, value) in block
            .as_object()
            .unwrap_or_else(|| panic!("case {:?}: the block written is an object", row.case))
        {
            assert_eq!(
                &stored["EcsParameters"][member],
                value,
                "case {:?}: expected EcsParameters.{member} {value}, got {stored}",
                row.case
            );
        }
    }

    // Writing a target is not a delivery: no event has been published, so no task was run in the
    // cluster and this service recorded no invocation of any of these targets.
    let tasks = tasks_of(&emulator, "no event has been published", &cluster).await;
    assert!(
        tasks.is_empty(),
        "registering a target runs no task, got {tasks:?}"
    );
    let recorded = invocations(&emulator);
    assert!(
        recorded.is_empty(),
        "registering a target attempts no delivery, got {recorded:?}"
    );
}
