// SPDX-License-Identifier: CC0-1.0

//! The OTHER place a container definition writes a Secrets Manager reference: the
//! `secretOptions` of its `logConfiguration`. Driven end to end over the wire with Secrets
//! Manager and CloudWatch Logs mounted beside Amazon ECS on ONE shared engine — the document is
//! stored through the owning service's own API, and every verdict is read back through
//! `DescribeTaskDefinition`, `DescribeTasks` and the stream the container's own configuration
//! names.
//!
//! RULE: every secret reference a revision lists is retrieved as the task's execution role
//! BEFORE any container of the task is created — a container's own `secrets`, "the secrets to
//! pass to the container", and the `secretOptions` of its log configuration, "the secrets to
//! pass to the log configuration" — and a reference may write a JSON key after the secret's ARN
//! ("you can also specify a specific JSON key within the secret"), whose value is what that
//! reference resolves to. So, whichever of the two members a reference is written in:
//!
//! * it comes back from `RegisterTaskDefinition` and `DescribeTaskDefinition` byte for byte,
//!   selectors and all — the stored revision is the reference, not a normalisation of it;
//! * a reference that resolves lets the launch RUN: the task reaches `STOPPED` with
//!   `Task$stopCode` `EssentialContainerExited` and its container's own `exitCode`;
//! * a `secretOptions` entry configures the LOG DRIVER rather than the container's
//!   environment, so its `name` is no environment variable of the container's program, while a
//!   `secrets` entry's name is;
//! * and a reference whose selector names a key the retrieved document does not state resolves
//!   to NOTHING, so the agent has no resource to give the driver: the task runs nothing and is
//!   stopped at the instant it would otherwise have started, with the stop of a task that never
//!   ran, the agent's account of the resource it could not retrieve, no `startedAt`, no
//!   container `exitCode` and no stream in the group its configuration names.
//!
//! The resolving rows differ along the FORM the selector is written in (no selector at all,
//! a key with both version positions written empty, a key with no position written after it, a
//! key beside the staging label of the version a read naming none is served) and along WHICH
//! key of the document it names. The refused rows differ along WHY the document states no such
//! key: a name it does not state at all, a name differing from a stated one only in letter
//! case, and a name stated only inside another key's nested object.
//!
//! The fixed text of the stop's reason is spelled out here rather than imported, so a wrong
//! wording in the implementation cannot make a test pass. Nothing here reaches into a state
//! struct, nothing asserts on how long anything took, and every clock-owed move is POLLED for
//! until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, list, logs, ok,
    poll_until, present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT,
    SIGNED_REGION,
};

/// The log group every container below delivers to, and the `awslogs-stream-prefix` they
/// configure — so the first segment of every stream they deliver to.
const LOG_GROUP: &str = "/emulator/ecs/log-configuration-secret-options";
const STREAM_PREFIX: &str = "ecs";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The secret every reference below names, and the document it holds: two keys stated at the
/// top level and one stated only inside a nested object.
const SECRET_NAME: &str = "log-driver-credentials";
const DOCUMENT: &str =
    "{\"USERNAME\":\"driver-user\",\"TOKEN\":\"driver-token\",\"NESTED\":{\"INNER\":\"inner\"}}";

/// One key of that document, and the value it states.
const SELECTED_KEY: &str = "TOKEN";
const SELECTED_VALUE: &str = "driver-token";

/// The staging label Secrets Manager carries on the version a read naming none is served.
const STAGE_CURRENT: &str = "AWSCURRENT";

/// `Secret$name` of the `secretOptions` entry: the log-driver option it fills, which is NOT an
/// environment variable of the container's program.
const OPTION_NAME: &str = "token";

/// `Secret$name` of the container's own `secrets` entry: the environment variable its program
/// IS given the value under.
const VARIABLE_NAME: &str = "INJECTED";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task whose essential container ran and exited, and of one Amazon ECS
/// could not launch the containers of at all
/// (`smithy_query(query="shape",shape="TaskStopCode")` -> EssentialContainerExited,
/// InfrastructureHealth, ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart,
/// TerminationNotice, UserInitiated).
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The fixed text of the `stoppedReason` the agent words for an execution resource it could
/// not retrieve from Secrets Manager, spelled out rather than imported.
const RESOURCE_INITIALIZATION_ERROR: &str =
    "ResourceInitializationError: unable to pull secrets or registry auth: execution resource \
     retrieval failed: unable to retrieve secret from asm: service call has been retried 1 \
     time(s): ";

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the secret every reference
/// names — and CloudWatch Logs, which the containers' output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, so every row here turns on what its reference SELECTS and on
/// where it is written.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // A Fargate task is allocated its own elastic network interface in a subnet of the
    // account, so the placement below resolves against Amazon VPC's records.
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Create the one secret of a run through Secrets Manager's OWN API and answer the ARN it was
/// allocated — the ARN every reference below names it by.
async fn create_secret(router: &MultiServiceRouter, case: &str) -> String {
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
            "SecretString": DOCUMENT,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Create the log group every container of a run delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(router, "CreateLogGroup", json!({ "logGroupName": LOG_GROUP })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// The task execution role every revision below declares — a revision carrying `secrets` or
/// `secretOptions` has to name one — against which this account's IAM holds no record at all,
/// so no gate over a role's documents decides anything for these launches.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/log-configuration-secret-options-exec")
}

/// The program every container of this suite runs: it writes what the launch put in its
/// environment under both names, so what the container really saw is read back off its own
/// output — the value of its `secrets` entry, and whatever the `secretOptions` entry's name
/// expands to, which for a log-driver option is nothing.
fn program() -> String {
    format!("echo \"injected=${VARIABLE_NAME} option=[${OPTION_NAME}]\"")
}

/// Register one revision of `family` whose single container takes the whole document under
/// [`VARIABLE_NAME`] and whose `awslogs` configuration takes `option_reference` as the
/// log-driver option [`OPTION_NAME`] — and assert both references come back BYTE FOR BYTE,
/// selectors and all, from the registration and from `DescribeTaskDefinition`, and that they
/// are distinct.
/// `also_in_environment` adds a `secrets` entry of its OWN under the same name the log-driver
/// option carries, selecting one key of the document: that is what tells the empty option the
/// program reports apart from a name the shell could not expand at all.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    secret_arn: &str,
    option_reference: &str,
    also_in_environment: bool,
    case: &str,
) {
    let mut secrets = vec![json!({ "name": VARIABLE_NAME, "valueFrom": secret_arn })];
    if also_in_environment {
        secrets.push(json!({
            "name": OPTION_NAME,
            "valueFrom": format!("{secret_arn}:{SELECTED_KEY}::"),
        }));
    }
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role_arn(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", program()],
                "secrets": secrets,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                    "secretOptions": [
                        { "name": OPTION_NAME, "valueFrom": option_reference },
                    ],
                },
            }],
        }),
        case,
    )
    .await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    for body in [&registered, &described] {
        let container = &body["taskDefinition"]["containerDefinitions"][0];
        assert_eq!(
            container["secrets"][0]["valueFrom"],
            json!(secret_arn),
            "case {case:?}: expected {secret_arn:?} back byte for byte, got {body}"
        );
        assert_eq!(
            container["logConfiguration"]["secretOptions"][0]["valueFrom"],
            json!(option_reference),
            "case {case:?}: expected {option_reference:?} back byte for byte, got {body}"
        );
        assert_eq!(
            container["logConfiguration"]["secretOptions"][0]["name"],
            json!(OPTION_NAME),
            "case {case:?}: expected the log-driver option's own name back, got {body}"
        );
    }
}

/// Launch one standalone Fargate task of `family` in `cluster` and answer its ARN.
async fn run_task(router: &MultiServiceRouter, cluster: &str, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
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
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
}

/// Read one task again until its `lastStatus` is `STOPPED`, and answer it.
async fn stopped_task(router: &MultiServiceRouter, cluster: &str, arn: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        &format!("the task {arn} to reach {STOPPED}"),
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [arn] }),
                case,
            )
        },
        |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
    )
    .await;
    body["tasks"][0].clone()
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own
/// `awslogs-stream-prefix` documentation states. Spelled out rather than imported.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages CloudWatch Logs holds in that stream, oldest first. An unknown stream reads as
/// no messages, which is what a stream nothing was delivered to holds.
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

/// The streams the log group holds for one task's container — none for a task whose container
/// never started.
async fn streams_of(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "DescribeLogStreams",
        json!({ "logGroupName": LOG_GROUP, "logStreamNamePrefix": stream_of(task_arn) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeLogStreams to answer 200, got {status} with {body}"
    );
    body["logStreams"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the refused table: what the `secretOptions` reference writes after the secret's
/// ARN, and the clause of the agent's account that says what could not be produced.
struct Refused {
    case: &'static str,
    /// The selectors written after the secret's ARN.
    selector: String,
    /// What the stop's reason states about the key it could not read.
    expected_failure: String,
}

/// RULE, the resolving half: a `secretOptions` reference is retrieved like any other reference
/// of the revision, whatever selector it carries, so the launch RUNS — and the option's own
/// name is no environment variable of the container's program.
#[tokio::test]
async fn resolved_log_driver_secret_options_let_the_launch_run_without_entering_the_environment() {
    let case = "a log configuration's secretOptions reference that resolves";
    let router = emulator();
    let cluster = "logdriversecretoptions";
    create_cluster(&router, cluster, case).await;
    create_log_group(&router, case).await;
    let secret_arn = create_secret(&router, case).await;

    // Each row writes its selectors after the secret's own ARN.
    let rows: [(&str, String); 4] = [
        (
            "no selector at all, which is the whole document as the option's value",
            String::new(),
        ),
        (
            "a json key with both version positions written empty",
            ":TOKEN::".to_string(),
        ),
        (
            "a json key with no position written after it",
            ":USERNAME".to_string(),
        ),
        (
            "a json key beside the staging label of the version a read naming none is served",
            format!(":TOKEN:{STAGE_CURRENT}:"),
        ),
    ];
    let rows = rows.as_slice();

    // Every row's task is launched FIRST and polled afterwards: the runs happen in parallel in
    // the one emulator, so the suite waits for the longest of them rather than for their sum.
    let mut launched: Vec<(&str, String)> = Vec::new();
    for (index, (row_case, selector)) in rows.iter().enumerate() {
        let family = format!("logoptionresolved{index}");
        register(
            &router,
            &family,
            &secret_arn,
            &format!("{secret_arn}{selector}"),
            false,
            row_case,
        )
        .await;
        launched.push((row_case, run_task(&router, cluster, &family, row_case).await));
    }

    for (case, task_arn) in &launched {
        let case = *case;
        let task = stopped_task(&router, cluster, task_arn, case).await;
        assert_eq!(
            string(&task, "stopCode", case),
            ESSENTIAL_CONTAINER_EXITED,
            "case {case:?}: expected the stop of a task that RAN, got {task}"
        );
        let exit_code = present_count(&container_of(&task, CONTAINER, case), "exitCode", case);
        assert_eq!(
            exit_code,
            Some(0),
            "case {case:?}: expected the container to exit 0, got {exit_code:?} in {task}"
        );
        let events = delivered(&router, task_arn).await;
        assert_eq!(
            events,
            vec![format!("injected={DOCUMENT} option=[]")],
            "case {case:?}: expected the container to report its own secret and an empty \
             log-driver option in {}, got {events:?}",
            stream_of(task_arn)
        );
    }
}

/// RULE, the same half read from the other side: the name a `secretOptions` entry carries is no
/// environment variable BECAUSE it configures the log driver — not because a name of that
/// spelling cannot reach a container's program. The SAME name, written as a `secrets` entry of
/// the container as well, is in that program's environment with the value its own selector
/// names, beside the log-driver option of that name.
#[tokio::test]
async fn the_same_name_written_as_a_container_secret_does_reach_the_program() {
    let case = "one name written as a log-driver option and as a container secret at once";
    let router = emulator();
    let cluster = "logoptionandsecret";
    create_cluster(&router, cluster, case).await;
    create_log_group(&router, case).await;
    let secret_arn = create_secret(&router, case).await;

    let family = "logoptionalsosecret";
    register(
        &router,
        family,
        &secret_arn,
        &format!("{secret_arn}:{SELECTED_KEY}::"),
        true,
        case,
    )
    .await;
    let task_arn = run_task(&router, cluster, family, case).await;

    let task = stopped_task(&router, cluster, &task_arn, case).await;
    let exit_code = present_count(&container_of(&task, CONTAINER, case), "exitCode", case);
    assert_eq!(
        exit_code,
        Some(0),
        "case {case:?}: expected the container to exit 0, got {exit_code:?} in {task}"
    );
    let events = delivered(&router, &task_arn).await;
    assert_eq!(
        events,
        vec![format!("injected={DOCUMENT} option=[{SELECTED_VALUE}]")],
        "case {case:?}: expected the container to report the value its own secrets entry \
         selects under that name in {}, got {events:?}",
        stream_of(&task_arn)
    );
}

/// RULE, the other half: a `secretOptions` selector naming a key the retrieved document does
/// not state resolves to nothing, so the launch runs nothing and the task is stopped as one
/// that never ran, with the agent's account naming the key and the secret.
#[tokio::test]
async fn a_log_driver_secret_option_selecting_an_unstated_key_stops_the_task_before_it_runs() {
    let case = "a log configuration's secretOptions reference that resolves to nothing";
    let router = emulator();
    let cluster = "unresolvedlogoptions";
    create_cluster(&router, cluster, case).await;
    create_log_group(&router, case).await;
    let secret_arn = create_secret(&router, case).await;

    let rows = [
        Refused {
            case: "a key the document does not state at all",
            selector: ":API_TOKEN::".to_string(),
            expected_failure: format!("json key API_TOKEN not found in secret: {secret_arn}"),
        },
        Refused {
            case: "a key differing from a stated one only in letter case",
            selector: ":Token::".to_string(),
            expected_failure: format!("json key Token not found in secret: {secret_arn}"),
        },
        Refused {
            case: "a key stated only inside another key's nested object",
            selector: ":INNER:".to_string(),
            expected_failure: format!("json key INNER not found in secret: {secret_arn}"),
        },
    ];
    let rows = rows.as_slice();

    let mut launched: Vec<(&Refused, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let family = format!("logoptionunresolved{index}");
        register(
            &router,
            &family,
            &secret_arn,
            &format!("{secret_arn}{}", row.selector),
            false,
            row.case,
        )
        .await;
        launched.push((row, run_task(&router, cluster, &family, row.case).await));
    }

    for (row, task_arn) in &launched {
        let case = row.case;
        let task = stopped_task(&router, cluster, task_arn, case).await;
        assert_eq!(
            task["stopCode"],
            json!(TASK_FAILED_TO_START),
            "case {case:?}: expected stopCode {TASK_FAILED_TO_START}, got {task}"
        );
        let reason = string(&task, "stoppedReason", case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
            "case {case:?}: expected a reason beginning {RESOURCE_INITIALIZATION_ERROR:?}, got \
             {reason:?}"
        );
        assert!(
            reason.contains(&row.expected_failure),
            "case {case:?}: expected the reason to state {:?}, got {reason:?}",
            row.expected_failure
        );
        // A task that never started carries no `startedAt` and no container outcome: nothing
        // ran, so there is nothing for either to report.
        assert_absent(&task, "startedAt", case);
        let exit_code = present_count(&container_of(&task, CONTAINER, case), "exitCode", case);
        assert_eq!(
            exit_code, None,
            "case {case:?}: a container that never ran reports no exitCode, got {exit_code:?} \
             in {task}"
        );
        let streams = streams_of(&router, task_arn, case).await;
        assert!(
            streams.is_empty(),
            "case {case:?}: nothing is delivered for a container that never started, the group \
             held {streams:?}"
        );
    }
}
