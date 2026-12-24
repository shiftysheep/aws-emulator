// SPDX-License-Identifier: CC0-1.0

//! What a function-backed action that DERIVES an output artifact is handed, and what it
//! publishes — end to end over the wire each service speaks, with CodePipeline, S3 and
//! Lambda mounted on one engine, so the function really runs and really writes the object
//! it was told to produce.
//!
//! The rule under test: the job CodePipeline hands the party performing an action states
//! the artifact-store object for EVERY artifact the action's declaration says it produces
//! (`JobData$outputArtifacts`) and, whenever the action touches an artifact at all, the
//! temporary credentials for that artifact store (`JobData$artifactCredentials`, "temporary
//! credentials ... which can be used to access input and output artifacts in the S3 bucket
//! used to store artifact for the pipeline") — so a worker can read what it was given,
//! WRITE what it derives, and report the job done, after which the action's
//! `output.outputArtifacts` locate exactly those objects and the execution succeeds.
//!
//! The rows differ along what the rule generalises over: how many artifacts the action
//! declares it produces (one, several) and whether it also reads one (a derived artifact
//! and an artifact produced from nothing) — the two facts that decide what the job must
//! state and whether its worker needs a session for the store at all.
//!
//! The handler reads `artifactCredentials` by subscript, so a job that carries none fails
//! the action with the `KeyError` that names the absent member rather than leaving a test
//! waiting: the symptom is readable in the action's own record.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern, for the pipeline and the function.
/// IAM is not mounted here, so no role lookup has an answer and the declarations are
/// accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The module and attribute the deployment package carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The name every fixture gives the action whose work derives the artifacts.
const WORK_ACTION: &str = "DeriveArtifacts";

/// The stage holding it.
const WORK_STAGE: &str = "WorkStage";

/// The name of the artifact the source stage produces.
const SOURCE_ARTIFACT: &str = "SourceOutput";

/// How long a wait for a condition the clock owes gives up after — a generous ceiling at
/// which the test reports what it last saw, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The bytes of the source object, which are the bytes of the artifact the source action
/// produces from it — and so the text a derived artifact is derived FROM.
const SOURCE_BYTES: &str = "the bytes a derived artifact is derived from";

/// The handler of the function every row invokes: the shape AWS documents for a Lambda
/// invoke action — read the job out of `event["CodePipeline.job"]`, read the job back with
/// `GetJobDetails`, do the work with the artifact-store credentials that call vends, and
/// report the job.
///
/// Its work is the derive-an-artifact pattern: concatenate every input artifact it was
/// handed, write one derived object per output artifact the job states, at the location the
/// job states for it, and publish what it wrote as the action's output variables.
const DERIVING_HANDLER: &str = r#"
import boto3

PIPELINE = boto3.client("codepipeline")


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    try:
        data = PIPELINE.get_job_details(jobId=job["id"])["jobDetails"]["data"]
        credentials = data["artifactCredentials"]
        store = boto3.client(
            "s3",
            aws_access_key_id=credentials["accessKeyId"],
            aws_secret_access_key=credentials["secretAccessKey"],
            aws_session_token=credentials["sessionToken"],
        )
        read = ""
        for artifact in data["inputArtifacts"]:
            located = artifact["location"]["s3Location"]
            read += store.get_object(
                Bucket=located["bucketName"], Key=located["objectKey"]
            )["Body"].read().decode("utf-8")
        reported = {
            "AccessKeyId": credentials["accessKeyId"],
            "InputText": read,
            "OutputCount": str(len(data["outputArtifacts"])),
        }
        for index, artifact in enumerate(data["outputArtifacts"]):
            located = artifact["location"]["s3Location"]
            store.put_object(
                Bucket=located["bucketName"],
                Key=located["objectKey"],
                Body="{}:{}".format(artifact["name"], read).encode("utf-8"),
            )
            reported["Name{}".format(index)] = artifact["name"]
            reported["Bucket{}".format(index)] = located["bucketName"]
            reported["Key{}".format(index)] = located["objectKey"]
        PIPELINE.put_job_success_result(
            jobId=job["id"], outputVariables=reported
        )
        return {"wrote": reported["OutputCount"]}
    except Exception as error:
        PIPELINE.put_job_failure_result(
            jobId=job["id"],
            failureDetails={
                "type": "JobFailed",
                "message": "{}: {}".format(type(error).__name__, error),
                "externalExecutionId": context.aws_request_id,
            },
        )
        return {"reported": "failure"}
"#;

/// The bytes the handler above writes for the artifact `name`, derived from `input`.
fn derived_bytes(name: &str, input: &str) -> Vec<u8> {
    format!("{name}:{input}").into_bytes()
}

/// One emulator: the shared engine with CodePipeline, S3 and Lambda on it, and the router
/// that dispatches to all three — the execution plane writes the source artifact to S3 and
/// invokes the function through the framework's in-process callback, and the function
/// calls S3 and CodePipeline back through the same emulator.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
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
        Self { router }
    }

    /// One awsJson request to `service`, as its status and parsed body.
    async fn rpc(&self, service: &str, target: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{service}.us-east-1.amazonaws.com/"))
            .header("host", format!("{service}.us-east-1.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target)
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CodePipeline operation that must succeed.
    async fn cp_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .rpc(
                "codepipeline",
                &format!("{PIPELINE_TARGET}.{operation}"),
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One Lambda call: the service speaks restJson1, so each operation has its own method
    /// and URI.
    async fn lambda(&self, method: &str, uri: &str, body: &Value) -> (u16, Value) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let payload = if body.is_null() {
            bytes::Bytes::new()
        } else {
            bytes::Bytes::from(body.to_string())
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://lambda.us-east-1.amazonaws.com{uri}"))
            .header("host", "lambda.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(payload)
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One S3 request, path style, the way the emulated S3 service routes it.
    async fn s3(&self, method: &str, uri: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.us-east-1.amazonaws.com{uri}"))
            .header("host", "s3.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), body.to_vec())
    }

    /// Create a bucket.
    async fn bucket(&self, name: &str) {
        let (status, body) = self.s3("PUT", &format!("/{name}"), b"").await;
        assert_eq!(
            status,
            200,
            "the bucket {name:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Put one object.
    async fn put_object(&self, bucket: &str, key: &str, body: &[u8]) {
        let (status, answered) = self.s3("PUT", &format!("/{bucket}/{key}"), body).await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{key} must be written, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Read one object: the status and the bytes.
    async fn get_object(&self, bucket: &str, key: &str) -> (u16, Vec<u8>) {
        self.s3("GET", &format!("/{bucket}/{key}"), b"").await
    }

    /// Create a `python3.12` function whose code is `source`, and wait for it to reach
    /// `Active` — the state an invocation needs.
    async fn function(&self, name: &str, source: &str) {
        let (status, created) = self
            .lambda(
                "POST",
                "/2015-03-31/functions",
                &json!({
                    "FunctionName": name,
                    "Role": ROLE_ARN,
                    "Runtime": "python3.12",
                    "Handler": HANDLER,
                    "Timeout": 30,
                    "Code": {
                        "ZipFile": base64::engine::general_purpose::STANDARD
                            .encode(package(source)),
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateFunction {name:?} must succeed, got {status} with {created}"
        );
        let uri = format!("/2015-03-31/functions/{name}/configuration");
        let deadline = Instant::now() + WAIT;
        loop {
            let (status, configuration) = self.lambda("GET", &uri, &Value::Null).await;
            assert_eq!(
                status, 200,
                "GetFunctionConfiguration {name:?} must succeed, got {configuration}"
            );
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
}

/// A .zip deployment package holding `source` as `lambda_function.py`, written in memory
/// the way a caller uploads one.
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

/// A pipeline whose first stage produces [`SOURCE_ARTIFACT`] from `bucket`/`source.zip`
/// and whose second invokes `function`, declaring `outputs` as the artifacts that action
/// produces and the source artifact as its input when `reads` says so.
fn declaration(
    name: &str,
    bucket: &str,
    function: &str,
    reads: bool,
    outputs: &[&str],
) -> Value {
    let mut invoke = json!({
        "name": WORK_ACTION,
        "actionTypeId": {
            "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
        },
        "configuration": {"FunctionName": function},
        "outputArtifacts": outputs
            .iter()
            .map(|artifact| json!({"name": artifact}))
            .collect::<Vec<Value>>(),
    });
    if reads {
        invoke["inputArtifacts"] = json!([{"name": SOURCE_ARTIFACT}]);
    }
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": bucket},
        "stages": [
            {
                "name": "Source",
                "actions": [{
                    "name": "SourceAction",
                    "actionTypeId": {
                        "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
                    },
                    "configuration": {
                        "S3Bucket": bucket,
                        "S3ObjectKey": "source.zip",
                        "PollForSourceChanges": "false",
                    },
                    "outputArtifacts": [{"name": SOURCE_ARTIFACT}],
                }],
            },
            {"name": WORK_STAGE, "actions": [invoke]},
        ],
    }})
}

/// The deriving action's execution detail, waited for until it reports a terminal status.
async fn terminal_work_action(emulator: &Emulator, case: &str, pipeline: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok("ListActionExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let detail = listed["actionExecutionDetails"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| detail["actionName"] == json!(WORK_ACTION))
            .cloned();
        if let Some(detail) = &detail {
            let status = detail["status"].as_str().unwrap_or_default();
            if matches!(status, "Succeeded" | "Failed" | "Abandoned") {
                return detail.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deriving action never reached a terminal status, last \
             {detail:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The status of `pipeline`'s newest execution, waited for until it is terminal.
async fn terminal_execution_status(emulator: &Emulator, case: &str, pipeline: &str) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let status = listed["pipelineExecutionSummaries"]
            .as_array()
            .and_then(|summaries| summaries.first())
            .and_then(|summary| summary["status"].as_str())
            .unwrap_or_default()
            .to_string();
        if matches!(status.as_str(), "Succeeded" | "Failed" | "Stopped" | "Superseded") {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution never settled, last {listed}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: a job handed to the party that performs an action states the artifact-store
/// object of every artifact the action declares it produces, with the credentials for that
/// store, so the work can WRITE its derived artifacts — and the action that reported them
/// done publishes exactly those objects, holding exactly the bytes the work wrote.
#[tokio::test]
async fn a_dispatched_job_states_the_objects_its_work_derives_and_the_session_to_write_them() {
    // (case, the action reads the source artifact, the artifacts it declares it produces)
    // — `Invoke/AWS/Lambda` is published for 0 to 5 artifacts either way
    // (`state::built_in_catalog`), so every row's declaration fits the bound.
    let rows: Vec<(&str, bool, Vec<&str>)> = vec![
        (
            "one artifact derived from the input artifact",
            true,
            vec!["Derived"],
        ),
        (
            "several derived artifacts, one of them punctuated",
            true,
            vec!["Derived_1", "Report2"],
        ),
        (
            "an artifact produced from no input at all",
            false,
            vec!["Fresh"],
        ),
    ];

    let emulator = Emulator::new();
    emulator.function("artifact-deriver", DERIVING_HANDLER).await;

    for (index, (case, reads, outputs)) in rows.into_iter().enumerate() {
        let pipeline = format!("derived-artifacts-{index}");
        emulator.bucket(&pipeline).await;
        emulator
            .put_object(&pipeline, "source.zip", SOURCE_BYTES.as_bytes())
            .await;
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(&pipeline, &pipeline, "artifact-deriver", reads, &outputs),
            )
            .await;

        let detail = terminal_work_action(&emulator, case, &pipeline).await;
        assert_eq!(
            detail["status"],
            json!("Succeeded"),
            "case {case:?}: the work derived its artifacts and reported the job done, got \
             {detail}"
        );
        let reported = &detail["output"]["outputVariables"];
        let expected_input = if reads { SOURCE_BYTES } else { "" };
        assert_eq!(
            (
                reported["OutputCount"].clone(),
                reported["InputText"].clone()
            ),
            (json!(outputs.len().to_string()), json!(expected_input)),
            "case {case:?}: the job states one object per declared output artifact and the \
             input the work read, got {detail}"
        );
        assert!(
            !reported["AccessKeyId"].as_str().unwrap_or_default().is_empty(),
            "case {case:?}: the work was served a session for the artifact store, got \
             {detail}"
        );

        // Every object the work was told to write is in the pipeline's artifact store,
        // under a key of its own, holding the bytes the work derived.
        let mut handed: Vec<(String, String, String)> = Vec::new();
        for (position, name) in outputs.iter().enumerate() {
            let located = |member: &str| {
                reported[format!("{member}{position}")]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            };
            let (held_name, bucket, key) = (located("Name"), located("Bucket"), located("Key"));
            assert_eq!(
                (held_name.as_str(), bucket.as_str()),
                (*name, pipeline.as_str()),
                "case {case:?}: the job states {name:?} in the pipeline's artifact store, \
                 got {detail}"
            );
            assert!(
                handed.iter().all(|(_, _, held)| held != &key),
                "case {case:?}: each artifact is written to an object of its own, got \
                 {key:?} again"
            );
            let (status, body) = emulator.get_object(&bucket, &key).await;
            assert_eq!(
                (status, body),
                (200, derived_bytes(name, expected_input)),
                "case {case:?}: s3://{bucket}/{key} holds the bytes the work derived for \
                 {name:?}"
            );
            handed.push((held_name, bucket, key));
        }

        // What the settled run PUBLISHED is those same objects, named from the
        // declaration: one `ArtifactDetail` per declared output artifact.
        let published: Vec<Value> = handed
            .iter()
            .map(|(name, bucket, key)| json!({"name": name, "s3location": {"bucket": bucket, "key": key}}))
            .collect();
        assert_eq!(
            detail["output"]["outputArtifacts"],
            json!(published),
            "case {case:?}: the run publishes the objects its work was handed, got {detail}"
        );

        // ... and the execution the action belongs to succeeds, which is what the whole
        // derive-an-artifact pattern is for.
        let settled = terminal_execution_status(&emulator, case, &pipeline).await;
        assert_eq!(
            settled, "Succeeded",
            "case {case:?}: the execution succeeds once the derived artifacts are \
             published, got {settled:?} with {detail}"
        );
    }
}
