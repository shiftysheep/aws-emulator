// SPDX-License-Identifier: CC0-1.0

//! What a RUNNING EventBridge Pipe whose SOURCE is an Amazon SQS queue and whose TARGET is an
//! AWS BATCH JOB QUEUE does, end to end over the wire.
//!
//! Three crates have to agree for the rule to hold — EventBridge Pipes runs the pipe, Amazon
//! SQS holds the source it polls with no client action, AWS Batch holds the queue the jobs are
//! submitted onto and the definition they run — so the suite lives here rather than in any one
//! of them. Every call goes through `MultiServiceRouter::dispatch`, the one path a
//! socket-served request takes: the message is sent with `SendMessage` and the submitted jobs
//! are read back with `ListJobs`/`DescribeJobs`, with nothing in between asked to do anything.
//!
//! RULE: a RUNNING pipe whose `Target` names a Batch job queue SUBMITS one job onto that queue
//! for each event its target stage was handed — the job its
//! `PipeTargetBatchJobParameters` describe: the `JobName` it carries, the `JobDefinition` it
//! runs, and every override those parameters state, among them the `RetryStrategy` that
//! "overrides the retry strategy defined in the job definition" while the definition itself
//! keeps the one it was registered with. The source record then leaves the queue.
//!
//! Nothing here submits a job: the only data-plane call a row makes is the `SendMessage` that
//! puts one message on the source queue. Every job read back off the queue got there because
//! the pipe submitted it, so a pipe that reports `RUNNING` and submits nothing leaves
//! `ListJobs` empty and the row fails.
//!
//! The rows differ along what the rule generalises over: whether the pipe configures a retry
//! strategy at all (so the definition's own stands), how its attempts compare with the
//! definition's, which other overrides the submission carries, and how many records one batch
//! covers.
//!
//! The member names are the pipes model's own
//! (`smithy_query(query="shape", shape="PipeTargetParameters,PipeTargetBatchJobParameters")`)
//! and the Batch surface is that service's own
//! (`smithy_query(query="operation", operation="SubmitJob,ListJobs,DescribeJobs", model_path="services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json")`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, which is what each handler reads its Region
/// from.
const REGION: &str = "us-west-2";

/// The role every pipe below names. Nothing in this suite turns on its policies: the engine
/// carries no IAM store, which says nothing about what the role may do.
const ROLE: &str = "arn:aws:iam::000000000000:role/pipes-sqs-to-batch";

/// The `CurrentState` a pipe that is moving records rests in.
const RUNNING: &str = "RUNNING";

/// How long work the pipe owes — settling into `RUNNING`, polling the message, submitting the
/// job and draining the source — is given before a row fails. Far above the data plane's own
/// poll interval and the span a pipe takes to settle, so a row fails only when the work did
/// not happen at all and a loaded host does not make a slow pass look like a missing one.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a queue, a job queue or a pipe is looked at again while waiting for a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The `attempts` every JOB DEFINITION below is registered with: "the number of times to move
/// a job to the `RUNNABLE` status" (`RetryStrategy$attempts`), which a pipe's own strategy
/// overrides and which the definition keeps either way.
const DEFINITION_ATTEMPTS: i64 = 2;

/// The queue attributes that together say how many messages the source still HOLDS: the ones
/// waiting on it plus the ones a consumer has taken and not deleted.
const HELD_ATTRIBUTES: [&str; 2] = [
    "ApproximateNumberOfMessages",
    "ApproximateNumberOfMessagesNotVisible",
];

/// Pipes, Amazon SQS and AWS Batch on ONE engine, exactly as `core/router/src/lib.rs` mounts
/// them. Request authentication is off, as in every other suite here.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_pipes_pipes::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request. The signature is never checked: this router runs with request
/// authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, \
         Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One Amazon SQS `awsJson` call that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} answered {status} {parsed}"
    );
    parsed
}

/// One `restJson1` call on `path`, against the service whose signing name is `signing_name`.
async fn rest(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(body.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One AWS Batch call that must answer 200 (`restJson1`, one path per operation).
async fn batch(router: &MultiServiceRouter, case: &str, path: &str, body: Value) -> Value {
    let (status, answered) = rest(router, "batch", "POST", path, Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AWS Batch {path} answered {status} {answered}"
    );
    answered
}

/// One EventBridge Pipes call over its `restJson1` wire, on the URI the operation's `@http`
/// binding declares (`POST /v1/pipes/{Name}`, `GET /v1/pipes/{Name}`).
async fn pipes(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    rest(router, "pipes", method, path, body).await
}

/// A queue called `name`; answers its url and the ARN a pipe names it by.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    (url, arn)
}

/// A Batch job queue over a MANAGED Fargate compute environment, both named after `case`;
/// answers the job queue's ARN once the environment it is over reports `VALID`.
async fn given_job_queue(router: &MultiServiceRouter, case: &str) -> String {
    let created = batch(
        router,
        case,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": format!("{case}-ce"),
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": 16,
                "subnets": ["subnet-1111"],
                "securityGroupIds": ["sg-1111"],
            },
        }),
    )
    .await;
    let environment = created["computeEnvironmentArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no computeEnvironmentArn in {created}"))
        .to_string();
    // The environment reaches VALID on the service's own clock, so the queue is created once
    // it is there: no row submits onto a queue whose capacity is still coming up. A LOOK AGAIN
    // until the condition holds, never a fixed pause.
    let deadline = Instant::now() + BUDGET;
    loop {
        let described = batch(
            router,
            case,
            "/v1/describecomputeenvironments",
            json!({ "computeEnvironments": [environment] }),
        )
        .await;
        let valid = described["computeEnvironments"]
            .as_array()
            .and_then(|listed| listed.first())
            .and_then(|held| held["status"].as_str())
            == Some("VALID");
        if valid {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the compute environment to reach VALID, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    let queue = batch(
        router,
        case,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": format!("{case}-queue"),
            "priority": 1,
            "computeEnvironmentOrder": [{ "order": 1, "computeEnvironment": environment }],
        }),
    )
    .await;
    queue["jobQueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no jobQueueArn in {queue}"))
        .to_string()
}

/// A `container` job definition named after `case`, registered with [`DEFINITION_ATTEMPTS`]
/// attempts of its own; answers its name.
async fn given_job_definition(router: &MultiServiceRouter, case: &str) -> String {
    let name = format!("{case}-definition");
    batch(
        router,
        case,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": name,
            "type": "container",
            "retryStrategy": { "attempts": DEFINITION_ATTEMPTS },
            "containerProperties": {
                "image": "busybox",
                "command": ["/bin/sh", "-c", "exit 0"],
                "resourceRequirements": [
                    { "type": "VCPU", "value": "1" },
                    { "type": "MEMORY", "value": "512" },
                ],
            },
        }),
    )
    .await;
    name
}

/// The `attempts` the job definition `name` reports as its own, read back through Batch's own
/// `DescribeJobDefinitions`.
async fn definitions_attempts(router: &MultiServiceRouter, case: &str, name: &str) -> Option<i64> {
    let described = batch(
        router,
        case,
        "/v1/describejobdefinitions",
        json!({ "jobDefinitionName": name }),
    )
    .await;
    described["jobDefinitions"]
        .as_array()
        .and_then(|listed| listed.first())
        .and_then(|held| held["retryStrategy"]["attempts"].as_i64())
}

/// Every job of `queue` whose `jobName` is `job_name`, as `DescribeJobs` details them, once
/// there are at least `want` of them — or whatever is there when the budget lapses.
///
/// A LOOK AGAIN until the condition holds, never a fixed pause: the submission is work the
/// pipe owes on its own clock.
async fn waited_for_jobs(
    router: &MultiServiceRouter,
    case: &str,
    queue: &str,
    job_name: &str,
    want: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let listed = batch(
            router,
            case,
            "/v1/listjobs",
            json!({
                "jobQueue": queue,
                // "The value of the filter is a case-insensitive match for the job name"
                // (`ListJobs$filters`, `JOB_NAME`): a listing with a filter reports jobs of
                // ANY status, so this reads the SUBMISSION rather than whichever status the
                // job has reached by now.
                "filters": [{ "name": "JOB_NAME", "values": [job_name] }],
            }),
        )
        .await;
        let ids: Vec<Value> = listed["jobSummaryList"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|summary| summary["jobId"].as_str().map(|id| json!(id)))
            .collect();
        if ids.len() >= want || Instant::now() >= deadline {
            if ids.is_empty() {
                return Vec::new();
            }
            let described = batch(
                router,
                case,
                "/v1/describejobs",
                json!({ "jobs": ids }),
            )
            .await;
            return described["jobs"].as_array().cloned().unwrap_or_default();
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How many messages the queue at `url` still holds: the visible ones plus the ones a consumer
/// has taken and not deleted.
async fn held_by(router: &MultiServiceRouter, case: &str, url: &str) -> i64 {
    let answered = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": HELD_ATTRIBUTES }),
    )
    .await;
    HELD_ATTRIBUTES
        .iter()
        .map(|attribute| {
            answered["Attributes"][*attribute]
                .as_str()
                .and_then(|count| count.parse::<i64>().ok())
                .unwrap_or_default()
        })
        .sum()
}

/// Wait until the queue at `url` holds nothing, and answer what the last read said.
async fn waited_until_drained(router: &MultiServiceRouter, case: &str, url: &str) -> i64 {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = held_by(router, case, url).await;
        if held == 0 || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until the pipe `name` reports it RUNS, which is the state it moves records in.
async fn wait_until_running(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, described) = pipes(router, "GET", &format!("/v1/pipes/{name}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribePipe answered {status} {described}"
        );
        if described["CurrentState"].as_str() == Some(RUNNING) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the pipe to reach {RUNNING}, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row of the table: the `BatchJobParameters` the pipe submits under, how many records it
/// moves, and what the submitted jobs must carry.
struct Row {
    case: &'static str,
    /// `RetryStrategy.Attempts` as the pipe configures it, `None` for a pipe that configures
    /// no strategy at all.
    attempts: Option<i64>,
    /// `Parameters`: the substitutions the submission carries.
    parameters: &'static [(&'static str, &'static str)],
    /// `ContainerOverrides.Command`: the command sent to the container.
    command: &'static [&'static str],
    /// The bodies the row sends to the source queue — one job each.
    bodies: &'static [&'static str],
    /// The `attempts` every submitted job must report.
    expected_attempts: i64,
}

/// RULE: a RUNNING pipe whose `Target` names a Batch job queue submits one job per event its
/// target stage was handed, carrying the `JobName` and `JobDefinition` the pipe configured and
/// every override its `BatchJobParameters` state — its own `RetryStrategy` overriding the one
/// the job definition was registered with, which the definition itself keeps — and the source
/// message then leaves the queue.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_sqs_sourced_pipe_submits_one_job_per_record_onto_its_batch_target() {
    let rows: &[Row] = &[
        Row {
            case: "a-strategy-that-overrides-the-definitions-attempts",
            attempts: Some(5),
            parameters: &[],
            command: &[],
            bodies: &[r#"{"tenant":"tenant-amber"}"#],
            expected_attempts: 5,
        },
        Row {
            case: "no-strategy-of-the-pipes-own",
            attempts: None,
            parameters: &[],
            command: &[],
            bodies: &[r#"{"tenant":"tenant-birch"}"#],
            expected_attempts: DEFINITION_ATTEMPTS,
        },
        Row {
            case: "every-override-a-submission-carries",
            attempts: Some(1),
            parameters: &[("shard", "7")],
            command: &["/bin/sh", "-c", "exit 0"],
            bodies: &[r#"{"tenant":"tenant-cedar"}"#],
            expected_attempts: 1,
        },
        Row {
            case: "two-records-in-one-batch",
            attempts: Some(3),
            parameters: &[],
            command: &[],
            bodies: &[r#"{"tenant":"tenant-dawn"}"#, r#"{"tenant":"tenant-elm"}"#],
            expected_attempts: 3,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let (source_url, source_arn) = given_queue(&router, case, &format!("{case}-src")).await;
        let queue_arn = given_job_queue(&router, case).await;
        let definition = given_job_definition(&router, case).await;

        let job_name = format!("{case}-job");
        let mut parameters = json!({
            "JobDefinition": definition,
            "JobName": job_name,
        });
        if let Some(attempts) = row.attempts {
            parameters["RetryStrategy"] = json!({ "Attempts": attempts });
        }
        if !row.parameters.is_empty() {
            parameters["Parameters"] = Value::Object(
                row.parameters
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), json!(value)))
                    .collect(),
            );
        }
        if !row.command.is_empty() {
            parameters["ContainerOverrides"] = json!({ "Command": row.command });
        }

        let (status, created) = pipes(
            &router,
            "POST",
            &format!("/v1/pipes/{case}"),
            Some(json!({
                "Source": source_arn,
                "Target": queue_arn,
                "RoleArn": ROLE,
                "DesiredState": RUNNING,
                "SourceParameters": {
                    "SqsQueueParameters": { "BatchSize": row.bodies.len() },
                },
                "TargetParameters": { "BatchJobParameters": parameters },
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePipe must succeed, got {status} {created}"
        );
        wait_until_running(&router, case, case).await;

        for body in row.bodies {
            sqs(
                &router,
                case,
                "SendMessage",
                &json!({ "QueueUrl": source_url, "MessageBody": body }),
            )
            .await;
        }

        let submitted =
            waited_for_jobs(&router, case, &queue_arn, &job_name, row.bodies.len()).await;
        assert_eq!(
            submitted.len(),
            row.bodies.len(),
            "case {case:?}: expected one job per record the pipe moved, got {submitted:?}"
        );
        for detail in &submitted {
            assert_eq!(
                detail["jobName"].as_str(),
                Some(job_name.as_str()),
                "case {case:?}: expected the job the pipe named, got {detail}"
            );
            assert_eq!(
                detail["jobQueue"].as_str(),
                Some(queue_arn.as_str()),
                "case {case:?}: expected the job on the configured queue, got {detail}"
            );
            assert!(
                detail["jobDefinition"]
                    .as_str()
                    .is_some_and(|named| named.contains(&definition)),
                "case {case:?}: expected the job to run the definition {definition}, got {detail}"
            );
            assert_eq!(
                detail["retryStrategy"]["attempts"].as_i64(),
                Some(row.expected_attempts),
                "case {case:?}: expected the job to carry {} attempts, got {detail}",
                row.expected_attempts
            );
            for (key, value) in row.parameters {
                assert_eq!(
                    detail["parameters"][*key].as_str(),
                    Some(*value),
                    "case {case:?}: expected the parameter {key} the pipe configured, got \
                     {detail}"
                );
            }
            if !row.command.is_empty() {
                let command: Vec<&str> = detail["container"]["command"]
                    .as_array()
                    .map(|listed| {
                        listed
                            .iter()
                            .map(|word| word.as_str().unwrap_or_default())
                            .collect()
                    })
                    .unwrap_or_default();
                assert_eq!(
                    command, row.command,
                    "case {case:?}: expected the command the pipe configured, got {detail}"
                );
            }
        }

        // The DEFINITION keeps its own strategy: the pipe's is an override of the submission,
        // never a write to what the definition was registered with.
        let registered = definitions_attempts(&router, case, &definition).await;
        assert_eq!(
            registered,
            Some(DEFINITION_ATTEMPTS),
            "case {case:?}: expected the definition to keep its own {DEFINITION_ATTEMPTS} \
             attempts, got {registered:?}"
        );

        let left = waited_until_drained(&router, case, &source_url).await;
        assert_eq!(
            left, 0,
            "case {case:?}: expected every delivered message to leave the source, it holds \
             {left}"
        );
    }
}
