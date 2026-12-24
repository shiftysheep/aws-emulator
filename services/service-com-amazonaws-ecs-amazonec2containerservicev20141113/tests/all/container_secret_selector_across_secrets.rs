// SPDX-License-Identifier: CC0-1.0

//! The json-key selector read ACROSS SEVERAL SECRETS: one container whose `secrets` entries
//! reference more than one AWS Secrets Manager secret, each entry with its own selector, driven
//! end to end over the wire with Secrets Manager and CloudWatch Logs mounted beside Amazon ECS on
//! ONE shared engine — every document is stored through the owning service's own API, and what the
//! container really saw is read back out of the stream its own log configuration names.
//!
//! RULE: every `secrets` entry of a container is resolved against the secret ITS OWN `valueFrom`
//! names and against nothing else — `Secret$valueFrom` (required,
//! `smithy_query(query="shape",shape="Secret")`) is "the secret to expose to the container … the
//! full ARN of the Secrets Manager secret", and "you can also specify a specific JSON key within
//! the secret". So, for a container referencing several secrets at once:
//!
//! * a bare reference exposes the whole document of the secret it names, and a reference carrying
//!   a selector exposes the value that key states IN THAT secret's document, so the SAME key name
//!   selected out of two different secrets exposes each secret's own value;
//! * every reference comes back from `DescribeTaskDefinition` exactly as registered and distinct
//!   from the others, whichever secret it addresses;
//! * and a reference selecting a key the secret IT addresses does not state stops the task as one
//!   that never ran (`Task$stopCode` `TaskFailedToStart`,
//!   `smithy_query(query="shape",shape="TaskStopCode")`), with no container `exitCode`, and the
//!   `stoppedReason` names THAT secret and THAT key — not the sibling secret whose document does
//!   state the key.
//!
//! The rows of the resolving table differ along what the rule generalises over: WHICH secret of
//! the three the reference addresses, whether a key name is stated by one secret or by two,
//! WHICH key of a document is selected, the FORM of the selector (both version positions written
//! empty, none written at all, none at all because the reference is bare) and the TYPE of the
//! value it names (text and a number). The rows of the refused table differ along WHICH of a
//! container's references is the unresolvable one and which sibling secret does state the key it
//! names.
//!
//! Nothing here reaches into a state struct, nothing asserts on how long anything took, and every
//! clock-owed move is POLLED for until it holds.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, list, logs, ok,
    poll_until, present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every task of this suite is placed in.
const CLUSTER: &str = "secretselectoracross";

/// The log group every container of this suite delivers to, created through CloudWatch Logs' own
/// API before any task is launched, and the `awslogs-stream-prefix` every revision configures.
const LOG_GROUP: &str = "/emulator/ecs/secret-selector-across";
const STREAM_PREFIX: &str = "ecs";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task whose essential container RAN and exited, and of one Amazon ECS could
/// not launch the containers of at all (`smithy_query(query="shape",shape="TaskStopCode")` ->
/// TaskFailedToStart, EssentialContainerExited, UserInitiated, ServiceSchedulerInitiated,
/// SpotInterruption, TerminationNotice, InfrastructureHealth).
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class the agent's account of an execution resource it could not retrieve opens with,
/// spelled out here rather than imported so a wrong wording in the implementation cannot make this
/// suite pass.
const RESOURCE_INITIALIZATION_ERROR: &str = "ResourceInitializationError:";

/// One secret of this suite: the name it is created under and the document it holds, stored
/// through Secrets Manager's own `CreateSecret` exactly as written here.
///
/// `PASSWORD` is stated by two of the three on purpose, with a different value in each: a selector
/// is read out of the document of the secret its own reference names, so the same key name
/// addressed through two references exposes two values at once. `TOKEN` is stated by two as well,
/// as text in one and as a number in the other.
#[derive(Clone, Copy)]
struct Secret {
    /// Where [`prepared`] holds the ARN this secret was allocated.
    index: usize,
    name: &'static str,
    document: &'static str,
}

/// The first secret: a classic credential pair.
const ALPHA: Secret = Secret {
    index: 0,
    name: "selector-across-alpha",
    document: "{\"USERNAME\":\"alpha-user\",\"PASSWORD\":\"alpha-pass\"}",
};

/// The second: the same `PASSWORD` key with a longer value, beside a token.
const BRAVO: Secret = Secret {
    index: 1,
    name: "selector-across-bravo",
    document: "{\"PASSWORD\":\"bravo-pass-is-longer\",\"TOKEN\":\"bravo-token\"}",
};

/// The third: one key whose value is a number rather than text.
const CHARLIE: Secret = Secret {
    index: 2,
    name: "selector-across-charlie",
    document: "{\"TOKEN\":42}",
};

/// One row of the resolving table: the secret the reference addresses, the selector written after
/// its ARN, the environment variable the entry spells, and the value the container is given.
struct Row {
    case: &'static str,
    secret: Secret,
    selector: &'static str,
    variable: &'static str,
    exposed: &'static str,
}

/// The entries ONE container of this suite takes: six references over three secrets.
const ROWS: &[Row] = &[
    Row {
        case: "the whole document of the first secret",
        secret: ALPHA,
        selector: "",
        variable: "ALPHA_WHOLE",
        exposed: ALPHA.document,
    },
    Row {
        case: "a key the first secret states, with both version positions written empty",
        secret: ALPHA,
        selector: ":PASSWORD::",
        variable: "ALPHA_PASSWORD",
        exposed: "alpha-pass",
    },
    Row {
        case: "that same key name out of a SECOND secret, which states another value for it",
        secret: BRAVO,
        selector: ":PASSWORD::",
        variable: "BRAVO_PASSWORD",
        exposed: "bravo-pass-is-longer",
    },
    Row {
        case: "another key of that second secret, with no version positions written at all",
        secret: BRAVO,
        selector: ":TOKEN",
        variable: "BRAVO_TOKEN",
        exposed: "bravo-token",
    },
    Row {
        case: "a key of a THIRD secret whose value is a number rather than text",
        secret: CHARLIE,
        selector: ":TOKEN::",
        variable: "CHARLIE_TOKEN",
        exposed: "42",
    },
    Row {
        case: "the whole document of that third secret",
        secret: CHARLIE,
        selector: "",
        variable: "CHARLIE_WHOLE",
        exposed: CHARLIE.document,
    },
];

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the documents the references
/// name — and CloudWatch Logs, which the container's output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, and an account whose IAM holds no record for the role these
/// revisions name shows nothing about that role — which is what leaves every row here turning on
/// WHICH secret its own reference addresses and on nothing else.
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// Create one secret through Secrets Manager's OWN API and answer the ARN it allocated — the ARN
/// every reference to it names it by.
async fn create_secret(router: &MultiServiceRouter, secret: Secret, case: &str) -> String {
    // A write that stores a value creates a version the caller names, and the modelled
    // `ClientRequestToken` is at least 32 characters long.
    let mut token = format!("{}-version-", secret.name);
    while token.len() < 32 {
        token.push('0');
    }
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": secret.name,
            "SecretString": secret.document,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// The three secrets this suite creates, each holding the ARN it was allocated at its own
/// [`Secret::index`].
const SECRETS: [Secret; 3] = [ALPHA, BRAVO, CHARLIE];

/// The cluster, the log group and the three secrets every launch of this suite needs in place,
/// answered as the ARN of each secret at its own [`Secret::index`].
async fn prepared(router: &MultiServiceRouter, case: &str) -> [String; 3] {
    create_cluster(router, CLUSTER, case).await;
    let (status, body) = logs(router, "CreateLogGroup", json!({ "logGroupName": LOG_GROUP })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
    let mut arns = [String::new(), String::new(), String::new()];
    for secret in SECRETS {
        arns[secret.index] = create_secret(router, secret, case).await;
    }
    arns
}

/// The ARN of the secret one row addresses, out of the three [`prepared`] created.
fn arn_of(secret: Secret, arns: &[String; 3]) -> String {
    arns[secret.index].clone()
}

/// The `valueFrom` one row writes: the ARN of the secret it addresses with its selector after it.
fn reference(row: &Row, arns: &[String; 3]) -> String {
    format!("{}{}", arn_of(row.secret, arns), row.selector)
}

/// The task execution role every revision below declares. A Fargate revision whose container
/// configures the `awslogs` driver has to name one, and this account's IAM holds no record for
/// THIS one.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-selector-across-exec")
}

/// The program a container of this suite runs: ONE line reporting what every entry of `variables`
/// exposed, so what the container itself saw is read back off its own stream.
fn probe_program(variables: &[&str]) -> String {
    let reported: Vec<String> = variables
        .iter()
        .map(|variable| format!("{variable}=[${variable}]"))
        .collect();
    format!("echo \"{}\"", reported.join(" "))
}

/// What that program writes when every entry exposed the value its row states.
fn expected_line(rows: &[&Row]) -> String {
    let reported: Vec<String> = rows
        .iter()
        .map(|row| format!("{}=[{}]", row.variable, row.exposed))
        .collect();
    reported.join(" ")
}

/// Register one Fargate revision of `family` whose single container takes `entries` and reports
/// what each of them exposed, and answer the `secrets` list `DescribeTaskDefinition` reports.
async fn register_and_read_back(
    router: &MultiServiceRouter,
    family: &str,
    entries: Value,
    variables: &[&str],
    case: &str,
) -> Vec<Value> {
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
                "command": ["sh", "-c", probe_program(variables)],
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
    list(&container, "secrets", case)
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
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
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

/// One task once it has SETTLED, looked for until it has: where a task is left is the clock's, so
/// this waits for the terminal status rather than for a span.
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
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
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

/// The messages one task's stream holds, oldest first — none for a stream nothing has been
/// delivered to.
///
/// A read of a stream the group does not hold is answered `ResourceNotFoundException` ("The
/// specified resource does not exist"), which is the one non-200 this reader treats as "no
/// message": any OTHER refusal is a failed read rather than an empty stream, and is asserted on
/// here so an emptiness this suite relies on is the stream's and not the call's.
async fn delivered(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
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
        let class = body["__type"].as_str().unwrap_or_default();
        assert!(
            class.contains("ResourceNotFoundException"),
            "case {case:?}: expected the read of a stream the group does not hold to be refused \
             as a resource that does not exist, got {status} with {body}"
        );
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

/// Those messages once at least one is there, looked for until it is: delivering a container's
/// output is the driver's own work, so a suite waits for the CONDITION rather than reading once
/// and hoping the line had landed.
async fn waited_for_delivery(
    router: &MultiServiceRouter,
    task_arn: &str,
    case: &str,
) -> Vec<String> {
    let held = poll_until(
        case,
        &format!("the stream of {task_arn} to hold the probe's line"),
        || async move { json!(delivered(router, task_arn, case).await) },
        |held| held.as_array().is_some_and(|lines| !lines.is_empty()),
    )
    .await;
    held.as_array()
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The streams the log group holds for one task's container — none for a task whose container
/// never started. Read alongside [`delivered`] for a task that was to deliver nothing: a stream
/// that is not there at all is why the read of it answers nothing.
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

/// RULE: every `secrets` entry is resolved against the secret its own `valueFrom` names, so one
/// container referencing several secrets takes each reference's own value — the whole document for
/// a bare reference, and the value that key states in THAT secret's document for a selector, the
/// same key name in two secrets exposing each secret's own value — and every reference comes back
/// from `DescribeTaskDefinition` as registered and distinct from the others.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_reference_selects_out_of_the_secret_it_names() {
    let case = "one container referencing three secrets, each entry with its own selector";
    let router = emulator();
    let arns = prepared(&router, case).await;

    let variables: Vec<&str> = ROWS.iter().map(|row| row.variable).collect();
    let entries: Vec<Value> = ROWS
        .iter()
        .map(|row| json!({ "name": row.variable, "valueFrom": reference(row, &arns) }))
        .collect();
    let reported = register_and_read_back(
        &router,
        "selectoracrossresolving",
        json!(entries),
        &variables,
        case,
    )
    .await;

    // The stored revision IS the references, not a normalisation of them.
    assert_eq!(
        reported.len(),
        ROWS.len(),
        "case {case:?}: expected every entry back, got {reported:?}"
    );
    for (row, entry) in ROWS.iter().zip(reported.iter()) {
        let written = reference(row, &arns);
        assert_eq!(
            entry,
            &json!({ "name": row.variable, "valueFrom": written }),
            "case {:?}: expected the entry back as registered, got {entry}",
            row.case
        );
    }
    let distinct: BTreeSet<String> = reported
        .iter()
        .map(|entry| string(entry, "valueFrom", case))
        .collect();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "case {case:?}: expected every reference to stay distinct, got {distinct:?}"
    );

    let task_arn = run_task(&router, "selectoracrossresolving", case).await;
    let settled = settled_task(&router, &task_arn, case).await;
    let container = container_of(&settled, CONTAINER, case);
    assert_eq!(
        settled["stopCode"],
        json!(ESSENTIAL_CONTAINER_EXITED),
        "case {case:?}: expected the stop of a container that ran and exited, got {settled}"
    );
    assert_eq!(
        present_count(&container, "exitCode", case),
        Some(0),
        "case {case:?}: expected the probe to end successfully, got {settled}"
    );
    let lines = waited_for_delivery(&router, &task_arn, case).await;
    let rows: Vec<&Row> = ROWS.iter().collect();
    assert_eq!(
        lines,
        vec![expected_line(&rows)],
        "case {case:?}: expected each entry to expose its own secret's value, got {lines:?}"
    );
}

/// One row of the refused table: which reference of a two-entry container selects a key the secret
/// IT addresses does not state, and which sibling secret does state that key.
struct Refused {
    case: &'static str,
    family: &'static str,
    /// The secret the unresolvable reference addresses, and the key it selects out of it.
    addressed: Secret,
    key: &'static str,
    /// The secret the container's OTHER reference addresses, which does state `key`.
    sibling: Secret,
    /// Whether the unresolvable reference is written FIRST in the container's `secrets`.
    first: bool,
}

/// RULE: a reference selecting a key the secret it addresses does not state stops the task as one
/// that never ran, however many of the container's other references resolve, and the reason names
/// THAT secret and THAT key rather than the sibling secret whose document does state it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_the_addressed_secret_lacks_stops_the_task_and_names_that_secret() {
    let case = "a container whose other reference resolves out of a secret stating the same key";
    let router = emulator();
    let arns = prepared(&router, case).await;

    // `USERNAME` is stated by ALPHA alone and `TOKEN` by BRAVO and CHARLIE, so each row below
    // selects a key its OWN secret does not state while the container's other reference names a
    // secret that does.
    let rows: &[Refused] = &[
        Refused {
            case: "the SECOND reference selects a key only the first secret states",
            family: "selectoracrosssecond",
            addressed: BRAVO,
            key: "USERNAME",
            sibling: ALPHA,
            first: false,
        },
        Refused {
            case: "the FIRST reference selects a key only the second secret states",
            family: "selectoracrossfirst",
            addressed: ALPHA,
            key: "TOKEN",
            sibling: BRAVO,
            first: true,
        },
    ];

    for row in rows {
        let row_case = format!("{case}: {}", row.case);
        let row_case = row_case.as_str();
        let addressed = arn_of(row.addressed, &arns);
        let sibling = arn_of(row.sibling, &arns);
        let unresolvable = json!({
            "name": "SELECTED",
            "valueFrom": format!("{addressed}:{}::", row.key),
        });
        let resolving = json!({ "name": "SIBLING", "valueFrom": sibling.clone() });
        let entries = if row.first {
            json!([unresolvable, resolving])
        } else {
            json!([resolving, unresolvable])
        };
        register_and_read_back(
            &router,
            row.family,
            entries,
            &["SELECTED", "SIBLING"],
            row_case,
        )
        .await;

        let task_arn = run_task(&router, row.family, row_case).await;
        let settled = settled_task(&router, &task_arn, row_case).await;
        assert_eq!(
            settled["stopCode"],
            json!(TASK_FAILED_TO_START),
            "case {row_case:?}: expected the stop of a task that never ran, got {settled}"
        );
        assert_absent(&settled, "startedAt", row_case);
        let container = container_of(&settled, CONTAINER, row_case);
        assert_eq!(
            present_count(&container, "exitCode", row_case),
            None,
            "case {row_case:?}: a container that never ran reports no exitCode, got {settled}"
        );
        let reason = string(&settled, "stoppedReason", row_case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
            "case {row_case:?}: expected the agent's class for a resource it could not retrieve, \
             got {reason:?}"
        );
        assert!(
            reason.contains(row.key) && reason.contains(&addressed),
            "case {row_case:?}: expected the reason to name {} and {addressed}, got {reason:?}",
            row.key
        );
        assert!(
            !reason.contains(&sibling),
            "case {row_case:?}: expected the reason to name the addressed secret rather than \
             {sibling}, got {reason:?}"
        );
        let lines = delivered(&router, &task_arn, row_case).await;
        assert!(
            lines.is_empty(),
            "case {row_case:?}: nothing is delivered for a container that never started, got \
             {lines:?}"
        );
        let streams = streams_of(&router, &task_arn, row_case).await;
        assert!(
            streams.is_empty(),
            "case {row_case:?}: the group holds no stream for a container that never started, \
             got {streams:?}"
        );
    }
}
