// SPDX-License-Identifier: CC0-1.0

//! SEVERAL launches that take ONE Secrets Manager document through different `secrets`
//! selectors, all placed before any of them has settled: each task reaches its OWN terminal
//! verdict, whatever the launches running beside it resolved to.
//!
//! RULE: every `secrets` entry of a container definition is resolved on its own, out of the
//! value the owning service holds, before that container exists — `Secret$valueFrom` is "the
//! secret to expose to the container … the full ARN of the Secrets Manager secret", and "you
//! can also specify a specific JSON key within the secret", written after that ARN as
//! `<secret-arn>:<json-key>:<version-stage>:<version-id>`. So a reference naming the secret
//! ALONE exposes the whole string it holds, a reference whose selector names a key the
//! retrieved document states exposes only the value of that one key, and a reference whose
//! selector names a key the document does not state produces no value at all, which stops the
//! task before any container of it runs. Each of those verdicts belongs to the LAUNCH it was
//! produced for: a launch that resolves nothing neither stalls nor infects a launch resolving
//! beside it, and every one of them settles into its own terminal status.
//!
//! What this pins beside `container_secret_selector_differential`, which drives one table of
//! selectors at a time: the two halves of the differential are launched TOGETHER over one
//! secret, which is the shape a client drives when it compares them — the resolving launches
//! still run their programs and report what each entry held, and the refused ones still stop
//! as tasks that never ran, with the account of their own key.
//!
//! The rows differ along what the rule generalises over: WHICH key of the one document the
//! selector names, the FORM of the selector (both version positions written empty, none
//! written at all, the staging label of the current version written out), the TYPE of the
//! value it names (text, a number), and WHY a document states no such key (a name it does not
//! state at all, a name that is only a prefix of one it states).
//!
//! Driven end to end over the real operations on ONE shared engine: the document through
//! Secrets Manager's own API, every value asserted read back through `DescribeTaskDefinition`,
//! `DescribeTasks` and CloudWatch Logs' own `GetLogEvents`. Nothing asserts on how long
//! anything took — every clock-owed move is polled for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, list, logs, ok,
    poll_until, present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every launch of this suite is placed in.
const CLUSTER: &str = "secretselectorwave";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The log group its output is delivered to, and the first segment of the stream names the
/// `awslogs` driver composes under it.
const LOG_GROUP: &str = "/emulator/ecs/secret-selector-wave";
const STREAM_PREFIX: &str = "ecs";

/// The image every revision starts from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The environment variable each of the two entries of one container is exposed as: the whole
/// document, and the one key the selector names out of it.
const WHOLE: &str = "WHOLE";
const JUST_KEY: &str = "JUST_KEY";

/// The ONE document every launch of this suite reads through its own selector, as
/// `CreateSecret` stores it — kept as a literal so the length the container reports for it is
/// the length of what was stored.
const DOCUMENT: &str =
    "{\"USERNAME\":\"wave-user\",\"PASSWORD\":\"pa55w0rd-only-this\",\"PORT\":5432}";

/// `Task$lastStatus` and `Task$stopCode` members this suite names (`TaskStopCode`: the stop of
/// a task whose essential container ended, and the stop of a task that never started).
const STOPPED: &str = "STOPPED";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// How the agent opens its account of an execution resource it could not retrieve.
const RESOURCE_INITIALIZATION_ERROR: &str = "ResourceInitializationError";

/// The program every container of this suite runs: it refuses the launch's own claim if the
/// selected value is the whole document, and otherwise reports what the selector exposed and
/// how long each of the two values is — the differential a client compares.
const PROGRAM: &str = "set -e\n\
                       if [ \"$JUST_KEY\" = \"$WHOLE\" ]; then exit 3; fi\n\
                       echo \"wave just_key=[$JUST_KEY] just_key_len=${#JUST_KEY} \
                       whole_len=${#WHOLE}\"\n";

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the one document every
/// reference below names — and CloudWatch Logs, which the containers' output is delivered to,
/// over ONE shared engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, and an account whose IAM holds no record for the role these
/// revisions name shows nothing about that role — which leaves every row here turning on the
/// form of its own selector and on nothing else.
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// What one launch of the wave expects of its selector.
#[derive(Debug)]
enum Expected {
    /// The value that key states, which is what the container is given under [`JUST_KEY`].
    Value(&'static str),
    /// No value at all: the document states no such key, so the task never runs.
    NoSuchKey,
}

/// One launch of the wave: the selector its `JUST_KEY` entry writes after the secret's ARN,
/// the key that selector names, and what the document states for it.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// The JSON key the selector names, which the refusal of a key the document does not
    /// state has to name back.
    key: &'static str,
    /// What is written after the secret's own ARN: the key, then the version positions.
    selector: &'static str,
    expected: Expected,
}

/// The launches placed together, over the one document: three selectors it states a value for,
/// and two it states none for.
const WAVE: &[Row] = &[
    Row {
        case: "a key stating text, both version positions written empty",
        key: "PASSWORD",
        selector: ":PASSWORD::",
        expected: Expected::Value("pa55w0rd-only-this"),
    },
    Row {
        case: "another key of the same document, no version positions written at all",
        key: "USERNAME",
        selector: ":USERNAME",
        expected: Expected::Value("wave-user"),
    },
    Row {
        case: "a key stating a number, beside the staging label of the current version",
        key: "PORT",
        selector: ":PORT:AWSCURRENT:",
        expected: Expected::Value("5432"),
    },
    Row {
        case: "a key the document does not state at all",
        key: "NO_SUCH_KEY_IN_THIS_SECRET",
        selector: ":NO_SUCH_KEY_IN_THIS_SECRET::",
        expected: Expected::NoSuchKey,
    },
    Row {
        case: "a key name that is only a prefix of one the document states",
        key: "PASS",
        selector: ":PASS::",
        expected: Expected::NoSuchKey,
    },
];

impl Row {
    /// The two `secrets` entries this row's container takes: the whole document, and the one
    /// key its selector names out of it.
    fn entries(&self, secret_arn: &str) -> Value {
        json!([
            { "name": WHOLE, "valueFrom": secret_arn },
            { "name": JUST_KEY, "valueFrom": format!("{secret_arn}{}", self.selector) },
        ])
    }

    /// The one line this row's container writes when its selector resolves: the value the
    /// selector exposed, that value's length, and the whole document's.
    fn expected_line(&self) -> Option<String> {
        match self.expected {
            Expected::Value(value) => Some(format!(
                "wave just_key=[{value}] just_key_len={} whole_len={}",
                value.chars().count(),
                DOCUMENT.chars().count()
            )),
            Expected::NoSuchKey => None,
        }
    }
}

/// The task execution role every revision below declares. A Fargate revision whose container
/// configures the `awslogs` driver has to name one, and this account's IAM holds no record for
/// THIS one.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-selector-wave-exec")
}

/// Create the one secret of this suite through Secrets Manager's OWN API, and answer the ARN
/// it allocated — the ARN every `valueFrom` below names it by.
async fn create_secret(router: &MultiServiceRouter, case: &str) -> String {
    // A write that stores a value creates a version the caller names, and the modelled
    // `ClientRequestToken` is at least 32 characters long.
    let mut token = String::from("secret-selector-wave-version-");
    while token.len() < 32 {
        token.push('0');
    }
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": "secret-selector-wave",
            "SecretString": DOCUMENT,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Create the log group every container of this suite delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(router, "CreateLogGroup", json!({ "logGroupName": LOG_GROUP })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// Register one Fargate revision of `family` whose single container takes `entries`, and answer
/// the `secrets` list `DescribeTaskDefinition` reports back for it.
async fn register_and_read_back(
    router: &MultiServiceRouter,
    family: &str,
    entries: &Value,
    case: &str,
) -> Value {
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
            "executionRoleArn": execution_role_arn(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", PROGRAM],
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
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    let containers = list(&described["taskDefinition"], "containerDefinitions", case);
    let container = containers.into_iter().next().unwrap_or_else(|| {
        panic!("case {case:?}: expected the revision's one container, got {described}")
    });
    container["secrets"].clone()
}

/// Launch one standalone Fargate task of `family` and answer its ARN.
async fn run_task(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let mut configuration = awsvpc_network_configuration();
    // A task of a public subnet is given a public address, which is what a client launching
    // one of these asks for.
    configuration["awsvpcConfiguration"]["assignPublicIp"] = json!("ENABLED");
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": configuration,
        }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {body}"
    );
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
}

/// One task once it has SETTLED, looked for until it has: where a task is left is the clock's,
/// so this waits for the terminal status rather than for a span.
async fn settled_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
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

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming that driver's own
/// `awslogs-stream-prefix` documentation states.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages one task's stream holds, oldest first — none for a stream nothing has been
/// delivered to, which a read of an unknown stream answers as well.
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

/// Everything one resolving launch's verdict is: it RAN, its container's program ended
/// successfully, and what the container itself saw — the one key's value, shorter than the
/// whole document — is in the stream its configuration names.
async fn assert_it_ran(router: &MultiServiceRouter, row: &Row, task_arn: &str, task: &Value) {
    let case = row.case;
    assert_eq!(
        string(task, "stopCode", case),
        ESSENTIAL_CONTAINER_EXITED,
        "case {case:?}: expected the stop of a task that RAN, got {task}"
    );
    let container = container_of(task, CONTAINER, case);
    let exit_code = present_count(&container, "exitCode", case);
    assert_eq!(
        exit_code,
        Some(0),
        "case {case:?}: expected the container's program to end successfully, got {exit_code:?} \
         in {task}"
    );

    let expected_line = row
        .expected_line()
        .unwrap_or_else(|| panic!("case {case:?}: a resolving row states the line it writes"));
    let read = poll_until(
        case,
        &format!("the line the container writes to be delivered to {}", stream_of(task_arn)),
        || async { json!(delivered(router, task_arn).await) },
        |read| read.as_array().is_some_and(|lines| !lines.is_empty()),
    )
    .await;
    let lines: Vec<String> = read
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect();
    assert_eq!(
        lines,
        vec![expected_line.clone()],
        "case {case:?}: expected the container to report {expected_line:?}, got {lines:?}"
    );

    // The differential itself: the selector narrowed the reference, so the value it exposed is
    // strictly shorter than the document the bare reference beside it exposed.
    let Expected::Value(value) = row.expected else {
        panic!("case {case:?}: a resolving row states the value its selector exposes")
    };
    assert!(
        value.chars().count() < DOCUMENT.chars().count(),
        "case {case:?}: expected the selected value {value:?} to be shorter than the whole \
         document {DOCUMENT:?}"
    );
}

/// Everything one refused launch's verdict is: it never ran, it stopped as a task that never
/// started, the account names the key it selected and the secret it selected out of, and
/// nothing was delivered for a container that never was.
async fn assert_it_never_ran(
    router: &MultiServiceRouter,
    row: &Row,
    secret_arn: &str,
    task_arn: &str,
    task: &Value,
) {
    let case = row.case;
    assert_eq!(
        string(task, "stopCode", case),
        TASK_FAILED_TO_START,
        "case {case:?}: expected the stop of a task that never ran, got {task}"
    );
    let reason = string(task, "stoppedReason", case);
    assert!(
        reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
        "case {case:?}: expected a reason opening {RESOURCE_INITIALIZATION_ERROR:?}, got \
         {reason:?}"
    );
    // An operator can act on it: the account names the key THIS launch selected and the secret
    // it was selected out of, whatever the launches beside it selected.
    let clause = format!("json key {} not found in secret: {secret_arn}", row.key);
    assert!(
        reason.contains(&clause),
        "case {case:?}: expected the reason to state {clause:?}, got {reason:?}"
    );
    // Nothing ran: no start, no exit status, and no stream for a container that never was.
    assert_absent(task, "startedAt", case);
    let container = container_of(task, CONTAINER, case);
    let exit_code = present_count(&container, "exitCode", case);
    assert_eq!(
        exit_code, None,
        "case {case:?}: a container that never ran reports no exitCode, got {exit_code:?} in \
         {task}"
    );
    let streams = streams_of(router, task_arn, case).await;
    assert!(
        streams.is_empty(),
        "case {case:?}: nothing is delivered for a container that never started, the group held \
         {streams:?}"
    );
}

/// RULE: over ONE document, each launch's selectors are resolved for THAT launch — the bare
/// reference exposes the whole document, a selector naming a key it states exposes only that
/// key's value, and a selector naming a key it does not state produces no value, which stops
/// the task before any container of it runs — and every launch of a wave placed together
/// reaches its own terminal verdict, whichever way the launches beside it went.
#[tokio::test]
async fn every_launch_of_one_secret_settles_on_its_own_selector() {
    let suite = "a wave of selectors over one document";
    let router = emulator();
    create_cluster(&router, CLUSTER, suite).await;
    create_log_group(&router, suite).await;
    let secret_arn = create_secret(&router, suite).await;

    // Every row's task is placed FIRST and polled afterwards: the launches run together in the
    // one emulator, so the suite waits for the longest of them rather than for their sum — and
    // a refusal owed to one of them is owed while the others are still on their way up.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for (index, row) in WAVE.iter().enumerate() {
        let case = row.case;
        let entries = row.entries(&secret_arn);
        let family = format!("selectorwave{index}");
        let read_back = register_and_read_back(&router, &family, &entries, case).await;
        // Byte for byte: the stored revision carries both references as the client wrote them,
        // selector and all, and the two stay distinct.
        assert_eq!(
            read_back, entries,
            "case {case:?}: expected DescribeTaskDefinition to report the registered secrets \
             {entries}, got {read_back}"
        );
        assert_ne!(
            read_back[0]["valueFrom"], read_back[1]["valueFrom"],
            "case {case:?}: expected the two references to stay distinct, got {read_back}"
        );
        launched.push((row, run_task(&router, &family, case).await));
    }

    for (row, task_arn) in &launched {
        let task = settled_task(&router, task_arn, row.case).await;
        match row.expected {
            Expected::Value(_) => assert_it_ran(&router, row, task_arn, &task).await,
            Expected::NoSuchKey => {
                assert_it_never_ran(&router, row, &secret_arn, task_arn, &task).await;
            }
        }
    }
}
