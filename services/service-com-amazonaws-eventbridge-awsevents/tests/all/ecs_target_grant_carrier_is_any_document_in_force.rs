// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` LAUNCH DIFFERENTIAL of two Amazon ECS task targets of one rule, read
//! across the CARRIER the invocation role's permissions arrive on.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task
//! its `EcsParameters` describe in that cluster (`Target$EcsParameters` "contains the Amazon
//! ECS task definition and task count to be used, if the event target is an Amazon ECS task"),
//! acting as the role the target names (`Target$RoleArn`, "the IAM role to be used for this
//! target when the rule is triggered") — which performs `ecs:RunTask` on the revision the
//! reference resolves to and HANDS Amazon ECS the roles that task assumes, so it needs
//! `iam:PassRole` on each of them ("to pass a role to a service, a user must have permission to
//! pass the role to the service"). That decision is taken WHEN THE RULE FIRES, against every
//! identity-based document then in force on the role — the inline role policies and the
//! customer-managed policies attached to it alike, which is what "identity-based policies ...
//! can be managed policies or inline policies" means — so what decides a launch is the
//! permission GRANTED and never the carrier it is attached by, nor anything asked at
//! registration. Therefore, whichever carrier the two grants arrive on: `PutTargets` accepts
//! both targets (`FailedEntryCount` 0) however little either role may do; each matching event
//! launches ONE task for the target whose documents carry both grants, which Amazon ECS reports
//! carrying the command the target's `InputTransformer` rendered and whose container's `awslogs`
//! driver "sends container logs to Amazon CloudWatch Logs"; the otherwise identical target whose
//! documents carry only the run launches nothing at all; and granting the hand-over on that same
//! carrier makes that same target launch for the NEXT event, never for the events published
//! before the grant.
//!
//! What this suite adds over its siblings: `ecs_target_pass_role_differential_logs` reads the
//! differential itself and `ecs_target_grant_document_shapes` varies how the two grants are
//! WORDED — both write every grant as an INLINE role policy. The rows here hold the wording
//! fixed (they reuse that suite's own two documents) and vary what those hold fixed: whether a
//! grant reaches the role inline, through a customer-managed policy attached to it, or one of
//! each, with the repair written on the row's own carrier.
//!
//! The suite lives in this crate because the decision is EventBridge's own dispatch decision,
//! and every service it reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs — is mounted
//! beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value
//! asserted is read back where a client reads it: the group the launched container's driver
//! delivered into, and Amazon ECS's own listing of the cluster's tasks.

use std::time::Instant;

use serde_json::{json, Value};

use crate::ecs_target_pass_role_differential_logs::{
    family_arn, given_execution_role, given_target_role, overridden_commands, pass_role_grant,
    put_role_policy, run_task_grant,
};
use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    described, ecs_ok, emulator, events, given_cluster, iam, invocations, xml_text, Emulator,
    DETAIL_TYPE, POLL_INTERVAL, REGION, SOURCE, TASK_LAUNCH_BUDGET,
};

/// The estate every row stands on: the cluster the runs place into, the family they run, its one
/// container, the group that container's driver delivers into, and the names IAM holds the three
/// roles under.
const CLUSTER: &str = "grant-carrier";
const FAMILY: &str = "ebecs-grant-carrier";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/grant-carrier";
const EXECUTION_ROLE_NAME: &str = "grant-carrier-execution";
const CONTROL_ROLE_NAME: &str = "grant-carrier-good";
const GATED_ROLE_NAME: &str = "grant-carrier-bad";

/// The one inline document a role of this suite carries where its row writes one.
const POLICY_NAME: &str = "invoke";

/// The names IAM holds this suite's customer-managed policies under.
const RUN_AND_PASS_POLICY: &str = "grant-carrier-run-and-pass";
const RUN_ONLY_POLICY: &str = "grant-carrier-run-only";
const PASS_ONLY_POLICY: &str = "grant-carrier-pass-only";

/// The `awslogs-stream-prefix` the container's configuration names, which with the container's
/// name and the task's id is the stream the driver delivers into.
const STREAM_PREFIX: &str = "proof";

/// The image that container starts from: a release of the public gallery's `busybox`, whose
/// shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The rule both targets hang off, the two `Target$Id`s, and the markers their commands echo —
/// which is what a line in the group is read by.
const RULE: &str = "ecs-grant-carrier";
const CONTROL_TARGET: &str = "good";
const GATED_TARGET: &str = "bad";
const CONTROL_MARKER: &str = "carrier-good";
const GATED_MARKER: &str = "carrier-bad";

/// The tokens the two events of a row carry: the one published before the hand-over is granted
/// and the one published after it.
const WITHHELD_TOKEN: &str = "before-grant";
const GRANTED_TOKEN: &str = "after-grant";

/// How the permissions a row's invocation roles hold reach them.
#[derive(Debug, Clone, Copy)]
enum Carrier {
    /// Every grant inline on the role itself (`PutRolePolicy`).
    Inline,
    /// Every grant in a customer-managed policy attached to the role (`AttachRolePolicy`),
    /// with the hand-over arriving as a SECOND attachment when it is granted.
    Attached,
    /// The run inline and the hand-over in an attached customer-managed policy — one policy,
    /// attached to whichever role may make the hand-over.
    Mixed,
}

/// One row: the carrier its two roles' permissions arrive on.
struct Row {
    case: &'static str,
    carrier: Carrier,
}

const ROWS: &[Row] = &[
    Row {
        case: "both grants inline on the role",
        carrier: Carrier::Inline,
    },
    Row {
        case: "both grants in customer-managed policies attached to the role",
        carrier: Carrier::Attached,
    },
    Row {
        case: "the run inline and the hand-over in an attached customer-managed policy",
        carrier: Carrier::Mixed,
    },
];

/// RULE (see the module docs): whichever carrier the two grants arrive on, each matching event
/// launches the permitted target's task — reported by Amazon ECS and read back in the group its
/// container delivered into — and launches nothing for the target whose documents withhold the
/// hand-over, until that grant arrives on the same carrier.
#[tokio::test]
async fn the_granted_permission_decides_the_launch_however_it_is_attached() {
    for row in ROWS {
        assert_row(row).await;
    }
}

/// Drive ONE row against an emulator of its own, so a row's roles, tasks and lines are its own.
async fn assert_row(row: &Row) {
    let case = row.case;
    let emulator = emulator();
    // The placement a Fargate task that pulls a public image has to be made into, built by the
    // helper every suite of this crate places through.
    let subnet = given_routed_subnet(&emulator, case).await;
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

    // The two documents the decision is taken against, in the ONE spelling the sibling suite
    // writes them in: only where they are attached differs from row to row.
    let run = run_task_grant(&family_arn(&revision), &cluster);
    let pass = pass_role_grant(&execution_role);

    // The two roles differ in ONE grant and in nothing else: the control may hand the execution
    // role over, its twin may not — both on this row's carrier.
    let control = given_target_role(&emulator, CONTROL_ROLE_NAME).await;
    let gated = given_target_role(&emulator, GATED_ROLE_NAME).await;
    let mut handover_policy: Option<String> = None;
    match row.carrier {
        Carrier::Inline => {
            put_role_policy(
                &emulator,
                CONTROL_ROLE_NAME,
                POLICY_NAME,
                &both_grants(&run, &pass),
            )
            .await;
            put_role_policy(&emulator, GATED_ROLE_NAME, POLICY_NAME, &run).await;
        }
        Carrier::Attached => {
            let both = given_managed_policy(
                &emulator,
                case,
                RUN_AND_PASS_POLICY,
                &both_grants(&run, &pass),
            )
            .await;
            attach_role_policy(&emulator, case, CONTROL_ROLE_NAME, &both).await;
            let run_only = given_managed_policy(&emulator, case, RUN_ONLY_POLICY, &run).await;
            attach_role_policy(&emulator, case, GATED_ROLE_NAME, &run_only).await;
        }
        Carrier::Mixed => {
            put_role_policy(&emulator, CONTROL_ROLE_NAME, POLICY_NAME, &run).await;
            let only = given_managed_policy(&emulator, case, PASS_ONLY_POLICY, &pass).await;
            attach_role_policy(&emulator, case, CONTROL_ROLE_NAME, &only).await;
            handover_policy = Some(only);
            put_role_policy(&emulator, GATED_ROLE_NAME, POLICY_NAME, &run).await;
        }
    }

    // Both targets are STORED, whatever their roles may do: the hand-over is decided when the
    // rule fires, not when a target is written.
    given_rule(&emulator, case).await;
    put_targets(
        &emulator,
        case,
        json!([
            target(CONTROL_TARGET, &cluster, &control, &revision, &subnet, CONTROL_MARKER),
            target(GATED_TARGET, &cluster, &gated, &revision, &subnet, GATED_MARKER),
        ]),
    )
    .await;
    publish(&emulator, case, WITHHELD_TOKEN).await;

    // The control target launched a task that wrote its own line into the group.
    delivered(
        &emulator,
        case,
        CONTROL_MARKER,
        &proof_line(CONTROL_MARKER, WITHHELD_TOKEN),
    )
    .await;

    // The gated target launched nothing at all: no line of its marker is in the group, read as a
    // consumer reads it — the read itself has to be answered, so an unanswered one is a failure
    // of this assertion rather than an absence it could conclude from.
    let lines = held_lines(&emulator, case).await;
    assert!(
        !lines
            .iter()
            .any(|(_, message)| message.contains(GATED_MARKER)),
        "case {case:?}: no line of {GATED_MARKER:?} may reach {GROUP} before the grant, got \
         {lines:?}; EventBridge recorded {:?}",
        invocations(&emulator)
    );

    // The same two facts where Amazon ECS itself reports them: the control target's run is a task
    // of the cluster carrying the command its own transformer rendered, and the gated target has
    // no task at all.
    let commands = launched_commands(&emulator, case, &cluster).await;
    assert_eq!(
        commands,
        vec![vec![rendered_command(CONTROL_MARKER, WITHHELD_TOKEN)]],
        "case {case:?}: exactly the control target's task may be placed, carrying the command its \
         transformer rendered; EventBridge recorded {:?}",
        invocations(&emulator)
    );

    // Granting the hand-over ON THIS ROW'S CARRIER makes the SAME target launch for the next
    // event.
    match row.carrier {
        Carrier::Inline => {
            put_role_policy(
                &emulator,
                GATED_ROLE_NAME,
                POLICY_NAME,
                &both_grants(&run, &pass),
            )
            .await;
        }
        Carrier::Attached | Carrier::Mixed => {
            let arn = match handover_policy {
                Some(arn) => arn,
                None => given_managed_policy(&emulator, case, PASS_ONLY_POLICY, &pass).await,
            };
            attach_role_policy(&emulator, case, GATED_ROLE_NAME, &arn).await;
        }
    }
    publish(&emulator, case, GRANTED_TOKEN).await;
    delivered(
        &emulator,
        case,
        GATED_MARKER,
        &proof_line(GATED_MARKER, GRANTED_TOKEN),
    )
    .await;

    // Amazon ECS now reports a task for it, carrying the post-grant command — and the event it
    // was refused for launched nothing retroactively, neither a task nor a line.
    let commands = launched_commands(&emulator, case, &cluster).await;
    assert!(
        commands.contains(&vec![rendered_command(GATED_MARKER, GRANTED_TOKEN)]),
        "case {case:?}: the repaired target's task must carry the command its transformer \
         rendered, got {commands:?}; EventBridge recorded {:?}",
        invocations(&emulator)
    );
    assert!(
        !commands.contains(&vec![rendered_command(GATED_MARKER, WITHHELD_TOKEN)]),
        "case {case:?}: no task may carry the command of the event the gated target was refused \
         for, got {commands:?}"
    );
    let lines = held_lines(&emulator, case).await;
    let withheld = proof_line(GATED_MARKER, WITHHELD_TOKEN);
    assert!(
        !lines.iter().any(|(_, message)| message == &withheld),
        "case {case:?}: the event the gated target was refused for must leave no line \
         retroactively, got {withheld:?} in {lines:?}"
    );
}

/// ONE document carrying both statements: the run and the hand-over as the sibling suite words
/// them, so a row varies the carrier and nothing else.
fn both_grants(run: &str, pass: &str) -> String {
    let mut statements: Vec<Value> = Vec::new();
    for document in [run, pass] {
        let parsed: Value =
            serde_json::from_str(document).expect("the grants are written as JSON documents");
        statements.extend(parsed["Statement"].as_array().into_iter().flatten().cloned());
    }
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// A customer-managed policy called `name` holding `document`; answers the ARN IAM minted for it,
/// which is what an attachment names it by.
async fn given_managed_policy(
    emulator: &Emulator,
    case: &str,
    name: &str,
    document: &str,
) -> String {
    let (status, created) = iam(
        emulator,
        "CreatePolicy",
        &[("PolicyName", name), ("PolicyDocument", document)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreatePolicy {name} answered {status}: {created}"
    );
    xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreatePolicy {name} answered no Arn: {created}"))
}

/// Attach the managed policy `policy_arn` to the role `role_name`.
async fn attach_role_policy(emulator: &Emulator, case: &str, role_name: &str, policy_arn: &str) {
    let (status, attached) = iam(
        emulator,
        "AttachRolePolicy",
        &[("RoleName", role_name), ("PolicyArn", policy_arn)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AttachRolePolicy {policy_arn} to {role_name} answered {status}: {attached}"
    );
}

/// One `awsvpc`/Fargate revision whose single container delivers its own output through the
/// `awslogs` driver into [`GROUP`]; answers the ARN it was registered under.
///
/// The revision declares NO command: what the container runs is the override each target hands
/// over, which is what carries a rendered event value into the line the group then holds.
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

/// The rule both targets hang off, matching the events every row publishes.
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

/// One target: the shared cluster, revision and network, the role of this leg, and the
/// transformer that renders this leg's marker and the event's own token into the container's
/// command.
fn target(
    id: &str,
    cluster_arn: &str,
    role: &str,
    revision: &str,
    subnet: &str,
    marker: &str,
) -> Value {
    json!({
        "Id": id,
        "Arn": cluster_arn,
        "RoleArn": role,
        "InputTransformer": {
            "InputPathsMap": { "token": "$.detail.token" },
            "InputTemplate": json!({
                "containerOverrides": [{
                    "name": CONTAINER,
                    "command": ["sh", "-c", format!("echo {marker}-<token>")],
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

/// The command that target's transformer renders for that event.
fn rendered_command(marker: &str, token: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("echo {}", proof_line(marker, token)),
    ]
}

/// Every event the group holds, as `(stream, message)` pairs, with the read's own status — read
/// the way a consumer of the group reads it, with `filter_pattern` narrowing the scan when one is
/// given.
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

/// Every event the group holds, for an assertion about what is NOT there: the read itself has to
/// be ANSWERED, so an absence is concluded from a listing rather than from a read that failed.
async fn held_lines(emulator: &Emulator, case: &str) -> Vec<(String, String)> {
    let (status, lines) = read_group(emulator, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: FilterLogEvents over {GROUP} answered {status}"
    );
    lines
}

/// Look again until the group carries a line whose message is EXACTLY `wanted`, read through the
/// quoted term a consumer narrows the scan of that marker's lines by.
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
async fn launched_commands(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
) -> Vec<Vec<Vec<String>>> {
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
