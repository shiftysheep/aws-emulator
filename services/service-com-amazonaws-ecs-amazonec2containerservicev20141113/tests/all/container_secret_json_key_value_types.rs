// SPDX-License-Identifier: CC0-1.0

//! ONE JSON secret of AWS Secrets Manager, selected KEY BY KEY by one container, over every
//! JSON TYPE a key's value can have. Driven end to end over the wire with Secrets Manager and
//! CloudWatch Logs mounted beside Amazon ECS on ONE shared engine — the document is stored
//! through the owning service's own API, and what the container really saw is read back out of
//! the stream its own log configuration names.
//!
//! RULE: a `secrets` entry whose `valueFrom` names a JSON key of a Secrets Manager secret —
//! `Secret$valueFrom`, "the secret to expose to the container … the full ARN of the Secrets
//! Manager secret", and "you can also specify a specific JSON key within the secret" — exposes
//! to the container's process the value that one key states, under the name that entry spells,
//! AS TEXT: an environment variable holds characters, so a key stating a string is exposed as
//! its characters and a key stating any other JSON value as the text the retrieved document
//! writes that value with. Every entry of one container is resolved independently, so a
//! container carrying one entry per key of a document sees each key's own value at once, beside
//! the whole document for the entry that names no key at all; and the task then RUNS, its
//! program ends, and the task SETTLES at the terminal `STOPPED` status with
//! `Task$stopCode` `EssentialContainerExited` and the container's own `exitCode` — which is
//! what a client polling such a task for a verdict returns on.
//!
//! The rows differ along what the rule generalises over: the TYPE of the value the selected key
//! states — text, text that is empty, a whole number, a fractional number, the boolean, the
//! null, a nested object, a list — and so along whether the exposed text is the value's own
//! characters or the document's spelling of it. The entry naming no key at all is the contrast
//! that makes each selector observable: it holds the whole document while its siblings hold one
//! key each.
//!
//! The selector forms, the refusal a key the document does not state earns, the version
//! positions written after the key and the per-container split are read by the suites beside
//! this one (`container_secret_selector_differential`, `container_secret_json_key_probe`,
//! `container_secret_version_selectors`, `container_secret_json_key_per_container`); this one
//! reads the TYPES, which those pin only for text and a whole number.
//!
//! Nothing here reaches into a state struct, nothing asserts on how long anything took, and
//! every clock-owed move is POLLED for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, container_of, create_cluster, list, logs, ok, poll_until,
    present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT, SIGNED_REGION,
};

/// The cluster the one task of this suite is placed in.
const CLUSTER: &str = "secretvaluetypes";

/// The log group the container delivers to, created through CloudWatch Logs' own API before the
/// task is launched.
const LOG_GROUP: &str = "/emulator/ecs/secret-value-types";

/// The `awslogs-stream-prefix` the revision configures, and so the first segment of the stream
/// name its container delivers to.
const STREAM_PREFIX: &str = "ecs";

/// The image the container starts from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The family the one revision of this suite is registered under.
const FAMILY: &str = "secretvaluetypes";

/// The one container of that revision.
const CONTAINER: &str = "app";

/// The name of the secret the container draws from.
const SECRET_NAME: &str = "typed-credentials";

/// The document that secret holds, stored through Secrets Manager's own `CreateSecret` exactly
/// as written here: one key per JSON type a value can have.
const SECRET_DOCUMENT: &str = "{\"TEXT\":\"plain\",\"EMPTY\":\"\",\"PORT\":5432,\
                               \"RATIO\":1.5,\"FLAG\":true,\"NOTHING\":null,\
                               \"NESTED\":{\"inner\":\"deep\"},\"LIST\":[\"a\",\"b\"]}";

/// The name the entry that names NO key at all exposes the whole document under.
const WHOLE: &str = "WHOLE";

/// `Task$lastStatus` and `Task$stopCode` members this suite names.
const STOPPED: &str = "STOPPED";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// One selected key of that document: the type its value has, and the TEXT the container's
/// process is therefore given under the entry's name.
struct Row {
    case: &'static str,
    /// The JSON key the entry's selector names, which is also `Secret$name` — the environment
    /// variable the selected value is exposed under.
    key: &'static str,
    /// The text that variable holds in the container's process.
    exposed: &'static str,
}

/// Every type a key of [`SECRET_DOCUMENT`] states a value of. A string key is exposed as its own
/// characters; every other key as the text the document writes its value with.
const ROWS: &[Row] = &[
    Row {
        case: "a key stating text",
        key: "TEXT",
        exposed: "plain",
    },
    Row {
        case: "a key stating text that is empty",
        key: "EMPTY",
        exposed: "",
    },
    Row {
        case: "a key stating a whole number",
        key: "PORT",
        exposed: "5432",
    },
    Row {
        case: "a key stating a fractional number",
        key: "RATIO",
        exposed: "1.5",
    },
    Row {
        case: "a key stating the boolean",
        key: "FLAG",
        exposed: "true",
    },
    Row {
        case: "a key stating the null",
        key: "NOTHING",
        exposed: "null",
    },
    Row {
        case: "a key stating a nested object",
        key: "NESTED",
        exposed: "{\"inner\":\"deep\"}",
    },
    Row {
        case: "a key stating a list",
        key: "LIST",
        exposed: "[\"a\",\"b\"]",
    },
];

/// Every name the container's entries inject under, in the order its program reports them: one
/// per selected key, then the one holding the whole document.
fn reported_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = ROWS.iter().map(|row| row.key).collect();
    names.push(WHOLE);
    names
}

/// The program the container runs: one line naming each injected name and what the process holds
/// under it, so a name nothing reached reports as empty brackets.
fn program() -> String {
    let reports: Vec<String> = reported_names()
        .iter()
        .map(|name| format!("{name}=[${name}]"))
        .collect();
    format!("echo \"{}\"", reports.join(" "))
}

/// The line that program writes when every entry resolved to the text the rule states for it.
fn expected_line() -> String {
    let reports: Vec<String> = ROWS
        .iter()
        .map(|row| format!("{}=[{}]", row.key, row.exposed))
        .chain(std::iter::once(format!("{WHOLE}=[{SECRET_DOCUMENT}]")))
        .collect();
    reports.join(" ")
}

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the document the references
/// name — and CloudWatch Logs, which the container's output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, and an account whose IAM holds no record for the role this
/// revision names shows nothing about that role — which is what leaves every entry here turning
/// on the selector it is written with and on nothing else.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // A Fargate task is allocated its own elastic network interface in a subnet of the account,
    // so the placement below resolves against Amazon VPC's records.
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

/// Create the one secret of this suite through Secrets Manager's OWN API, and answer the ARN it
/// allocated — the ARN every `valueFrom` below names it by.
async fn create_secret(router: &MultiServiceRouter, case: &str) -> String {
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
            "SecretString": SECRET_DOCUMENT,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// The task execution role the revision declares. A Fargate revision whose container configures
/// the `awslogs` driver has to name one, and this account's IAM holds no record for THIS one.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-value-types-exec")
}

/// The stream the `awslogs` driver delivers the container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own `awslogs-stream-prefix`
/// documentation states.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages that stream holds, oldest first, and an empty list for a stream nothing has been
/// delivered to yet.
async fn delivered_lines(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (_, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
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

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// RULE: every JSON type a selected key states is exposed to the container as text — the
/// characters of a string, the document's spelling of anything else — beside the whole document
/// for the entry naming no key, and the task that read them settles at `STOPPED` with its
/// container's exit code.
#[tokio::test]
async fn every_json_type_a_selected_key_states_is_exposed_as_text() {
    let case = "one container selecting a key of each JSON type out of one secret";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}"
    );
    let secret_arn = create_secret(&router, case).await;

    // One entry per selected key, with both version positions written empty, then the entry that
    // names no key at all and so exposes the whole document.
    let mut secrets: Vec<Value> = ROWS
        .iter()
        .map(|row| {
            json!({
                "name": row.key,
                "valueFrom": format!("{secret_arn}:{}::", row.key),
            })
        })
        .collect();
    secrets.push(json!({ "name": WHOLE, "valueFrom": secret_arn }));
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 1024 CPU units, 2048 MiB.
            "cpu": "1024",
            "memory": "2048",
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
                },
            }],
        }),
        case,
    )
    .await;

    // Every entry comes back from `DescribeTaskDefinition` exactly as registered: the stored
    // revision is the reference, so what the container is given below is what this names.
    let described = ok(
        &router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": FAMILY }),
        case,
    )
    .await;
    let containers = list(&described["taskDefinition"], "containerDefinitions", case);
    let registered = containers.into_iter().next().unwrap_or_else(|| {
        panic!("case {case:?}: expected the revision's one container, got {described}")
    });
    let round_tripped = registered["secrets"].clone();
    assert_eq!(
        round_tripped,
        json!(secrets),
        "case {case:?}: expected DescribeTaskDefinition to report the registered secrets \
         {secrets:?}, got {round_tripped}"
    );

    let placed = ok(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {placed}"
    );
    let task_arn = string(
        list(&placed, "tasks", case)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one placed task, got {placed}")),
        "taskArn",
        case,
    );

    // The task SETTLES: its references all resolve, so its program runs and the task reaches the
    // terminal status a client polling it returns on, rather than staying on its way up.
    let settled = poll_until(
        case,
        &format!("the task to reach {STOPPED}"),
        || describe(&router, &task_arn, case),
        |task| task["lastStatus"] == json!(STOPPED),
    )
    .await;
    assert_eq!(
        string(&settled, "lastStatus", case),
        STOPPED,
        "case {case:?}: expected the task to settle, got {settled}"
    );
    assert_eq!(
        string(&settled, "stopCode", case),
        ESSENTIAL_CONTAINER_EXITED,
        "case {case:?}: expected the stop of a task whose essential container ran and exited, \
         got {settled}"
    );
    let container = container_of(&settled, CONTAINER, case);
    assert_eq!(
        present_count(&container, "exitCode", case),
        Some(0),
        "case {case:?}: expected the container's program to end successfully, got {container}"
    );

    // What the container really saw, read out of the stream its own configuration names.
    let stream = stream_of(&task_arn);
    let read = poll_until(
        case,
        &format!("the line the container writes to be delivered to {stream}"),
        || async { json!(delivered_lines(&router, &stream).await) },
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
        lines.len(),
        1,
        "case {case:?}: expected the one line the container writes in {stream}, got {lines:?}"
    );
    assert_eq!(
        lines[0],
        expected_line(),
        "case {case:?}: expected each entry to hold the text its own key states, got {:?}",
        lines[0]
    );

    // And each row named on its own, so a failure says WHICH type was exposed wrongly.
    let reported: Vec<&str> = lines[0].split(' ').collect();
    for (index, row) in ROWS.iter().enumerate() {
        let row_case = format!("{case}: {}", row.case);
        let expected = format!("{}=[{}]", row.key, row.exposed);
        let actual = reported.get(index).copied().unwrap_or_default();
        assert_eq!(
            actual, expected,
            "case {row_case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
