// SPDX-License-Identifier: CC0-1.0

//! The JSON KEY SELECTOR of a `valueFrom`, carried over BOTH members of a revision that
//! reference a Secrets Manager secret: a container's `secrets` and its log configuration's
//! `secretOptions`.
//!
//! RULE: a `valueFrom` naming a Secrets Manager secret may write a JSON key after the secret's
//! own ARN ("you can also specify a specific JSON key within the secret"), and Amazon ECS
//! retrieves that secret before the container exists and exposes the value of THAT ONE KEY —
//! the document's other keys are not exposed, and neither is the document itself. Where the
//! entry is a `secrets` entry, the value is exposed as the environment variable the entry's
//! `name` spells, and nothing else of the document reaches the container's environment; where
//! it is a `secretOptions` entry, it is "the secrets to pass to the log configuration", so it
//! configures the log driver and reaches the container's environment under NO name at all.
//! Either way a selector that selects no value — a key the retrieved document does not state,
//! or a retrieved value that is no document of keys — produces nothing for the agent to give
//! the container, so no container of the task is created: the task is stopped as one that
//! never ran, with the agent's account of the resource it could not retrieve, and nothing is
//! delivered to the log group its configuration names.
//!
//! The rows differ along what the rule generalises over: WHICH member of the revision carries
//! the selector, and WHY the selector selects nothing — a key the document does not state, a
//! key whose spelling differs from one it does state (keys are a document's own, so they are
//! matched exactly), a retrieved value that is no JSON at all, and one that is JSON but states
//! no keys.
//!
//! Driven end to end over the real operations on ONE shared engine: the secret through Secrets
//! Manager's own API, the execution role and the grant on it through IAM's own, the log group
//! through CloudWatch Logs' own, and every value asserted read back through `DescribeTasks` and
//! `GetLogEvents`. The `stoppedReason` is spelled out here rather than imported, so a wrong
//! wording in the implementation cannot make a row pass.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, iam, list, logs, ok, poll_until, present_count,
    secrets_manager, seed_awsvpc_subnets, string, ACCOUNT, SIGNED_REGION,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "secretselectormembers";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The log group it delivers to, and the first segment of the stream name its `awslogs`
/// configuration gives it.
const LOG_GROUP: &str = "/emulator/ecs/secret-selector-members";
const STREAM_PREFIX: &str = "ecs";

/// The image every revision starts from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The role every revision names as its task execution role.
const EXECUTION_ROLE: &str = "secretSelectorMembersExecutionRole";

/// The secret every row addresses, and the two keys the document of the running half states.
const SECRET_NAME: &str = "selector-members-credentials";
const SELECTED_KEY: &str = "PASSWORD";
const SELECTED_VALUE: &str = "pa55w0rd-with-length";
const SIBLING_KEY: &str = "USERNAME";
const SIBLING_VALUE: &str = "selector-user";

/// `Task$lastStatus` of a task that is running and of one that has stopped, and the
/// `Task$stopCode` of a task Amazon ECS could not create the containers of at all.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The document the running half's secret holds, as `CreateSecret` stored it.
fn secret_document() -> String {
    json!({ SIBLING_KEY: SIBLING_VALUE, SELECTED_KEY: SELECTED_VALUE }).to_string()
}

/// A router carrying Amazon ECS, AWS Secrets Manager, IAM and CloudWatch Logs over ONE shared
/// engine, mounted the way the production router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // A Fargate task is allocated its own elastic network interface in a subnet of the
    // account, so the placements below resolve against Amazon VPC's records.
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Which member of the revision carries the selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    /// `ContainerDefinition$secrets`: the value is exposed to the container's process as the
    /// environment variable the entry's `name` spells.
    ContainerSecrets,
    /// `LogConfiguration$secretOptions`: "the secrets to pass to the log configuration",
    /// retrieved under the same role, before the container exists, and given to the DRIVER.
    LogSecretOptions,
}

/// Create the secret holding `held` through Secrets Manager's own API, and answer the ARN it
/// allocated — what a `valueFrom` and a policy statement name it by.
async fn create_secret(router: &MultiServiceRouter, held: &str, case: &str) -> String {
    // A write that stores a value creates a version the caller names, and the modelled
    // `ClientRequestToken` is at least 32 characters long.
    let mut token = format!("{SECRET_NAME}-version-");
    while token.len() < 32 {
        token.push('0');
    }
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "SecretString": held,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Create the execution role through IAM's own API, granted the retrieval of `secret_arn` and
/// the two calls the `awslogs` driver makes under it, and answer its ARN — so what a row is
/// decided by is its SELECTOR and not a grant the launch needs.
async fn create_role(router: &MultiServiceRouter, secret_arn: &str, case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ["ecs-tasks.amazonaws.com"] },
            "Action": ["sts:AssumeRole"],
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let grants = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": ["secretsmanager:GetSecretValue"],
                "Resource": [secret_arn],
            },
            {
                "Effect": "Allow",
                "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
                "Resource": "*",
            },
        ],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyName", "selector-grants".to_string()),
            ("PolicyDocument", grants),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// Register one revision of `family` whose single container runs `program` and references
/// `value_from` under `variable` through `member`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    role: &str,
    member: Member,
    entry: (&str, &str),
    program: &str,
    case: &str,
) {
    let (variable, value_from) = entry;
    let entry = json!({ "name": variable, "valueFrom": value_from });
    let mut logging = json!({
        "logDriver": "awslogs",
        "options": {
            "awslogs-group": LOG_GROUP,
            "awslogs-region": SIGNED_REGION,
            "awslogs-stream-prefix": STREAM_PREFIX,
        },
    });
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["sh", "-c", program],
    });
    match member {
        Member::ContainerSecrets => container["secrets"] = json!([entry]),
        Member::LogSecretOptions => logging["secretOptions"] = json!([entry]),
    }
    container["logConfiguration"] = logging;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
}

/// Launch one standalone Fargate task of `family` and answer its ARN.
async fn run_task(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected RunTask to place the task, got {body}"
    );
    string(&body["tasks"][0], "taskArn", case)
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own `awslogs-stream-prefix`
/// documentation states. Spelled out here rather than imported.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages that stream holds, oldest first. A stream nothing was delivered to reads as no
/// messages, which is what a container that never started delivered.
async fn delivered(router: &MultiServiceRouter, task_arn: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream_of(task_arn),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One task, read again until it has STOPPED, and the record it stopped as.
async fn stopped(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        &format!("the task {task_arn} to reach {STOPPED}"),
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
        },
        |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
    )
    .await;
    body["tasks"][0].clone()
}

/// Everything a launch of this suite needs in place: the cluster, the log group, the secret
/// holding `held`, and the execution role granted its retrieval.
async fn prepared(router: &MultiServiceRouter, held: &str, case: &str) -> (String, String) {
    create_cluster(router, CLUSTER, case).await;
    let (status, created) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}"
    );
    let secret_arn = create_secret(router, held, case).await;
    let role = create_role(router, &secret_arn, case).await;
    (secret_arn, role)
}

/// The variable the running half's `secrets` entry spells, and the one its `secretOptions`
/// entry spells.
const SELECTED_VARIABLE: &str = "JUST_KEY";
const LOG_OPTION_VARIABLE: &str = "LOG_TOKEN";

/// The program the running half's container runs: it writes what the launch put in its
/// environment under each of the four names this suite is about — the entry's own name, the
/// `secretOptions` entry's name, and the document's two keys under their own spelling — so what
/// reached the container is read back off its own output rather than from any store.
fn report_program() -> String {
    format!(
        "echo \"just=[${SELECTED_VARIABLE}] option=[${LOG_OPTION_VARIABLE}] \
         {SIBLING_KEY}=[${SIBLING_KEY}] {SELECTED_KEY}=[${SELECTED_KEY}]\""
    )
}

/// RULE, the resolving half: a `secrets` entry whose `valueFrom` selects a JSON key exposes
/// that ONE key's value under the entry's own name — not the document, and not the document's
/// other keys under their own spelling — while a `secretOptions` entry of the same container
/// selecting another key of the same document reaches the container's environment under no
/// name at all, because it configures the log driver instead.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_selected_key_reaches_its_own_variable_and_a_log_option_reaches_no_variable() {
    let case = "a container taking one selector as a secret and another as a log option";
    let router = emulator();
    let (secret_arn, role) = prepared(&router, &secret_document(), case).await;

    // One container, two entries out of the same document: one `secrets` entry selecting the
    // key the assertions are about, and one `secretOptions` entry selecting its sibling.
    let family = "selectormembersruns";
    let program = report_program();
    let logging = json!({
        "logDriver": "awslogs",
        "options": {
            "awslogs-group": LOG_GROUP,
            "awslogs-region": SIGNED_REGION,
            "awslogs-stream-prefix": STREAM_PREFIX,
        },
        "secretOptions": [{
            "name": LOG_OPTION_VARIABLE,
            "valueFrom": format!("{secret_arn}:{SIBLING_KEY}::"),
        }],
    });
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", program],
                "secrets": [{
                    "name": SELECTED_VARIABLE,
                    "valueFrom": format!("{secret_arn}:{SELECTED_KEY}::"),
                }],
                "logConfiguration": logging,
            }],
        }),
        case,
    )
    .await;

    let task_arn = run_task(&router, family, case).await;
    let settled = stopped(&router, &task_arn, case).await;
    assert_eq!(
        present_count(&settled["containers"][0], "exitCode", case),
        Some(0),
        "case {case:?}: expected the container's program to end successfully, got {settled}"
    );
    let lines = delivered(&router, &task_arn).await;
    assert_eq!(
        lines,
        vec![format!(
            "just=[{SELECTED_VALUE}] option=[] {SIBLING_KEY}=[] {SELECTED_KEY}=[]"
        )],
        "case {case:?}: expected only the selected key's value, under the entry's own name, got \
         {lines:?}"
    );
}

/// Why a row's selector selects no value at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The retrieved document states no such key.
    KeyNotStated,
    /// The retrieved value is no document of keys, so no selector names anything in it.
    NoDocument,
}

impl Failure {
    /// The agent's own account of it, which is what the task's `stoppedReason` carries after
    /// the sentence it words for an execution resource it could not retrieve.
    fn account(self, key: &str, secret_arn: &str) -> String {
        match self {
            Self::KeyNotStated => format!("json key {key} not found in secret: {secret_arn}"),
            Self::NoDocument => format!("Invalid JSON format for secret {secret_arn}"),
        }
    }
}

/// One row of the refusing table.
struct Refusal {
    case: &'static str,
    /// Which member of the revision carries the selector.
    member: Member,
    /// The value the secret holds, as `CreateSecret` stored it.
    held: &'static str,
    /// The key the selector names.
    key: &'static str,
    /// Why that selector selects nothing.
    failure: Failure,
}

/// The rows: both members, and every reason a selector selects nothing.
const REFUSALS: &[Refusal] = &[
    Refusal {
        case: "a secrets entry selecting a key the document does not state",
        member: Member::ContainerSecrets,
        held: "{\"USERNAME\":\"selector-user\",\"PASSWORD\":\"pa55w0rd-with-length\"}",
        key: "API_TOKEN",
        failure: Failure::KeyNotStated,
    },
    Refusal {
        case: "a secretOptions entry selecting a key the document does not state",
        member: Member::LogSecretOptions,
        held: "{\"USERNAME\":\"selector-user\",\"PASSWORD\":\"pa55w0rd-with-length\"}",
        key: "API_TOKEN",
        failure: Failure::KeyNotStated,
    },
    Refusal {
        case: "a secrets entry selecting a key spelled unlike the one the document states",
        member: Member::ContainerSecrets,
        held: "{\"USERNAME\":\"selector-user\",\"PASSWORD\":\"pa55w0rd-with-length\"}",
        key: "password",
        failure: Failure::KeyNotStated,
    },
    Refusal {
        case: "a secretOptions entry selecting a key of a value that is no JSON at all",
        member: Member::LogSecretOptions,
        held: "pa55w0rd-with-length",
        key: "PASSWORD",
        failure: Failure::NoDocument,
    },
    Refusal {
        case: "a secrets entry selecting a key of JSON that states no keys",
        member: Member::ContainerSecrets,
        held: "[\"PASSWORD\",\"pa55w0rd-with-length\"]",
        key: "PASSWORD",
        failure: Failure::NoDocument,
    },
];

/// The fixed text the agent words for an execution resource it could not retrieve from Secrets
/// Manager, spelled out here rather than imported: what a row's own account completes.
const RESOURCE_INITIALIZATION_ERROR: &str =
    "ResourceInitializationError: unable to pull secrets or registry auth: execution resource \
     retrieval failed: unable to retrieve secret from asm: service call has been retried 1 \
     time(s): ";

/// RULE, the refusing half: a selector that selects no value — whichever member of the
/// revision writes it, and whether the document states no such key or the retrieved value is no
/// document of keys at all — leaves the agent nothing to give the container, so no container of
/// the task is created: the task never reports `RUNNING`, it stops under `TaskFailedToStart`
/// with the agent's account of the resource it could not retrieve, its container reports no
/// `exitCode`, and nothing is delivered to the log group its configuration names.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_selector_that_selects_nothing_stops_the_task_from_either_member() {
    for (index, row) in REFUSALS.iter().enumerate() {
        let case = row.case;
        // A fresh emulator per row, so one row's secret cannot decide another's.
        let router = emulator();
        let (secret_arn, role) = prepared(&router, row.held, case).await;
        let family = format!("selectormembersrefusals{index}");
        register(
            &router,
            &family,
            &role,
            row.member,
            ("SELECTED", &format!("{secret_arn}:{}::", row.key)),
            // A program that would write a line if it ever ran, so a container that did run
            // would be told from one that never was by the stream as well as by the record.
            "echo \"ran=[$SELECTED]\"",
            case,
        )
        .await;

        let task_arn = run_task(&router, &family, case).await;
        let settled = stopped(&router, &task_arn, case).await;
        assert_eq!(
            settled["stopCode"],
            json!(TASK_FAILED_TO_START),
            "case {case:?}: expected the stop of a task that never ran, got {settled}"
        );
        assert_ne!(
            settled["lastStatus"],
            json!(RUNNING),
            "case {case:?}: a task whose values could not be retrieved never runs, got {settled}"
        );
        assert_eq!(
            present_count(&settled["containers"][0], "exitCode", case),
            None,
            "case {case:?}: a container that never ran reports no exitCode, got {settled}"
        );
        assert_eq!(
            present_count(&settled, "startedAt", case),
            None,
            "case {case:?}: a task that never ran carries no startedAt, got {settled}"
        );
        let reason = string(&settled, "stoppedReason", case);
        let expected = format!(
            "{RESOURCE_INITIALIZATION_ERROR}{}",
            row.failure.account(row.key, &secret_arn)
        );
        assert_eq!(
            reason, expected,
            "case {case:?}: expected the stoppedReason {expected:?}, got {reason:?}"
        );
        let lines = delivered(&router, &task_arn).await;
        assert!(
            lines.is_empty(),
            "case {case:?}: nothing is delivered for a container that never started, got \
             {lines:?}"
        );
    }
}
