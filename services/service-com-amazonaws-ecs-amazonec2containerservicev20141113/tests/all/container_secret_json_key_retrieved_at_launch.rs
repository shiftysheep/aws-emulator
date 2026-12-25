// SPDX-License-Identifier: CC0-1.0

//! ONE revision whose container takes ONE Secrets Manager secret TWICE — once as the bare ARN
//! and once with a json-key selector written after it — launched again after each write to that
//! secret, so what the selector gives the container is read off the container's OWN output every
//! time.
//!
//! RULE: a container's `secrets` entries are retrieved before that container exists, out of the
//! value the owning service holds AT THAT MOMENT — `Secret$valueFrom` is "the secret to expose to
//! the container … the full ARN of the Secrets Manager secret", and "you can also specify a
//! specific JSON key within the secret", written after that ARN as
//! `<secret-arn>:<json-key>:<version-stage>:<version-id>`. So a reference naming the secret alone
//! exposes the whole value the secret holds when the task is launched, a reference whose selector
//! names a key the retrieved document states exposes the value of that ONE key and nothing else,
//! and a reference whose selector names a key that document does not state produces no value at
//! all, which stops the task before any container of it runs, with the stop of a task that never
//! ran and the agent's account of the resource it could not retrieve. Because the retrieval is
//! made per LAUNCH rather than per registration, one revision answers for the document its secret
//! holds at each of its launches, and a launch stopped for a key the document had lost runs again
//! once a later write states that key.
//!
//! The rows differ along what the rule generalises over: the DOCUMENT the secret holds when the
//! launch is made (the one it was created with, a longer one written over it, one that states the
//! selected key under another name, one that states it again with a shorter value), and so along
//! whether the launch RESOLVES or is refused — against one unchanged revision, whose two
//! references are asserted to come back from `RegisterTaskDefinition` and
//! `DescribeTaskDefinition` byte for byte and distinct.
//!
//! What this pins beside the suites around it: `container_secret_json_key_probe` drives the
//! differential once, `container_secret_json_key_value_types` the TYPE of the value a key states,
//! `container_secret_version_selectors` WHICH VERSION the positions after the key select, and
//! `container_secret_selector_launch_wave` several launches placed together. This one drives the
//! differential against the value the owning service holds WHEN EACH LAUNCH IS MADE, which is what
//! tells a retrieval per launch apart from a value remembered from registration.
//!
//! Driven end to end over the real operations on ONE shared engine: the document through Secrets
//! Manager's own API, the log group and the container's output through CloudWatch Logs' own, and
//! every value asserted read back through `DescribeTasks` and `GetLogEvents`. The fixed text of
//! the stop's reason is spelled out here rather than imported, so a wrong wording in the
//! implementation cannot make a case pass. Nothing asserts on how long anything took — every
//! clock-owed move is POLLED for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, list, logs, ok,
    poll_until, present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every launch of this suite is placed in.
const CLUSTER: &str = "secretkeyrelaunch";

/// The family the ONE revision of this suite is registered under, and its one container.
const FAMILY: &str = "secretkeyrelaunch";
const CONTAINER: &str = "app";

/// The log group that container delivers to, and the first segment of the stream names the
/// `awslogs` driver composes under it.
const LOG_GROUP: &str = "/emulator/ecs/secret-json-key-relaunch";
const STREAM_PREFIX: &str = "ecs";

/// The image the container starts from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The secret both references of that container name.
const SECRET_NAME: &str = "relaunched-credentials";

/// The key the selecting reference names, and the names the two references expose their values
/// under.
const SELECTED_KEY: &str = "PASSWORD";
const WHOLE: &str = "WHOLE";
const JUST_KEY: &str = "JUST_KEY";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task whose essential container ran and exited, and of one Amazon ECS
/// could not create the containers of at all
/// (`smithy_query(query="shape",shape="TaskStopCode")` -> EssentialContainerExited,
/// InfrastructureHealth, ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart,
/// TerminationNotice, UserInitiated).
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The fixed text of the `stoppedReason` the agent words for an execution resource it could not
/// retrieve from Secrets Manager, spelled out rather than imported.
const RESOURCE_INITIALIZATION_ERROR: &str =
    "ResourceInitializationError: unable to pull secrets or registry auth: execution resource \
     retrieval failed: unable to retrieve secret from asm: service call has been retried 1 \
     time(s): ";

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the secret both references
/// name — and CloudWatch Logs, which the container's output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, so every row here turns on the DOCUMENT the secret held when the
/// launch was made and on nothing else.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // A Fargate task is allocated its own elastic network interface in a subnet of the account,
    // so the placements below resolve against Amazon VPC's records.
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

/// The task execution role the revision declares — a Fargate revision whose container configures
/// the `awslogs` driver has to name one — against which this account's IAM holds no record at
/// all, so no gate over a role's documents decides anything for these launches.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-json-key-relaunch-exec")
}

/// A `ClientRequestToken` for one write: the modelled member is at least 32 characters long, and
/// names the version the write creates.
fn request_token(label: &str) -> String {
    let mut token = format!("{SECRET_NAME}-{label}-");
    while token.len() < 32 {
        token.push('0');
    }
    token
}

/// The program the container runs. It checks what the launch put in its environment — a value
/// present for the selector, a whole document for the bare reference, the two differing, and the
/// selected value stated by the document under the key the selector names — and then writes both
/// values and their lengths, so what each reference gave the container is read back off the
/// container's own output rather than off a store.
fn probe_program() -> String {
    format!(
        "set -e\n\
         if [ -z \"${JUST_KEY}\" ]; then exit 4; fi\n\
         case \"${WHOLE}\" in {{*) ;; *) exit 5;; esac\n\
         if [ \"${JUST_KEY}\" = \"${WHOLE}\" ]; then exit 3; fi\n\
         case \"${WHOLE}\" in *\"\\\"{SELECTED_KEY}\\\":\\\"${JUST_KEY}\\\"\"*) ;; *) exit 8;; esac\n\
         echo \"marker just_key_len=${{#{JUST_KEY}}} whole_len=${{#{WHOLE}}}\"\n\
         echo \"selected=${JUST_KEY}\"\n\
         echo \"whole=${WHOLE}\"\n\
         exit 0\n"
    )
}

/// What the container writes for one document: the lengths of both values, then each of them —
/// written out from the document the secret held rather than from anything the emulator computed.
fn expected_output(document: &str, selected: &str) -> Vec<String> {
    vec![
        format!(
            "marker just_key_len={} whole_len={}",
            selected.chars().count(),
            document.chars().count()
        ),
        format!("selected={selected}"),
        format!("whole={document}"),
    ]
}

/// Create the secret with its first document and answer the ARN a `valueFrom` names it by.
async fn create_secret(router: &MultiServiceRouter, document: &str, case: &str) -> String {
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "SecretString": document,
            "ClientRequestToken": request_token("created"),
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Write `document` over that secret, so a read naming no version is served this one.
async fn put_secret_value(
    router: &MultiServiceRouter,
    secret_arn: &str,
    document: &str,
    label: &str,
    case: &str,
) {
    secrets_manager(
        router,
        "PutSecretValue",
        json!({
            "SecretId": secret_arn,
            "SecretString": document,
            "ClientRequestToken": request_token(label),
        }),
        case,
    )
    .await;
}

/// Register the ONE revision of this suite: its container takes the secret as the bare ARN under
/// `WHOLE` and through the json-key selector under `JUST_KEY`. Both references are asserted to
/// come back from the registration and from `DescribeTaskDefinition` byte for byte and DISTINCT.
async fn register(router: &MultiServiceRouter, secret_arn: &str, case: &str) {
    let whole_reference = secret_arn.to_string();
    // The suffix form the ECS developer guide states for a json key, with the two version
    // positions written empty: `<secret-arn>:<json-key>:<version-stage>:<version-id>`.
    let selecting_reference = format!("{secret_arn}:{SELECTED_KEY}::");
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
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
                "command": ["sh", "-c", probe_program()],
                "secrets": [
                    { "name": WHOLE, "valueFrom": whole_reference },
                    { "name": JUST_KEY, "valueFrom": selecting_reference },
                ],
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
        json!({ "taskDefinition": FAMILY }),
        case,
    )
    .await;
    for (reader, body) in [
        ("RegisterTaskDefinition", &registered),
        ("DescribeTaskDefinition", &described),
    ] {
        let secrets = &body["taskDefinition"]["containerDefinitions"][0]["secrets"];
        assert_eq!(
            secrets,
            &json!([
                { "name": WHOLE, "valueFrom": whole_reference },
                { "name": JUST_KEY, "valueFrom": selecting_reference },
            ]),
            "case {case:?}: expected {reader} to report both references byte for byte and \
             distinct, got {body}"
        );
    }
}

/// Create the log group every container of this suite delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(router, "CreateLogGroup", json!({ "logGroupName": LOG_GROUP })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// Launch one standalone Fargate task of the revision and answer its ARN.
async fn run_task(router: &MultiServiceRouter, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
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

/// That task, read again until its `lastStatus` is `STOPPED`.
async fn stopped_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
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
/// `awslogs-stream-prefix` documentation states. Spelled out rather than imported.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages CloudWatch Logs holds in that stream, oldest first. An unknown stream reads as no
/// messages, which is what a stream nothing was delivered to holds.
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

/// One row: the document the secret holds when the launch is made, and what that launch is
/// expected to do with it.
struct Row {
    case: &'static str,
    /// The document written over the secret before this launch.
    document: &'static str,
    /// For a resolving row, the value the key the selector names states in that document; `None`
    /// for a document that states no such key, whose launch runs nothing.
    selected: Option<&'static str>,
}

/// RULE: both references of one container are retrieved per LAUNCH out of the document the owning
/// service holds then — the bare one the whole document, the selecting one only the value of the
/// key it names — so one revision answers for each of its launches on its own, and a launch whose
/// selector names a key the document does not state runs nothing and is stopped as a task that
/// never ran.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_launch_selects_its_json_key_out_of_the_document_held_at_that_launch() {
    let case = "one revision relaunched over a secret that is written between its launches";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    create_log_group(&router, case).await;

    let rows = [
        Row {
            case: "the document the secret was created with",
            document: "{\"USERNAME\":\"probe-user\",\"PASSWORD\":\"first-pass\"}",
            selected: Some("first-pass"),
        },
        Row {
            case: "a longer document written over it, stating the same key",
            document: "{\"USERNAME\":\"probe-operator\",\"PASSWORD\":\"second-pass-is-longer\"}",
            selected: Some("second-pass-is-longer"),
        },
        Row {
            case: "a document that states the selected key under another name",
            document: "{\"USERNAME\":\"probe-user\",\"PASSPHRASE\":\"renamed-away\"}",
            selected: None,
        },
        Row {
            case: "a document that states the selected key again, with a shorter value",
            document: "{\"USERNAME\":\"probe-user\",\"PASSWORD\":\"z\"}",
            selected: Some("z"),
        },
    ];

    // The first row's document is the one the secret is created with; every later row's is
    // written over it. Each launch is made and settled before the next write, so what every
    // launch retrieved is the document its own row states.
    let secret_arn = create_secret(&router, rows[0].document, case).await;
    register(&router, &secret_arn, case).await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        if index > 0 {
            put_secret_value(&router, &secret_arn, row.document, &format!("{index}"), case).await;
        }
        let task_arn = run_task(&router, case).await;
        let task = stopped_task(&router, &task_arn, case).await;
        let container = container_of(&task, CONTAINER, case);
        let delivered = delivered(&router, &task_arn).await;

        match row.selected {
            Some(selected) => {
                let exit_code = present_count(&container, "exitCode", case);
                assert_eq!(
                    exit_code,
                    Some(0),
                    "case {case:?}: expected the probe to end successfully, got {exit_code:?} in \
                     {task}"
                );
                assert_eq!(
                    string(&task, "stopCode", case),
                    ESSENTIAL_CONTAINER_EXITED,
                    "case {case:?}: expected the stop of a task that RAN, got {task}"
                );
                assert_eq!(
                    delivered,
                    expected_output(row.document, selected),
                    "case {case:?}: expected the probe's own account of both values in {}, got \
                     {delivered:?}",
                    stream_of(&task_arn)
                );
                // The differential itself: the selector gives the container strictly less than
                // the bare reference, and what it gives is stated by the whole document.
                assert!(
                    selected.chars().count() < row.document.chars().count()
                        && row.document.contains(selected),
                    "case {case:?}: expected the selected value {selected:?} to be shorter than, \
                     and stated by, the document {:?}",
                    row.document
                );
            }
            None => {
                assert_eq!(
                    task["stopCode"],
                    json!(TASK_FAILED_TO_START),
                    "case {case:?}: expected the stop of a task that never ran, got {task}"
                );
                let reason = string(&task, "stoppedReason", case);
                let expected = format!(
                    "{RESOURCE_INITIALIZATION_ERROR}json key {SELECTED_KEY} not found in secret: \
                     {secret_arn}"
                );
                assert_eq!(
                    reason, expected,
                    "case {case:?}: expected the reason {expected:?}, got {reason:?}"
                );
                // A task that never started carries no `startedAt`, its container reports no
                // exit code, and nothing was delivered for it: nothing ran.
                assert_absent(&task, "startedAt", case);
                let exit_code = present_count(&container, "exitCode", case);
                assert_eq!(
                    exit_code, None,
                    "case {case:?}: a container that never ran reports no exitCode, got \
                     {exit_code:?} in {task}"
                );
                assert!(
                    delivered.is_empty(),
                    "case {case:?}: nothing is delivered for a container that never started, got \
                     {delivered:?}"
                );
            }
        }
    }
}
