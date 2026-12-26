// SPDX-License-Identifier: CC0-1.0

//! What becomes of a task whose `secrets` resolved when its launch was decided and no longer
//! resolve when its container is CREATED — the value went away in between.
//!
//! RULE: a task Amazon ECS placed is a task it either runs or STOPS. The values a container
//! definition's `secrets` name are read before that container exists — `ContainerDefinition$secrets`
//! are "the secrets to pass to the container", each a `Secret { name, valueFrom }` read as the
//! task's execution role — so a container whose values cannot be produced is a container the
//! agent never created: it reports no `exitCode` ("the exit code returned from the container"),
//! nothing is delivered to the group its `logConfiguration` names, and the TASK reaches the
//! terminal `STOPPED` status with `Task$stopCode` `TaskFailedToStart` and the agent's own
//! account of the resource it could not retrieve as its `stoppedReason`. A task none of whose
//! containers was created is never left reporting a status no container of it is behind,
//! whichever step of the launch gave up on creating them — the decision taken when the task was
//! placed, or the read made where the container is created.
//!
//! The rows span WHAT makes the value unavailable by the time the container is created, which
//! is what the rule generalises over: the secret is gone from the account, the document it
//! holds no longer states the key the reference selects, and the value is no document of keys
//! at all. The control row changes nothing and reads the other half of the rule back: the
//! container runs, reports the status its program ended with and delivers what it wrote.
//!
//! The window the rule is about is made OBSERVABLE rather than waited for: the revision's
//! second container waits for the first to finish (`ContainerDefinition$dependsOn`, condition
//! `SUCCESS`), so the task is already running — with the container that takes the secrets still
//! `PENDING` — while the first container runs its own program to its end. That end is waited for
//! by READING this store's records ([`gate_reading`]) and by calling NOTHING: every call this
//! emulator serves creates the containers whose conditions are met, a read of another service
//! included — it hands this store's clock over before it answers — so a call made to observe the
//! gate would itself create the container that takes the secrets, on whichever side of the change
//! the host's speed happened to put it. With nothing called in between, the container that takes
//! the secrets is created by the first call made AFTER the change to the secret, whatever the
//! host's speed. Nothing asserts on how long anything took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, container_of, create_cluster, list, logs, ok, poll_until,
    present_count, seed_awsvpc_subnets, secrets_manager, string, ACCOUNT, SIGNED_REGION,
};

/// The Amazon ECS store of the shared engine, as this suite holds it: the records the window
/// above is waited out against ([`gate_reading`]) and the clock pump's claim is taken on.
type EcsStore = ::engine::ServiceState<
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::ComAmazonawsEcsAmazonec2containerservicev20141113State,
>;

/// The log group both containers of every revision below deliver to, and the prefix their
/// streams are named under.
const LOG_GROUP: &str = "/emulator/ecs/secret-lost-before-start";
const STREAM_PREFIX: &str = "ecs";

/// The container that runs FIRST and whose end the other one waits for, and the line it writes.
const GATE: &str = "gate";
const GATE_LINE: &str = "gate-finished";

/// The container that takes the secrets, created only once the gate has finished.
const APP: &str = "app";

/// The image both containers start from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The environment variables the two references expose, and the key the selecting one names.
const WHOLE: &str = "WHOLE";
const JUST_KEY: &str = "JUST_KEY";
const SELECTED_KEY: &str = "PASSWORD";
const PASSWORD: &str = "pa55w0rd-with-length";

/// `Task$lastStatus` values this suite names, and the `Task$stopCode` of a task Amazon ECS
/// could not create the containers of at all beside the one whose essential container ran and
/// exited (`smithy_query(query="shape",shape="TaskStopCode")`).
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The class the agent's account of an execution resource it could not retrieve opens with,
/// spelled out here rather than imported so a wrong wording in the implementation cannot make
/// this suite pass.
const RESOURCE_INITIALIZATION_ERROR: &str = "ResourceInitializationError:";

/// The clause that same account states about WHICH resource it is: a secret of the store the
/// reference named. Spelled out here for the same reason.
const UNABLE_TO_RETRIEVE_SECRET: &str = "unable to retrieve secret from asm";

/// The document the secret holds while the launch is decided.
fn secret_document() -> String {
    json!({ "USERNAME": "probe-user", SELECTED_KEY: PASSWORD }).to_string()
}

/// The program the container that takes the secrets runs: one line reporting the length of
/// each value it was given, so a container that really ran is told from one that never did.
fn app_program() -> String {
    "echo \"marker just_key_len=${#JUST_KEY} whole_len=${#WHOLE}\"".to_string()
}

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the document the references
/// name — and CloudWatch Logs, which both containers deliver to, over ONE shared engine.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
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
    (router, engine)
}

/// The `ClientRequestToken` a write that stores a value carries: the modelled member is at
/// least 32 characters long, so one is composed from the name the write is made under.
fn request_token(name: &str) -> String {
    let mut token = format!("{name}-version-");
    while token.len() < 32 {
        token.push('0');
    }
    token
}

/// Create the secret `name` holding `value` through Secrets Manager's OWN API, and answer the
/// ARN it allocated — the ARN both references name it by.
async fn create_secret(router: &MultiServiceRouter, name: &str, value: &str, case: &str) -> String {
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": name,
            "SecretString": value,
            "ClientRequestToken": request_token(name),
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Store `value` as the secret's current value, through that service's own API.
async fn put_secret_value(router: &MultiServiceRouter, name: &str, value: &str, case: &str) {
    secrets_manager(
        router,
        "PutSecretValue",
        json!({
            "SecretId": name,
            "SecretString": value,
            "ClientRequestToken": request_token(&format!("{name}-next")),
        }),
        case,
    )
    .await;
}

/// Delete the secret `name` holds, so the account no longer holds a value to retrieve.
async fn delete_secret(router: &MultiServiceRouter, name: &str, case: &str) {
    secrets_manager(
        router,
        "DeleteSecret",
        json!({ "SecretId": name, "ForceDeleteWithoutRecovery": true }),
        case,
    )
    .await;
}

/// The log configuration both containers of a revision carry.
fn log_configuration() -> Value {
    json!({
        "logDriver": "awslogs",
        "options": {
            "awslogs-group": LOG_GROUP,
            "awslogs-region": SIGNED_REGION,
            "awslogs-stream-prefix": STREAM_PREFIX,
        },
    })
}

/// Register one Fargate revision of `family`: the gate, and the container that takes the two
/// references and is created only once the gate has finished.
async fn register(router: &MultiServiceRouter, family: &str, secret_arn: &str, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "512",
            "memory": "1024",
            "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/secret-lost-exec"),
            "containerDefinitions": [
                {
                    "name": GATE,
                    "image": IMAGE,
                    // "The COMPLETE and SUCCESS dependency conditions can't be set on an
                    // essential container" (`ContainerDependency$condition`), so the container
                    // whose end the other waits for is not one.
                    "essential": false,
                    "command": ["sh", "-c", format!("echo {GATE_LINE}")],
                    "logConfiguration": log_configuration(),
                },
                {
                    "name": APP,
                    "image": IMAGE,
                    "essential": true,
                    "command": ["sh", "-c", app_program()],
                    "dependsOn": [{ "containerName": GATE, "condition": "SUCCESS" }],
                    "secrets": [
                        { "name": WHOLE, "valueFrom": secret_arn },
                        {
                            "name": JUST_KEY,
                            "valueFrom": format!("{secret_arn}:{SELECTED_KEY}::"),
                        },
                    ],
                    "logConfiguration": log_configuration(),
                },
            ],
        }),
        case,
    )
    .await;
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
    string(&body["tasks"][0], "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, cluster: &str, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task_arn] }),
        case,
    )
    .await;
    body["tasks"][0].clone()
}

/// That same task once it reports `wanted`, looked for until it does: where a task is left is
/// the clock's, so this waits for the STATUS rather than for a span.
async fn task_reporting(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    wanted: &str,
    case: &str,
) -> Value {
    poll_until(
        case,
        &format!("the task {task_arn} to report {wanted}"),
        || describe(router, cluster, task_arn, case),
        |task| task["lastStatus"] == json!(wanted),
    )
    .await
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own `awslogs-stream-prefix`
/// documentation states. Spelled out here rather than imported.
fn stream_of(container: &str, task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{container}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages one container's stream holds, oldest first — none for a stream nothing has
/// been delivered to, which a read of an unknown stream answers as well.
async fn delivered(router: &MultiServiceRouter, container: &str, task_arn: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream_of(container, task_arn),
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

/// What this store's own records say the GATE has reached: the `lastStatus` it reports and the
/// exit status its program ended with, as `{ "lastStatus": ..., "exitCode": ... }` — and `null`
/// for a task or a container the store does not hold.
///
/// A read of the records and nothing else: it takes the store's guard, copies the two values and
/// drops it, so it materialises no transition, starts no container and hands no clock over. That
/// is what makes it the one way this suite can wait for the gate's end — see [`gate_finished`].
fn gate_reading(state: &EcsStore, task_arn: &str) -> Value {
    let store = state.lock();
    store
        .tasks
        .get(task_arn)
        .and_then(|task| {
            task.containers
                .iter()
                .find(|container| container.name.as_deref() == Some(GATE))
        })
        .map(|container| {
            json!({
                "lastStatus": container.last_status,
                "exitCode": container.exit_code,
            })
        })
        .unwrap_or(Value::Null)
}

/// Wait until the GATE has run its program to its end with a zero status — the condition the
/// container that takes the secrets waits for (`ContainerDependency$condition` `SUCCESS`) — and
/// answer what the gate reached.
///
/// Waited for by READING the records ([`gate_reading`]), because waiting for it through a CALL
/// would decide the outcome: every call this emulator serves materialises what this store's clock
/// owes and creates the containers whose conditions are met, and a read of ANOTHER service does
/// too — the owing service records how to hand its clock over and the serving one asks that
/// register before it answers — so the container that takes the secrets would be created by the
/// very call made to observe the gate, before this suite has changed the secret, whenever the host
/// is fast enough to have recorded the gate's exit first.
async fn gate_finished(state: &EcsStore, task_arn: &str, case: &str) -> Value {
    poll_until(
        case,
        "the gate's own program to have ended with a zero status",
        || async { gate_reading(state, task_arn) },
        |gate| gate["lastStatus"] == json!(STOPPED) && gate["exitCode"] == json!(0),
    )
    .await
}

/// What happens to the secret while the gate runs, which is the one thing the rows differ in.
#[derive(Debug, Clone, Copy)]
enum Change {
    /// Nothing: the value is still there when the container that takes it is created.
    None,
    /// The account no longer holds the secret at all.
    Deleted,
    /// The document it holds no longer states the key the reference selects.
    KeyRemoved,
    /// Its value is no document of keys at all, so no selector names a key of it.
    NotADocument,
}

/// One row: what happens to the secret, and what the agent's account of the failure has to
/// state about it.
#[derive(Debug)]
struct Row {
    case: &'static str,
    change: Change,
    /// Every clause the `stoppedReason` must state, and EMPTY for the control row, whose task
    /// takes no such stop at all.
    clauses: &'static [&'static str],
    /// Whether that reason names the secret the reference pointed at — which a failure the
    /// owning service answered ABOUT that secret does, while one about a secret the account
    /// no longer holds is the answer to the lookup itself.
    names_the_secret: bool,
}

/// The rows: the ways the value a container's reference selects is unavailable by the time
/// that container is created, and the control that leaves it where it was.
const ROWS: &[Row] = &[
    Row {
        case: "the secret is gone from the account",
        change: Change::Deleted,
        clauses: &[UNABLE_TO_RETRIEVE_SECRET],
        names_the_secret: false,
    },
    Row {
        case: "the document no longer states the key the selector names",
        change: Change::KeyRemoved,
        clauses: &[UNABLE_TO_RETRIEVE_SECRET, SELECTED_KEY],
        names_the_secret: true,
    },
    Row {
        case: "the value is no document of keys at all",
        change: Change::NotADocument,
        clauses: &[UNABLE_TO_RETRIEVE_SECRET, "Invalid JSON format for secret"],
        names_the_secret: true,
    },
    Row {
        case: "the value is still there when the container is created",
        change: Change::None,
        clauses: &[],
        names_the_secret: false,
    },
];

/// RULE: a task whose container's `secrets` no longer resolve when that container is CREATED
/// reaches the terminal `STOPPED` status with the stop of a task whose containers Amazon ECS
/// could not create — `TaskFailedToStart`, no `exitCode` on that container and the agent's
/// account of the resource it could not retrieve — rather than going on reporting a status no
/// container of it is behind; and the same revision whose value is still there runs its
/// container and reports what its program did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_value_that_goes_away_before_its_container_is_created_stops_the_task() {
    let (router, engine) = emulator();
    let cluster = "secretlost";
    let state = service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::service_state(
        &*engine,
    )
    .expect("the shared engine carries the Amazon ECS store");
    // Claimed and never released, so no pump of this store moves these tasks between the
    // calls below: the container that takes the secrets is created by a call of this test
    // alone, and the window the rule is about is waited out without making one
    // ([`gate_finished`]), which is what puts the change to the secret strictly before it.
    let claimed = state.lock().start_task_clock_pump();
    assert!(
        claimed.is_some(),
        "expected the clock pump of a fresh store to be claimable"
    );

    create_cluster(&router, cluster, "a value lost before its container is created").await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected CreateLogGroup to answer 200, got {status} with {created}"
    );

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("secret-lost-{index}");
        let secret_arn = create_secret(&router, &name, &secret_document(), case).await;
        let family = format!("secretlost{index}");
        register(&router, &family, &secret_arn, case).await;
        let task_arn = run_task(&router, cluster, &family, case).await;

        // The task RUNS: the gate is its first container, and the one that takes the secrets
        // waits for the gate to finish, so it is still `PENDING` here.
        let running = task_reporting(&router, cluster, &task_arn, RUNNING, case).await;
        let app = container_of(&running, APP, case);
        assert_eq!(
            app["lastStatus"],
            json!("PENDING"),
            "case {case:?}: expected the dependent container to be waiting, got {running}"
        );

        // The gate has finished, waited for by reading this store's records and calling nothing
        // ([`gate_finished`]), so the container that takes the secrets is not created while this
        // waits however fast the host runs.
        let gate = gate_finished(&state, &task_arn, case).await;
        assert_eq!(
            gate,
            json!({ "lastStatus": STOPPED, "exitCode": 0 }),
            "case {case:?}: expected the gate to have ended successfully, got {gate}"
        );

        // The change this row is about, made with the gate finished and the container that
        // takes the secrets not created yet.
        match row.change {
            Change::None => {}
            Change::Deleted => delete_secret(&router, &name, case).await,
            Change::KeyRemoved => {
                put_secret_value(&router, &name, &json!({ "USERNAME": "probe-user" }).to_string(), case)
                    .await
            }
            Change::NotADocument => {
                put_secret_value(&router, &name, "a plain pass phrase", case).await
            }
        }

        // And the task settles either way, which is what a client waiting on it returns on.
        let settled = task_reporting(&router, cluster, &task_arn, STOPPED, case).await;
        let app = container_of(&settled, APP, case);
        // The gate ran whatever became of the value the OTHER container takes, so its own line
        // is in its own stream of the group the configuration names — read now, because reading
        // it earlier is a call, and a call is what creates the container this row is about.
        let gate_lines = delivered(&router, GATE, &task_arn).await;
        assert_eq!(
            gate_lines,
            vec![GATE_LINE.to_string()],
            "case {case:?}: expected the gate to report {GATE_LINE:?}, got {gate_lines:?}"
        );
        if row.clauses.is_empty() {
            // The control: the container was created, so it reports the status its program
            // ended with and the line it wrote is in its own stream.
            assert_eq!(
                settled["stopCode"],
                json!(ESSENTIAL_CONTAINER_EXITED),
                "case {case:?}: expected the stop of a task whose container ran, got {settled}"
            );
            assert_eq!(
                present_count(&app, "exitCode", case),
                Some(0),
                "case {case:?}: expected the container's own exit status, got {settled}"
            );
            let lines = delivered(&router, APP, &task_arn).await;
            assert_eq!(
                lines,
                vec![format!(
                    "marker just_key_len={} whole_len={}",
                    PASSWORD.chars().count(),
                    secret_document().chars().count()
                )],
                "case {case:?}: expected the container's own line, got {lines:?}"
            );
            continue;
        }
        assert_eq!(
            settled["stopCode"],
            json!(TASK_FAILED_TO_START),
            "case {case:?}: expected the stop of a task whose containers were never created, \
             got {settled}"
        );
        let reason = string(&settled, "stoppedReason", case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
            "case {case:?}: expected a reason beginning {RESOURCE_INITIALIZATION_ERROR:?}, got \
             {reason:?}"
        );
        for clause in row.clauses {
            assert!(
                reason.contains(clause),
                "case {case:?}: expected the reason to state {clause:?}, got {reason:?}"
            );
        }
        assert_eq!(
            reason.contains(&secret_arn),
            row.names_the_secret,
            "case {case:?}: expected naming {secret_arn} in the reason to be \
             {}, got {reason:?}",
            row.names_the_secret
        );
        assert_eq!(
            present_count(&app, "exitCode", case),
            None,
            "case {case:?}: a container that was never created reports no exitCode, got {settled}"
        );
        let lines = delivered(&router, APP, &task_arn).await;
        assert!(
            lines.is_empty(),
            "case {case:?}: nothing is delivered for a container that never ran, got {lines:?}"
        );
    }
}
