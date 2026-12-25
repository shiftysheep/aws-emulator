// SPDX-License-Identifier: CC0-1.0

//! The Secrets Manager json-key selector read through EVERY call that PLACES a task, not only
//! the one a client reaches for first.
//!
//! RULE: a container definition's `secrets` are retrieved before that container exists and
//! each entry's value is exposed to the container's program as the environment variable the
//! entry's `name` spells — `Secret$valueFrom` is "the secret to expose to the container … the
//! full ARN of the Secrets Manager secret", and "you can also specify a specific JSON key
//! within the secret", written after that ARN as
//! `<secret-arn>:<json-key>:<version-stage>:<version-id>`. So a reference naming the secret
//! ALONE exposes the whole string it holds, a reference whose selector names a key the
//! retrieved document states exposes only that key's value, and a reference whose selector
//! names a key the document does not state produces no value at all, which stops the task
//! before any container of it runs. That retrieval belongs to the TASK, so it holds of every
//! task this service places, whichever call placed it.
//!
//! What this pins beside `container_secret_selector_differential`,
//! `container_secret_selector_launch_wave` and `container_secret_json_key_probe`, which read
//! the same two halves over `RunTask` alone: the rows here differ along the PATH that placed
//! the task — `RunTask`, which "starts a new task using the specified task definition";
//! `StartTask`, which "starts a new task from the specified task definition on the specified
//! container instance"; and the SERVICE SCHEDULER, which "runs and maintains your desired
//! number of tasks from a specified task definition" — and along the launch TYPE that carries
//! them, the EC2 capacity registered to the cluster rather than Fargate. A selector honoured
//! on one of those paths and ignored on another would leave a client injecting the whole
//! document where it asked for one key, with nothing in the response to say so.
//!
//! Driven end to end over the real operations on ONE shared engine: the document is stored
//! through Secrets Manager's own API, the references are read back through
//! `DescribeTaskDefinition`, every verdict through `DescribeTasks`, and what the container
//! itself saw out of the `awslogs` stream its own log configuration names, through CloudWatch
//! Logs' own `GetLogEvents`. Nothing asserts on how long anything took — every clock-owed move
//! is polled for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, container_of, create_cluster, list, logs, ok, poll_until, present_count,
    register_capacity, secrets_manager, string, ACCOUNT, SIGNED_REGION,
};

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The log group every container of this suite delivers to, created through CloudWatch Logs'
/// own API before any task is placed, and the first segment of the stream names the `awslogs`
/// driver composes under it.
const LOG_GROUP: &str = "/emulator/ecs/secret-selector-launch-paths";
const STREAM_PREFIX: &str = "ecs";

/// The image every revision starts from.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The environment variables the two entries of the one container are exposed as: the whole
/// document, and the one key the selector names out of it.
const WHOLE: &str = "WHOLE";
const JUST_KEY: &str = "JUST_KEY";

/// The document the one secret of this suite holds, as `CreateSecret` stores it — kept as a
/// literal so the length the container reports for it is the length of what was stored.
const DOCUMENT: &str = "{\"USERNAME\":\"paths-user\",\"PASSWORD\":\"pa55w0rd-only-this\"}";

/// The key the resolving selector names, and the value that key states.
const SELECTED_KEY: &str = "PASSWORD";
const SELECTED_VALUE: &str = "pa55w0rd-only-this";

/// A key [`DOCUMENT`] does not state, which is what the refused rows select.
const ABSENT_KEY: &str = "API_TOKEN";

/// `Task$lastStatus` of a task that has stopped, and the two `Task$stopCode` values these rows
/// turn on (`smithy_query(query="shape",shape="TaskStopCode")`: the stop of a task whose
/// essential container ran and exited, and the stop of a task Amazon ECS never created the
/// containers of).
const STOPPED: &str = "STOPPED";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class the agent's account of an execution resource it could not retrieve opens with,
/// spelled out here rather than imported so a wrong wording in the implementation cannot make
/// this suite pass.
const RESOURCE_INITIALIZATION_ERROR: &str = "ResourceInitializationError";

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the document both
/// references name — and CloudWatch Logs, which the container's output is delivered to, over
/// ONE shared engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, and an account whose IAM holds no record for the role these
/// revisions name shows nothing about that role — which leaves every row here turning on the
/// path that placed its task and on nothing else.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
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

/// The task execution role every revision below declares: a revision whose container takes
/// `secrets` names the role the agent retrieves them as, and this account's IAM holds no
/// record for THIS one.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secretSelectorLaunchPathsRole")
}

/// The program EVERY container of this suite runs: it reports what each of the two entries
/// exposed and how many characters each value has — the two lengths a client compares to see
/// that the selector narrowed the reference — and ends with a status of its own for each way
/// the injection could have gone wrong.
fn probe_program() -> String {
    format!(
        "set -e\n\
         if [ -z \"${JUST_KEY}\" ]; then exit 4; fi\n\
         case \"${WHOLE}\" in {{*) ;; *) exit 5;; esac\n\
         if [ \"${JUST_KEY}\" = \"${WHOLE}\" ]; then exit 3; fi\n\
         case \"${WHOLE}\" in *\"\\\"{SELECTED_KEY}\\\":\\\"${JUST_KEY}\\\"\"*) ;; *) exit 8;; esac\n\
         echo \"marker just_key_len=${{#{JUST_KEY}}} whole_len=${{#{WHOLE}}}\"\n\
         exit 0\n"
    )
}

/// The one line a container that was given both values writes.
fn marker_line() -> String {
    format!(
        "marker just_key_len={} whole_len={}",
        SELECTED_VALUE.chars().count(),
        DOCUMENT.chars().count()
    )
}

/// Everything a launch of this suite needs in place: the cluster, ONE container instance
/// registered into it for the EC2 capacity these placements run on, the log group every
/// container delivers to, and the secret both references name. Answers the container
/// instance's ARN and the ARN Secrets Manager allocated the secret.
async fn prepared(router: &MultiServiceRouter, cluster: &str, case: &str) -> (String, String) {
    create_cluster(router, cluster, case).await;
    let instance_arn = register_capacity(router, cluster, case).await;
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
    let mut token = format!("{cluster}-secret-version-");
    while token.len() < 32 {
        token.push('0');
    }
    let secret = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": format!("{cluster}-credentials"),
            "SecretString": DOCUMENT,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    (instance_arn, string(&secret, "ARN", case))
}

/// Register one EC2 revision of `family` whose single container takes the whole document under
/// [`WHOLE`] and the key `selector` names under [`JUST_KEY`], asserting both references come
/// back from `DescribeTaskDefinition` exactly as registered, and answer its ARN.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    secret_arn: &str,
    selector: &str,
    case: &str,
) -> String {
    let entries = json!([
        { "name": WHOLE, "valueFrom": secret_arn },
        { "name": JUST_KEY, "valueFrom": format!("{secret_arn}:{selector}::") },
    ]);
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "executionRoleArn": execution_role_arn(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "command": ["sh", "-c", probe_program()],
                "secrets": entries,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
    let revision = string(&registered["taskDefinition"], "taskDefinitionArn", case);
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": revision }),
        case,
    )
    .await;
    let read_back = &described["taskDefinition"]["containerDefinitions"][0]["secrets"];
    assert_eq!(
        read_back, &entries,
        "case {case:?}: expected both references back as registered, got {read_back}"
    );
    revision
}

/// The call that PLACES a task of a revision — the dimension this suite's rows differ along.
#[derive(Clone, Copy, Debug)]
enum Launch {
    /// `RunTask`, which places a standalone task on the cluster's own capacity.
    RunTask,
    /// `StartTask`, which places one on the container instance the caller NAMES.
    StartTask,
    /// The service scheduler, which places and maintains a service's tasks.
    Scheduler,
}

impl Launch {
    /// How a row names the path it took, for the case label every assertion carries.
    fn label(self) -> &'static str {
        match self {
            Self::RunTask => "RunTask",
            Self::StartTask => "StartTask",
            Self::Scheduler => "the service scheduler",
        }
    }
}

/// Place ONE task of `revision` through `path` and answer its ARN: for the scheduler, the first
/// task the service it creates places, looked for until it is listed.
async fn placed(
    router: &MultiServiceRouter,
    path: Launch,
    cluster: &str,
    revision: &str,
    instance_arn: &str,
    name: &str,
    case: &str,
) -> String {
    match path {
        Launch::RunTask => {
            let body = ok(
                router,
                "RunTask",
                json!({
                    "cluster": cluster,
                    "taskDefinition": revision,
                    "launchType": "EC2",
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
        Launch::StartTask => {
            let body = ok(
                router,
                "StartTask",
                json!({
                    "cluster": cluster,
                    "taskDefinition": revision,
                    "containerInstances": [instance_arn],
                }),
                case,
            )
            .await;
            assert!(
                list(&body, "failures", case).is_empty(),
                "case {case:?}: expected StartTask to place the task, got {body}"
            );
            string(&body["tasks"][0], "taskArn", case)
        }
        Launch::Scheduler => {
            ok(
                router,
                "CreateService",
                json!({
                    "cluster": cluster,
                    "serviceName": name,
                    "taskDefinition": revision,
                    "desiredCount": 1,
                    "launchType": "EC2",
                    "deploymentConfiguration": {
                        "deploymentCircuitBreaker": { "enable": false, "rollback": false },
                    },
                }),
                case,
            )
            .await;
            let listed = poll_until(
                case,
                &format!("the service {name} to place a task"),
                || async { json!(service_task_arns(router, cluster, name, case).await) },
                |arns| arns.as_array().is_some_and(|arns| !arns.is_empty()),
            )
            .await;
            listed[0]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a task ARN, got {listed}"))
                .to_string()
        }
    }
}

/// The tasks one service holds, whichever status they are on their way to — a task the
/// scheduler placed is on its way to `RUNNING` until it stops, and on its way to `STOPPED`
/// after.
async fn service_task_arns(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    case: &str,
) -> Vec<Value> {
    let mut arns = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let listed = ok(
            router,
            "ListTasks",
            json!({
                "cluster": cluster,
                "serviceName": service,
                "desiredStatus": desired,
            }),
            case,
        )
        .await;
        arns.extend(list(&listed, "taskArns", case));
    }
    arns
}

/// One task once it has SETTLED, looked for until it has: where a task is left is the clock's,
/// so this waits for the terminal status rather than for a span.
async fn settled_task(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> Value {
    let body = poll_until(
        case,
        &format!("the task {task_arn} to reach {STOPPED}"),
        || async {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [task_arn] }),
                case,
            )
            .await
        },
        |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
    )
    .await;
    body["tasks"][0].clone()
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming that driver's own
/// `awslogs-stream-prefix` documentation states. Spelled out here rather than imported, so a
/// wrong naming in the implementation cannot make a row pass.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages that stream holds, oldest first — none for a stream nothing was delivered to,
/// which a read of a stream that does not exist answers as well.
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

/// That stream once the container's line has been delivered to it, looked for until it has:
/// delivery is the driver's, so this waits for the line rather than for a span.
async fn delivered_lines(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let lines = poll_until(
        case,
        &format!("the container's own line in {}", stream_of(task_arn)),
        || async { json!(delivered(router, task_arn).await) },
        |lines| lines.as_array().is_some_and(|lines| !lines.is_empty()),
    )
    .await;
    lines
        .as_array()
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The paths every table below spans: one row per call that places a task.
const PATHS: [Launch; 3] = [Launch::RunTask, Launch::StartTask, Launch::Scheduler];

/// RULE, the resolving half, over every path that places a task: both entries of the container
/// resolve out of the one secret — the bare reference to the whole document, the selecting one
/// to that one key's value — so the task RUNS, its container reports the status its program
/// ended with, and the line it wrote names each value's own length.
#[tokio::test]
async fn every_launch_path_injects_only_the_selected_key() {
    let cluster = "secretpathsresolve";
    let setup = "a selector naming a key the document states, placed by every path";
    let router = emulator();
    let (instance_arn, secret_arn) = prepared(&router, cluster, setup).await;

    for (ordinal, path) in PATHS.iter().enumerate() {
        let case = format!("{} injects only the selected key", path.label());
        let case = case.as_str();
        let family = format!("secretpathsresolve{ordinal}");
        let revision = register(&router, &family, &secret_arn, SELECTED_KEY, case).await;
        let task_arn = placed(
            &router,
            *path,
            cluster,
            &revision,
            &instance_arn,
            &family,
            case,
        )
        .await;

        let settled = settled_task(&router, cluster, &task_arn, case).await;
        assert_eq!(
            settled["stopCode"],
            json!(ESSENTIAL_CONTAINER_EXITED),
            "case {case:?}: expected the stop of a task whose container ran, got {settled}"
        );
        let container = container_of(&settled, CONTAINER, case);
        assert_eq!(
            present_count(&container, "exitCode", case),
            Some(0),
            "case {case:?}: expected the probe to end successfully, got {settled}"
        );
        let lines = delivered_lines(&router, &task_arn, case).await;
        assert_eq!(
            lines,
            vec![marker_line()],
            "case {case:?}: expected the probe to report each reference's own value, got \
             {lines:?}"
        );
    }
}

/// RULE, the other half, over those same paths: an entry whose selector names a key the
/// retrieved document does not state produces no value, so the task is stopped before any
/// container of it runs — whichever call placed it, and even though the bare reference beside
/// it resolves.
#[tokio::test]
async fn every_launch_path_stops_a_task_whose_selector_names_no_value() {
    let cluster = "secretpathsrefuse";
    let setup = "a selector naming a key the document does not state, placed by every path";
    let router = emulator();
    let (instance_arn, secret_arn) = prepared(&router, cluster, setup).await;

    for (ordinal, path) in PATHS.iter().enumerate() {
        let case = format!("{} stops a task whose selector names no value", path.label());
        let case = case.as_str();
        let family = format!("secretpathsrefuse{ordinal}");
        let revision = register(&router, &family, &secret_arn, ABSENT_KEY, case).await;
        let task_arn = placed(
            &router,
            *path,
            cluster,
            &revision,
            &instance_arn,
            &family,
            case,
        )
        .await;

        let settled = settled_task(&router, cluster, &task_arn, case).await;
        assert_eq!(
            settled["stopCode"],
            json!(TASK_FAILED_TO_START),
            "case {case:?}: expected the stop of a task that never ran, got {settled}"
        );
        assert_absent(&settled, "startedAt", case);
        let container = container_of(&settled, CONTAINER, case);
        assert_absent(&container, "exitCode", case);
        let reason = string(&settled, "stoppedReason", case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR)
                && reason.contains(ABSENT_KEY)
                && reason.contains(&secret_arn),
            "case {case:?}: expected the agent's account of the resource it could not retrieve, \
             naming the key and the secret, got {reason:?}"
        );
        let lines = delivered(&router, &task_arn).await;
        assert!(
            lines.is_empty(),
            "case {case:?}: nothing is delivered for a container that never started, got \
             {lines:?}"
        );
    }
}
