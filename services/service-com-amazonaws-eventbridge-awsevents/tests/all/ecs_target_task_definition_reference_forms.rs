// SPDX-License-Identifier: CC0-1.0

//! WHICH RESOURCE the `ecs:RunTask` of a rule's Amazon ECS task target is authorized on: the
//! REVISION the reference resolves to, never the reference text the target carries.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe, and what that block pins is "the family and revision
//! (`family:revision`) or full ARN of the task definition to run. If a revision isn't
//! specified, the latest `ACTIVE` revision is used" (`RunTask$taskDefinition`). Amazon ECS is
//! therefore what turns the reference into the revision the run is made OF, and that revision
//! is the resource the run's `ecs:RunTask` is performed on. So a role granted the run on a
//! family's revisions may make it whichever ARN the target pinned — the revision's or the
//! family's — while a role granted it on something the resolved revision is not (another
//! revision of the same family, the cluster) may not make it at all.
//!
//! The spellings the table spans are the ARN ones because `EcsParameters$TaskDefinitionArn` is
//! "the ARN of the task definition to use if the event target is an Amazon ECS task": a target
//! pinning a bare `family` or `family:revision` is refused by `PutTargets` itself, as every
//! other ARN-valued member of a target is.
//!
//! The rows differ along what the rule generalises over: which ARN the target pins, which
//! revision of a family carrying several that resolves to, and the resource the grant is
//! scoped to. The suite lives in this crate because the resource an invocation's action is
//! performed on is EventBridge's own dispatch decision, with Amazon ECS, Amazon EC2 and IAM
//! mounted beside it on one engine by [`crate::target_dispatch::emulator`], so every value
//! asserted is read back through the owning service's own API.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::target_dispatch::{
    described, ecs_ok, emulator, events, given_cluster, given_revision, given_rule, iam,
    invocations, started_by_rule, trust_policy, xml_text, Emulator, DETAIL_TYPE, POLL_INTERVAL,
    SOURCE, TASK_LAUNCH_BUDGET,
};

/// The action one delivery to a task target performs on the revision it runs.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The cluster every row runs in and the family every row runs, registered twice so a
/// reference that names no revision has a LATEST one to resolve to.
const CLUSTER: &str = "reference-forms";
const FAMILY: &str = "ebecs-reference-forms";

/// The estate the rows are written against: the family's two revisions and the cluster they
/// are run in.
struct Scene {
    /// The ARN of each registered revision, oldest first.
    revisions: Vec<String>,
    /// The ARN of the FAMILY, which is a revision ARN without its revision number.
    family_arn: String,
    /// The cluster the runs place into.
    cluster: String,
}

/// One row: how the target spells its reference, what the role's run grant covers, and the
/// revision the run must be made of — `None` for a row that may place nothing.
struct Row {
    case: &'static str,
    /// `EcsParameters$TaskDefinitionArn`, as this row's target writes it.
    reference: fn(&Scene) -> String,
    /// The `Resource` of this row's `ecs:RunTask` grant.
    granted: fn(&Scene) -> String,
    /// The revision number the placed task must run, or `None` when no task may be placed.
    runs: Option<usize>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the full ARN of a revision, granted on the family's revisions",
        reference: |scene| scene.revisions[0].clone(),
        granted: |scene| format!("{}:*", scene.family_arn),
        runs: Some(1),
    },
    Row {
        case: "the family's ARN without a revision, granted on the family's revisions",
        reference: |scene| scene.family_arn.clone(),
        granted: |scene| format!("{}:*", scene.family_arn),
        runs: Some(2),
    },
    Row {
        case: "the family's ARN, granted only on a revision it does not resolve to",
        reference: |scene| scene.family_arn.clone(),
        granted: |scene| scene.revisions[0].clone(),
        runs: None,
    },
    Row {
        case: "the full ARN of a revision, granted on the cluster instead",
        reference: |scene| scene.revisions[0].clone(),
        granted: |scene| scene.cluster.clone(),
        runs: None,
    },
];

/// The document one row's role carries: the run on the resource the row scopes it to, and the
/// hand-over of every role, so the rows differ in the RUN grant alone.
fn run_grant(resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": [RUN_TASK_ACTION], "Resource": resource },
            { "Effect": "Allow", "Action": ["iam:PassRole"], "Resource": "*" },
        ],
    })
    .to_string()
}

/// A role trusting EventBridge and carrying `document`; answers the ARN IAM minted for it.
async fn given_target_role(emulator: &Emulator, case: &str, name: &str, document: &str) -> String {
    let trust = trust_policy(SERVICE_PRINCIPAL);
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
    arn
}

/// The ARN of the FAMILY one revision ARN belongs to: the revision ARN without its revision
/// number, which is what a grant scoped to every revision of the family names.
fn family_arn_of(revision_arn: &str) -> String {
    revision_arn
        .rsplit_once(':')
        .map(|(family, _)| family.to_string())
        .unwrap_or_else(|| revision_arn.to_string())
}

/// Publish the one matching event every row fires with.
async fn publish_event(emulator: &Emulator, case: &str) {
    let (status, body) = events(
        emulator,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "case": case }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutEvents answered {status} {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents reported a failed entry: {body}"
    );
}

/// Every task of `cluster` the rule `rule` launched, described — across both desired statuses,
/// because a task whose container has ended is still a task the rule launched.
async fn tasks_of_rule(emulator: &Emulator, case: &str, cluster: &str, rule: &str) -> Vec<Value> {
    let mut tasks: Vec<Value> = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let listed = ecs_ok(
            emulator,
            case,
            "ListTasks",
            &json!({
                "cluster": cluster,
                "startedBy": started_by_rule(rule),
                "desiredStatus": desired,
            }),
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

/// Look again until `rule` has launched a task, and answer the revisions those tasks run.
///
/// The wait is for the CONDITION — the run is made as the delivery is, and the placement is
/// what this row is about — and the budget is generous: what is asserted is that the task was
/// placed, never how fast this host runs.
async fn launched_revisions(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    rule: &str,
) -> Vec<String> {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let tasks = tasks_of_rule(emulator, case, cluster, rule).await;
        if !tasks.is_empty() {
            return tasks
                .iter()
                .map(|task| task["taskDefinitionArn"].as_str().unwrap_or("").to_string())
                .collect();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the rule's target to launch a task within \
             {TASK_LAUNCH_BUDGET:?}, got none; EventBridge recorded {:?}",
            invocations(emulator)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn the_run_is_authorized_on_the_revision_the_reference_resolves_to() {
    let setup = "the family the rows run";
    let emulator = emulator();
    let subnet = given_routed_subnet(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    // Two revisions of ONE family, so a reference that names no revision has a latest one to
    // resolve to and a reference that pins the older one resolves to something else.
    let first = given_revision(&emulator, setup, FAMILY, None).await;
    let second = given_revision(&emulator, setup, FAMILY, None).await;
    assert_ne!(
        first, second,
        "setup: the two registrations must be two revisions of the family, got {first} twice"
    );
    let scene = Scene {
        family_arn: family_arn_of(&first),
        revisions: vec![first, second],
        cluster: cluster.clone(),
    };

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let rule = format!("ecs-reference-form-{index}");
        let role = given_target_role(
            &emulator,
            case,
            &format!("events-reference-form-{index}"),
            &run_grant(&(row.granted)(&scene)),
        )
        .await;
        given_rule(
            &emulator,
            &rule,
            json!([{
                "Id": "the-task",
                "Arn": cluster,
                "RoleArn": role,
                "EcsParameters": {
                    "TaskDefinitionArn": (row.reference)(&scene),
                    "TaskCount": 1,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "awsvpcConfiguration": {
                            "Subnets": [subnet],
                            "AssignPublicIp": "ENABLED",
                        },
                    },
                },
            }]),
        )
        .await;
        publish_event(&emulator, case).await;
        match row.runs {
            Some(revision) => {
                let wanted = scene.revisions[revision - 1].clone();
                let launched = launched_revisions(&emulator, case, &cluster, &rule).await;
                assert_eq!(
                    launched,
                    vec![wanted.clone()],
                    "case {case:?}: expected exactly one task running {wanted}, got {launched:?}; \
                     EventBridge recorded {:?}",
                    invocations(&emulator)
                );
            }
            None => {
                // The delivery is made inside `PutEvents`, so a run the policies withheld is
                // already withheld by the time that call answers: nothing is waited for.
                let launched = tasks_of_rule(&emulator, case, &cluster, &rule).await;
                assert!(
                    launched.is_empty(),
                    "case {case:?}: expected no task at all, got {launched:?}; EventBridge \
                     recorded {:?}",
                    invocations(&emulator)
                );
            }
        }
    }
}
