// SPDX-License-Identifier: CC0-1.0

//! What a pipeline whose stage holds `Invoke`/`Lambda` actions comes to when the CLIENT
//! makes no further call — the one thing a client that creates a pipeline and then takes a
//! single `ListPipelineExecutions` read depends on.
//!
//! RULE: once a pipeline execution is started, every step it is owed is materialised by the
//! service itself, so an execution whose actions' jobs are reported on reaches a terminal
//! `PipelineExecutionStatus` with no CodePipeline call from the client at all — and the
//! client's FIRST read of it then reports that terminal status, the actions' own outcomes
//! and the settled jobs.
//!
//! So every wait here looks at the SERVICE's own store rather than calling an operation: a
//! suite that polled `ListPipelineExecutions` would be the client driving the execution and
//! could not tell a service that runs a pipeline from one that only moves when asked. The
//! CodePipeline calls come afterwards, and the first of them is the single read.
//!
//! The rows differ along what the rule generalises over: how MANY invoke actions the stage
//! runs at one run order, WHICH of them report their job failed — and so which terminal
//! status the execution reaches — and whether the bucket the source action reads keeps
//! object versions, which is what decides whether the execution pins a version for the
//! revision it sources.
//!
//! Everything is driven with request authentication ON and with IAM and the token service
//! mounted, the way the assembled emulator judges a call: the pipeline's own calls for an
//! action's work carry a signature the emulator VERIFIES, and what the function's run may
//! report is decided by the grant its execution role carries.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::ComAmazonawsCodepipelineCodepipeline20150709State;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// The module and attribute the deployment package below carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The Region everything in this suite lives in — one that is not the Region an unsigned
/// request defaults to, so the calls the execution plane makes for an action are signed for
/// the same Region the client's are.
const REGION: &str = "us-west-2";

/// The object the source action reads, under a prefix, as a client lays a feed out.
const SOURCE_KEY: &str = "feed/input.zip";

/// The artifact the source action produces and every invoke action reads.
const ARTIFACT: &str = "Feed";

/// The prefix an action's `UserParameters` carry to tell the one function that THIS job is
/// the one to report failed.
const FAIL_PREFIX: &str = "fail:";

/// How long a wait for a condition the clock owes looks for it before giving up.
///
/// Each step of an execution becomes due `state::execution::ACTION_STEP` after the one
/// before it and a dispatched invocation is delivered on the Lambda service's own queueing
/// delay, so this is a generous ceiling at which a test reports what it last saw rather
/// than a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The handler every invoke action of a row runs: it reads the job out of
/// `event["CodePipeline.job"]` the way AWS documents and reports that job either failed or
/// succeeded according to its own action's `UserParameters`, carrying the bucket its input
/// artifact lives in — which a worker can only name if the artifact really reached it.
const LAUNCHER: &str = r#"
import json

import boto3

PIPELINE = boto3.client("codepipeline")

FAIL = "fail:"


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    declared = job["data"]["actionConfiguration"]["configuration"]["UserParameters"]
    located = job["data"]["inputArtifacts"][0]["location"]["s3Location"]
    bucket = located["bucketName"]
    if declared.startswith(FAIL):
        PIPELINE.put_job_failure_result(
            jobId=job["id"],
            failureDetails={
                "type": "JobFailed",
                "message": json.dumps(
                    {
                        "note": declared[len(FAIL):],
                        "job": job["id"],
                        "bucket": bucket,
                    }
                ),
            },
        )
        return {"reported": "failure"}
    PIPELINE.put_job_success_result(
        jobId=job["id"],
        outputVariables={"echo": declared, "bucket": bucket},
    )
    return {"reported": "success"}
"#;

/// One emulator with request authentication ON: CodePipeline, Amazon S3, Lambda, IAM and
/// the token service on one engine, the way `core/router` assembles them — so the roles the
/// declaration and the function name are roles the account really holds, the session the
/// function's run is handed resolves to that role's own identity policies, and every
/// request (this suite's own and the ones the execution plane makes for an action) carries
/// a signature the emulator verifies.
struct Emulator {
    router: MultiServiceRouter,
    /// The one engine every mounted service was built from, so a wait can watch the
    /// SERVICE's own store instead of calling an operation.
    engine: std::sync::Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // ON, which is what publishes the key pair this process signs and verifies with —
        // and what makes a call's own credential scope something a service judges.
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Dispatch one SIGNED request: the signature is the one the emulator's own verifier
    /// computes, produced by the shared in-process signer rather than by a recipe of this
    /// suite's own, with the key pair turning authentication on published.
    async fn send(
        &self,
        signing_name: &str,
        region: &str,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, Vec<u8>) {
        let minted = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning request authentication on publishes this process's key pair");
        let host = url
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder
            .body(body.to_vec())
            .expect("the test request must build");
        ::service_common::in_process_sigv4::sign_in_process_request_as(
            &mut request,
            signing_name,
            region,
            &minted.access_key_id,
            &minted.secret_access_key,
        )
        .await
        .expect("the request signs");
        let (parts, signed_body) = request.into_parts();
        let request = ::http::Request::from_parts(parts, bytes::Bytes::from(signed_body));
        let response = self.router.dispatch(request).await;
        let (parts, answered) = response.into_parts();
        (parts.status.as_u16(), answered.to_vec())
    }

    /// One CodePipeline operation, as its status and parsed body.
    async fn cp(&self, operation: &str, body: &Value) -> (u16, Value) {
        let (status, answered) = self
            .send(
                "codepipeline",
                REGION,
                "POST",
                &format!("https://codepipeline.{REGION}.amazonaws.com/"),
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("{PIPELINE_TARGET}.{operation}")),
                ],
                body.to_string().as_bytes(),
            )
            .await;
        let parsed = if answered.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&answered).unwrap_or_else(|error| {
                panic!(
                    "{operation}: response body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&answered)
                )
            })
        };
        (status, parsed)
    }

    /// One CodePipeline operation that must succeed.
    async fn cp_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self.cp(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One awsQuery call against the IAM service mounted beside this one. IAM is global, so
    /// its requests are signed for the Region that service's endpoint serves.
    async fn iam(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&crate::pipeline_lifecycle::form_encode(name));
            body.push('=');
            body.push_str(&crate::pipeline_lifecycle::form_encode(value));
        }
        let (status, answered) = self
            .send(
                "iam",
                "us-east-1",
                "POST",
                "https://iam.amazonaws.com/",
                &[("content-type", "application/x-www-form-urlencoded")],
                body.as_bytes(),
            )
            .await;
        (status, String::from_utf8_lossy(&answered).to_string())
    }

    /// Create the role `name`, trusted by `principal` and carrying `document` as its inline
    /// permissions policy, and answer the ARN IAM holds it under.
    async fn role(&self, name: &str, principal: &str, document: &Value) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": principal},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let (status, body) = self
            .iam(
                "CreateRole",
                &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
            )
            .await;
        assert_eq!(status, 200, "CreateRole {name} must succeed, got {body}");
        let (status, body) = self
            .iam(
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "granted"),
                    ("PolicyDocument", &document.to_string()),
                ],
            )
            .await;
        assert_eq!(status, 200, "PutRolePolicy {name} must succeed, got {body}");
        format!(
            "arn:aws:iam::{}:role/{name}",
            ::engine::emulator_account_id()
        )
    }

    /// Create `bucket` in [`REGION`], keeping object versions when `versioned`, and write
    /// the source object into it.
    async fn source_bucket(&self, bucket: &str, versioned: bool) {
        // "If you don't specify a Region, the bucket is created in the US East (N.
        // Virginia) Region (us-east-1)" (`CreateBucket`), so a bucket of another Region
        // has to STATE that Region as its location constraint.
        let configuration = format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}\
             </LocationConstraint></CreateBucketConfiguration>"
        );
        let (status, answered) = self
            .send(
                "s3",
                REGION,
                "PUT",
                &format!("https://s3.{REGION}.amazonaws.com/{bucket}"),
                &[],
                configuration.as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "the bucket {bucket:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
        if versioned {
            let (status, answered) = self
                .send(
                    "s3",
                    REGION,
                    "PUT",
                    &format!("https://s3.{REGION}.amazonaws.com/{bucket}?versioning"),
                    &[],
                    b"<VersioningConfiguration><Status>Enabled</Status>\
                      </VersioningConfiguration>",
                )
                .await;
            assert_eq!(
                status,
                200,
                "versioning must be enabled on {bucket:?}, got {status} with {}",
                String::from_utf8_lossy(&answered)
            );
        }
        let (status, answered) = self
            .send(
                "s3",
                REGION,
                "PUT",
                &format!("https://s3.{REGION}.amazonaws.com/{bucket}/{SOURCE_KEY}"),
                &[],
                &package("the feed bytes"),
            )
            .await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{SOURCE_KEY} must be written, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Create the `python3.12` function `name`, running as `role`, and wait for it to reach
    /// `Active` — the state an invocation needs.
    async fn function(&self, name: &str, role: &str) {
        let created = json!({
            "FunctionName": name,
            "Role": role,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 30,
            // The deployment package is a blob, carried base64-encoded.
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(LAUNCHER)),
            },
        });
        let (status, answered) = self
            .send(
                "lambda",
                REGION,
                "POST",
                &format!("https://lambda.{REGION}.amazonaws.com/2015-03-31/functions"),
                &[("content-type", "application/json")],
                created.to_string().as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            201,
            "CreateFunction {name:?} must succeed, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
        let url = format!(
            "https://lambda.{REGION}.amazonaws.com/2015-03-31/functions/{name}/configuration"
        );
        let deadline = Instant::now() + WAIT;
        loop {
            let (status, answered) = self.send("lambda", REGION, "GET", &url, &[], b"").await;
            assert_eq!(
                status,
                200,
                "GetFunctionConfiguration {name:?} must succeed, got {}",
                String::from_utf8_lossy(&answered)
            );
            let configuration: Value = serde_json::from_slice(&answered).unwrap_or(Value::Null);
            if configuration["State"] == json!("Active") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the function {name:?} never became Active, last {configuration}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }

    /// The `(pipelineExecutionId, status)` of every execution of `pipeline` the SERVICE's
    /// own store holds, read without calling any operation of it.
    fn held_executions(&self, pipeline: &str) -> Vec<(String, String)> {
        let state = self
            .engine
            .state::<ComAmazonawsCodepipelineCodepipeline20150709State>();
        let store = state.lock();
        store
            .executions
            .values()
            .filter(|record| record.pipeline_name == pipeline)
            .map(|record| {
                (
                    record.pipeline_execution_id.clone(),
                    record.status.clone(),
                )
            })
            .collect()
    }
}

/// Whether `status` is one a `PipelineExecutionStatus` stops at
/// (`smithy_query query="shape" shape="PipelineExecutionStatus"` -> Cancelled, InProgress,
/// Stopped, Stopping, Succeeded, Superseded, Failed).
fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        "Cancelled" | "Stopped" | "Succeeded" | "Superseded" | "Failed"
    )
}

/// Whether `value` is shaped like the UUID a job is identified by: five hyphen-separated
/// groups of 8-4-4-4-12 lower-case hexadecimal digits, the form `JobId`'s modelled pattern
/// (`smithy_query query="shape" shape="JobId"` ->
/// `[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}`) states.
fn uuid_shaped(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups.iter().all(|group| {
            group
                .chars()
                .all(|digit| matches!(digit, '0'..='9' | 'a'..='f'))
        })
}

/// A .zip holding `source` as `lambda_function.py`, written in memory the way a caller
/// uploads a deployment package — and, for the source object, a plausible artifact.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The pipeline a row creates: an S3 source stage producing [`ARTIFACT`] from
/// `bucket`/[`SOURCE_KEY`], and a second stage holding one invoke action per entry of
/// `actions` — all at ONE run order, so the stage runs them at once — each invoking
/// `function` with its own `UserParameters` and reading that artifact.
fn declaration(
    name: &str,
    bucket: &str,
    role: &str,
    function: &str,
    actions: &[(&str, &str)],
) -> Value {
    let invokes: Vec<Value> = actions
        .iter()
        .map(|(action, parameters)| {
            json!({
                "name": action,
                "actionTypeId": {
                    "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
                },
                "runOrder": 1,
                "configuration": {"FunctionName": function, "UserParameters": parameters},
                "inputArtifacts": [{"name": ARTIFACT}],
            })
        })
        .collect();
    json!({
        "pipeline": {
            "name": name,
            "roleArn": role,
            "artifactStore": {"type": "S3", "location": bucket},
            "stages": [
                {
                    "name": "Ingest",
                    "actions": [{
                        "name": "Source",
                        "actionTypeId": {
                            "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
                        },
                        "configuration": {
                            "S3Bucket": bucket,
                            "S3ObjectKey": SOURCE_KEY,
                            "PollForSourceChanges": "false",
                        },
                        "outputArtifacts": [{"name": ARTIFACT}],
                    }],
                },
                {"name": "Work", "actions": invokes},
            ],
        }
    })
}

/// Wait — WITHOUT calling CodePipeline — until every execution of `pipeline` the service
/// holds has reached a terminal status, and answer them.
///
/// This is the whole point of the suite: between the creation and the read that follows, no
/// operation of this service is called at all, so an execution that settles was settled by
/// the service driving it on its own.
async fn settled_unattended(
    emulator: &Emulator,
    case: &str,
    pipeline: &str,
) -> Vec<(String, String)> {
    let deadline = Instant::now() + WAIT;
    loop {
        let held = emulator.held_executions(pipeline);
        if !held.is_empty()
            && held
                .iter()
                .all(|(_, status)| is_terminal(status))
        {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the service never carried an execution of {pipeline:?} to a \
             terminal status with no call of its own API; it holds {held:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The `actionStates` entry `GetPipelineState` reports for `action`.
async fn action_state(emulator: &Emulator, pipeline: &str, action: &str) -> Value {
    let state = emulator
        .cp_ok("GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|stage| stage["actionStates"].as_array().cloned().unwrap_or_default())
        .find(|reported| reported["actionName"] == json!(action))
        .unwrap_or_default()
}

/// The action-execution detail `ListActionExecutions` reports for `action` of `execution`.
async fn action_execution(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    action: &str,
) -> Value {
    let listed = emulator
        .cp_ok(
            "ListActionExecutions",
            &json!({
                "pipelineName": pipeline,
                "filter": {"pipelineExecutionId": execution},
            }),
        )
        .await;
    listed["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(action))
        .cloned()
        .unwrap_or_default()
}

/// One row: the case, whether the source bucket keeps object versions, the stage's actions
/// as `(name, UserParameters)` pairs, and the terminal status its execution reaches.
type Row<'a> = (&'a str, bool, Vec<(&'a str, &'a str)>, &'a str);

/// RULE: a started execution is carried to a terminal `PipelineExecutionStatus` by the
/// SERVICE, so a client that creates such a pipeline and then takes ONE
/// `ListPipelineExecutions` read is answered the status its actions' reported jobs gave it —
/// `Failed` where any job was reported failed and `Succeeded` where none was — with the
/// failing action carrying the worker's own note as its `errorDetails`, the succeeding one
/// carrying the `outputVariables` its worker reported, and the settled job admitting no
/// further result.
#[tokio::test]
async fn an_unattended_invoke_stage_settles_before_the_clients_first_read() {
    let rows: Vec<Row<'_>> = vec![
        (
            "one invoke action reporting success, versioned source bucket",
            true,
            vec![("Echo", "pass-one")],
            "Succeeded",
        ),
        (
            "two siblings at one run order, one of them reporting failure",
            true,
            vec![("Echo", "pass-two"), ("Trip", "fail:the note of run two")],
            "Failed",
        ),
        (
            "three siblings on an unversioned source bucket, the middle one failing",
            false,
            vec![
                ("Echo", "pass-three"),
                ("Trip", "fail:the note of run three"),
                ("Chime", "pass-chime"),
            ],
            "Failed",
        ),
    ];

    let emulator = Emulator::new();
    // The function's run may report its jobs' outcomes and nothing else, and the pipeline's
    // own role may read and write the artifact store and invoke that function — the
    // least-privilege pair a client gives this topology.
    let function_role = emulator
        .role(
            "unattended-function-role",
            "lambda.amazonaws.com",
            &json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": [
                        "codepipeline:PutJobSuccessResult",
                        "codepipeline:PutJobFailureResult",
                    ],
                    "Resource": "*",
                }],
            }),
        )
        .await;
    let pipeline_role = emulator
        .role(
            "unattended-pipeline-role",
            "codepipeline.amazonaws.com",
            &json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Action": ["s3:GetObject", "s3:GetObjectVersion", "s3:PutObject"],
                        "Resource": "arn:aws:s3:::*/*",
                    },
                    {
                        "Effect": "Allow",
                        "Action": "lambda:InvokeFunction",
                        "Resource": "*",
                    },
                ],
            }),
        )
        .await;
    emulator.function("unattended", &function_role).await;

    for (index, (case, versioned, actions, settles)) in rows.into_iter().enumerate() {
        let bucket = format!("unattended-feed-{index}");
        let pipeline = format!("unattended-invokes-{index}");
        emulator.source_bucket(&bucket, versioned).await;
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    &bucket,
                    &pipeline_role,
                    "unattended",
                    &actions,
                ),
            )
            .await;

        // Nothing of this service is called while the execution runs: the creation started
        // it, the service dispatched each action's job, the function reported each of them,
        // and the service rolled the stage and the execution up on those reports.
        let held = settled_unattended(&emulator, case, &pipeline).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: the creation started exactly one execution, got {held:?}"
        );
        let (execution, settled) = held.into_iter().next().unwrap_or_default();

        // The client's FIRST call: one read, which is answered the terminal status.
        let listed = emulator
            .cp_ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let summaries = listed["pipelineExecutionSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let reported: Vec<String> = summaries
            .iter()
            .map(|summary| summary["status"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            reported,
            vec![settles.to_string()],
            "case {case:?}: the client's first read reports the status the reported jobs \
             gave the execution, got {reported:?} ({settled:?} in the store)"
        );

        // Each action carries the outcome ITS own job was reported with.
        for (action, parameters) in &actions {
            let reported = action_state(&emulator, &pipeline, action).await;
            let latest = &reported["latestExecution"];
            match parameters.strip_prefix(FAIL_PREFIX) {
                Some(note) => {
                    assert_eq!(
                        (
                            latest["status"].clone(),
                            latest["errorDetails"]["code"].clone(),
                        ),
                        (json!("Failed"), json!("JobFailed")),
                        "case {case:?}: {action:?} carries the failure its job was reported \
                         with, got {reported}"
                    );
                    let worker: Value = latest["errorDetails"]["message"]
                        .as_str()
                        .and_then(|message| serde_json::from_str(message).ok())
                        .unwrap_or_default();
                    assert_eq!(
                        (worker["note"].clone(), worker["bucket"].clone()),
                        (json!(note), json!(bucket)),
                        "case {case:?}: {action:?}'s errorDetails carry the worker's own \
                         note, got {reported}"
                    );

                    // And the job that failed has TERMINATED: a success reported for it
                    // afterwards is refused as the state error, naming the job the request
                    // named.
                    let job_id = worker["job"].as_str().unwrap_or_default().to_string();
                    assert!(
                        uuid_shaped(&job_id),
                        "case {case:?}: the job the worker reported for is identified by a \
                         UUID, got {job_id:?}"
                    );
                    let (status, refused) = emulator
                        .cp("PutJobSuccessResult", &json!({"jobId": job_id}))
                        .await;
                    assert_eq!(
                        (
                            status,
                            refused["__type"].as_str(),
                            refused["message"].as_str(),
                        ),
                        (
                            400,
                            Some("InvalidJobStateException"),
                            Some(format!("Job with id {job_id} has already terminated").as_str()),
                        ),
                        "case {case:?}: a success for the terminated job is refused, got \
                         {status} with {refused}"
                    );
                }
                None => {
                    assert_eq!(
                        latest["status"],
                        json!("Succeeded"),
                        "case {case:?}: {action:?} takes the success its job was reported \
                         with, got {reported}"
                    );
                    let detail =
                        action_execution(&emulator, &pipeline, &execution, action).await;
                    assert_eq!(
                        detail["output"]["outputVariables"],
                        json!({"echo": parameters, "bucket": bucket}),
                        "case {case:?}: {action:?} published what its job reported, got \
                         {detail}"
                    );
                }
            }
        }
    }
}
