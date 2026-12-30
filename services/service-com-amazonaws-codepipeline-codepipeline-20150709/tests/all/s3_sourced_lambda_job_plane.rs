// SPDX-License-Identifier: CC0-1.0

//! The WHOLE job-worker plane of an Amazon S3 source plus `Invoke`/`AWS`/`Lambda` pipeline,
//! driven end to end on one engine with CodePipeline, Amazon S3, IAM, STS, EventBridge and
//! Lambda mounted — so the execution the create starts really runs the source action, really
//! publishes each state change, really invokes the function, and the function really reports
//! its job back through this same emulator.
//!
//! The rule under test: an execution whose stages hold `Invoke`/`AWS`/`Lambda` actions
//! reaches a terminal `PipelineExecutionStatus` — the action's job is dispatched to the
//! function its configuration names and the RESULT that function reports for the job settles
//! the action, whatever the function reports. Every observable that stands on a settled
//! action follows from that: the artifact-store session a job carries, the continuation token
//! a reported-progress result hands the run the action is dispatched to again, the output
//! variables that resolve into a later action's `resolvedConfiguration`, and the refusal of a
//! result that states both a continuation and an output.
//!
//! The rows differ along what the rule generalises over: WHAT the function reports for its
//! job (output variables, a continuation token, both at once, a digest of the artifact it was
//! handed), which is the only thing that decides how the action settles.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_lambda_awsgirapiservice::state::{
    AsyncInvocationOutcome, ComAmazonawsLambdaAwsgirapiserviceState,
};

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// The Region every call of this suite is signed for and every resource of it lives in — one
/// that is not the default, so a call this emulator makes on its own behalf has to reach the
/// endpoint serving the Region the request named rather than a hard-wired one.
const REGION: &str = "us-west-2";

/// The module and attribute the deployment package carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The runtime the function runs on, one of the `Runtime` values the Lambda model declares.
const RUNTIME: &str = "python3.13";

/// How long a wait for a condition the clock owes gives up after — a generous ceiling at
/// which the test reports what it last saw, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The bytes the source object carries, so a worker that really read the artifact it was
/// handed reports the digest of exactly these.
const SOURCE_BYTES: &[u8] = b"the bundle a job worker is handed";

/// The sentence `PutJobSuccessResult` refuses a result stating both a continuation and an
/// output with, written out here so a reword of it fails this suite. It carries no variable
/// part at all.
const BOTH_REFUSED: &str = "A job can not contain both a continuation token and output variables.";

/// The one handler every row's function runs: the shape AWS documents for a Lambda invoke
/// action — read the job out of `event["CodePipeline.job"]`, do the work, report that job —
/// with the work to do taken from the action's own `UserParameters`, so one deployment
/// package serves every row and what the rows differ in is what the function reports.
const JOB_WORKER: &str = r#"
import hashlib
import json

import boto3
import botocore.exceptions

PIPELINE = boto3.client("codepipeline")


def _declared(data):
    raw = data["actionConfiguration"]["configuration"].get("UserParameters") or "{}"
    try:
        return json.loads(raw)
    except ValueError:
        return {"mode": "echo", "text": raw}


def _digest(job_id):
    details = PIPELINE.get_job_details(jobId=job_id)["jobDetails"]
    data = details["data"]
    credentials = data.get("artifactCredentials") or {}
    issued = all(
        credentials.get(member)
        for member in ("accessKeyId", "secretAccessKey", "sessionToken")
    )
    location = data["inputArtifacts"][0]["location"]["s3Location"]
    store = boto3.client(
        "s3",
        aws_access_key_id=credentials.get("accessKeyId"),
        aws_secret_access_key=credentials.get("secretAccessKey"),
        aws_session_token=credentials.get("sessionToken"),
    )
    body = store.get_object(
        Bucket=location["bucketName"], Key=location["objectKey"]
    )["Body"].read()
    return {
        "credentialsIssued": "yes" if issued else "no",
        "detailsJob": "the event's own" if details["id"] == job_id else details["id"],
        "artifactDigest": hashlib.sha256(body).hexdigest(),
    }


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    job_id = job["id"]
    data = job["data"]
    declared = _declared(data)
    mode = declared.get("mode", "echo")
    try:
        if mode == "mirror":
            PIPELINE.put_job_success_result(
                jobId=job_id, outputVariables={"mirror": declared["seed"][::-1]}
            )
        elif mode == "echo":
            PIPELINE.put_job_success_result(
                jobId=job_id, outputVariables={"echoed": declared["text"]}
            )
        elif mode == "continue":
            token = data.get("continuationToken")
            if token is None:
                PIPELINE.put_job_success_result(
                    jobId=job_id,
                    continuationToken="{}/{}".format(declared["label"], job_id),
                )
            else:
                PIPELINE.put_job_success_result(
                    jobId=job_id,
                    outputVariables={"handedToken": token, "continuedJob": job_id},
                )
        elif mode == "both":
            reported = {}
            try:
                PIPELINE.put_job_success_result(
                    jobId=job_id,
                    continuationToken="{}/{}".format(declared["label"], job_id),
                    outputVariables={"early": "yes"},
                )
                reported["refusedCode"] = "nothing refused it"
            except botocore.exceptions.ClientError as error:
                reported["refusedCode"] = error.response["Error"]["Code"]
                reported["refusedMessage"] = error.response["Error"]["Message"]
            PIPELINE.put_job_success_result(jobId=job_id, outputVariables=reported)
        elif mode == "digest":
            PIPELINE.put_job_success_result(
                jobId=job_id, outputVariables=_digest(job_id)
            )
        return {"reported": job_id}
    except Exception as error:
        PIPELINE.put_job_failure_result(
            jobId=job_id,
            failureDetails={
                "type": "JobFailed",
                "message": "{}: {}".format(type(error).__name__, error),
            },
        )
        return {"reported": "failure"}
"#;

/// One emulator: the shared engine with CodePipeline, Amazon S3, IAM, STS, EventBridge and
/// Lambda on it, and the router that dispatches to all six. The execution plane reads the
/// source object and writes the artifact through S3, publishes every state change onto the
/// account's default event bus, invokes the function through the framework's in-process
/// callback, and the function calls S3 and CodePipeline back through the same emulator — so
/// every one of them has to be mounted.
struct Emulator {
    router: MultiServiceRouter,
    /// The one engine every mounted service was built from, so a test can read the Lambda
    /// store a dispatched invocation settles in — which is how it waits for the function to
    /// have RUN without calling CodePipeline at all.
    engine: std::sync::Arc<engine::InMemoryEngine>,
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
        router.register_service(
            service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// One awsJson request to `service` in [`REGION`], as its status and parsed body.
    async fn rpc(&self, service: &str, target: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{service}.{REGION}.amazonaws.com/"))
            .header("host", format!("{service}.{REGION}.amazonaws.com"))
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
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let payload = if body.is_null() {
            bytes::Bytes::new()
        } else {
            bytes::Bytes::from(body.to_string())
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://lambda.{REGION}.amazonaws.com{uri}"))
            .header("host", format!("lambda.{REGION}.amazonaws.com"))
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
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{uri}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), body.to_vec())
    }

    /// One awsQuery call against the IAM service mounted beside the others.
    async fn iam(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&crate::pipeline_lifecycle::form_encode(name));
            body.push('=');
            body.push_str(&crate::pipeline_lifecycle::form_encode(value));
        }
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/iam/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method("POST")
            .uri("https://iam.amazonaws.com/")
            .header("host", "iam.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(bytes::Bytes::from(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = String::from_utf8(response.into_body().to_vec()).expect("a UTF-8 body");
        (status, payload)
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

    /// Create `bucket` with versioning enabled — what a CodePipeline source bucket is — and
    /// put the source object in it.
    async fn source_bucket(&self, bucket: &str, key: &str) {
        // A bucket outside the Region an unlocated create makes one in states where it
        // belongs, which is what `CreateBucketConfiguration$LocationConstraint` is for.
        let located = format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        );
        let (status, body) = self
            .s3("PUT", &format!("/{bucket}"), located.as_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "the bucket {bucket:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
        let (status, body) = self
            .s3(
                "PUT",
                &format!("/{bucket}?versioning"),
                b"<VersioningConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                  <Status>Enabled</Status></VersioningConfiguration>",
            )
            .await;
        assert_eq!(
            status,
            200,
            "versioning must be enabled on {bucket:?}, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
        let (status, body) = self.s3("PUT", &format!("/{bucket}/{key}"), SOURCE_BYTES).await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{key} must be written, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Create the function `name` running [`JOB_WORKER`] as `role`, and wait for it to reach
    /// `Active` — the state an invocation needs.
    async fn function(&self, name: &str, role: &str) {
        let (status, created) = self
            .lambda(
                "POST",
                "/2015-03-31/functions",
                &json!({
                    "FunctionName": name,
                    "Role": role,
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Timeout": 30,
                    "Code": {
                        "ZipFile": base64::engine::general_purpose::STANDARD
                            .encode(package(JOB_WORKER)),
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateFunction {name:?} must succeed, got {status} with {created}"
        );
        let uri = format!("/2015-03-31/functions/{name}");
        let deadline = Instant::now() + WAIT;
        loop {
            let (status, read) = self.lambda("GET", &uri, &Value::Null).await;
            assert_eq!(
                status, 200,
                "GetFunction {name:?} must succeed, got {status} with {read}"
            );
            if read["Configuration"]["State"] == json!("Active") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the function {name:?} never became Active, last {read}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }

    /// Wait until an invocation of `function` has been DELIVERED — the function has run and
    /// its run has settled — reading the LAMBDA service's own store, so the wait makes no
    /// CodePipeline call of its own and nothing of this test drives the pipeline forward.
    async fn function_has_run(&self, case: &str, function: &str) {
        let deadline = Instant::now() + WAIT;
        loop {
            let state = self
                .engine
                .state::<ComAmazonawsLambdaAwsgirapiserviceState>();
            let settled = {
                let store = state.lock();
                store.functions.get(function).is_some_and(|record| {
                    record.async_invocations.iter().any(|entry| {
                        !matches!(
                            entry.outcome,
                            AsyncInvocationOutcome::Queued | AsyncInvocationOutcome::Delivering
                        )
                    })
                })
            };
            if settled {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: no invocation of the function {function:?} ever ran"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// A .zip deployment package holding `source` as `lambda_function.py`, written in memory the
/// way a caller uploads one.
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

/// The identity policy the pipeline's own service role carries: the artifact store's objects
/// and the function its invoke actions name.
fn pipeline_grant(bucket: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": ["s3:GetObject", "s3:GetObjectVersion", "s3:PutObject"],
                "Resource": format!("arn:aws:s3:::{bucket}/*"),
            },
            {"Effect": "Allow", "Action": "lambda:InvokeFunction", "Resource": "*"},
        ],
    })
}

/// The identity policy the FUNCTION's execution role carries: the job-worker calls its
/// handler makes back to CodePipeline, and the artifact object it reads.
fn worker_grant() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [
                "codepipeline:GetJobDetails",
                "codepipeline:PutJobSuccessResult",
                "codepipeline:PutJobFailureResult",
                "s3:GetObject",
            ],
            "Resource": "*",
        }],
    })
}

/// One `Invoke`/`AWS`/`Lambda` action of `function`, carrying `parameters` as its
/// `UserParameters` and declaring `namespace` where one is given.
fn invoke_action(
    name: &str,
    function: &str,
    parameters: &str,
    namespace: Option<&str>,
    input: Option<&str>,
) -> Value {
    let mut action = json!({
        "name": name,
        "actionTypeId": {
            "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
        },
        "configuration": {"FunctionName": function, "UserParameters": parameters},
    });
    if let Some(namespace) = namespace {
        action["namespace"] = json!(namespace);
    }
    if let Some(input) = input {
        action["inputArtifacts"] = json!([{"name": input}]);
    }
    action
}

/// A V2 pipeline whose first stage sources `key` from `bucket` as the artifact `Bundle` and
/// whose later stages hold one action each.
fn declaration(
    name: &str,
    role: &str,
    bucket: &str,
    key: &str,
    stages: Vec<(&str, Value)>,
) -> Value {
    let mut declared = vec![json!({
        "name": "Source",
        "actions": [{
            "name": "Fetch",
            "actionTypeId": {
                "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
            },
            "configuration": {
                "S3Bucket": bucket,
                "S3ObjectKey": key,
                "PollForSourceChanges": "false",
            },
            "outputArtifacts": [{"name": "Bundle"}],
        }],
    })];
    for (stage, action) in stages {
        declared.push(json!({"name": stage, "actions": [action]}));
    }
    json!({"pipeline": {
        "name": name,
        "roleArn": role,
        "pipelineType": "V2",
        "executionMode": "SUPERSEDED",
        "artifactStore": {"type": "S3", "location": bucket},
        "stages": declared,
    }})
}

/// The one summary `ListPipelineExecutions` reports for `pipeline`, waited for until its
/// status is terminal — the observable the whole job-worker plane stands on.
async fn settled_execution(emulator: &Emulator, case: &str, pipeline: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let newest = listed["pipelineExecutionSummaries"]
            .as_array()
            .and_then(|summaries| summaries.first())
            .cloned()
            .unwrap_or(Value::Null);
        let status = newest["status"].as_str().unwrap_or_default();
        if matches!(
            status,
            "Succeeded" | "Failed" | "Stopped" | "Superseded" | "Cancelled"
        ) {
            return newest;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no execution of {pipeline} settled; last {newest}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Every action execution `ListActionExecutions` reports for `execution`.
async fn action_executions(emulator: &Emulator, pipeline: &str, execution: &str) -> Vec<Value> {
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
        .cloned()
        .unwrap_or_default()
}

/// The action execution named `action`, out of `details`.
fn action<'a>(details: &'a [Value], case: &str, name: &str) -> &'a Value {
    details
        .iter()
        .find(|detail| detail["actionName"] == json!(name))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an action execution named {name}, got {details:?}")
        })
}

/// RULE: an execution whose stages hold Lambda invoke actions reaches a terminal status, and
/// what the function reported for each job is that action's own settled outcome.
///
/// The rows are the four things a function can report for the job it is handed, each asserted
/// over the one observable the plane stands on — the execution's terminal status — and then
/// over what that report made of the action.
#[tokio::test]
async fn an_s3_sourced_lambda_pipeline_settles_on_what_its_functions_report() {
    let emulator = Emulator::new();
    let bucket = "job-plane-artifacts";
    let key = "bundle.zip";
    emulator.source_bucket(bucket, key).await;
    let worker_role = emulator
        .role("job-plane-worker", "lambda.amazonaws.com", &worker_grant())
        .await;
    let pipeline_role = emulator
        .role(
            "job-plane-pipeline",
            service_com_amazonaws_codepipeline_codepipeline_20150709::state::SERVICE_PRINCIPAL,
            &pipeline_grant(bucket),
        )
        .await;
    emulator.function("job-plane-fn", &worker_role).await;

    // Row 1: output variables published under a namespace resolve into the LATER action's
    // configuration, and the pipeline runs to Succeeded.
    let seed = "stressed";
    let pipeline = "job-plane-variables";
    let case = "a reported output variable a later action references";
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                &pipeline_role,
                bucket,
                key,
                vec![
                    (
                        "Produce",
                        invoke_action(
                            "Mirror",
                            "job-plane-fn",
                            &json!({"mode": "mirror", "seed": seed}).to_string(),
                            Some("Rev"),
                            Some("Bundle"),
                        ),
                    ),
                    (
                        "Consume",
                        invoke_action(
                            "Echo",
                            "job-plane-fn",
                            "{\"mode\": \"echo\", \"text\": \"#{Rev.mirror}:after\"}",
                            None,
                            None,
                        ),
                    ),
                ],
            ),
        )
        .await;
    let summary = settled_execution(&emulator, case, pipeline).await;
    assert_eq!(
        summary["status"],
        json!("Succeeded"),
        "case {case:?}: the execution must settle Succeeded, got {summary}"
    );
    let execution = summary["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let details = action_executions(&emulator, pipeline, &execution).await;
    let mirrored: String = seed.chars().rev().collect();
    let producer = action(&details, case, "Mirror");
    assert_eq!(
        producer["output"]["outputVariables"],
        json!({"mirror": mirrored}),
        "case {case:?}: the producing action's output is what its function reported, got \
         {producer}"
    );
    let consumer = action(&details, case, "Echo");
    assert_eq!(
        (
            consumer["input"]["configuration"]["UserParameters"].clone(),
            consumer["input"]["resolvedConfiguration"]["UserParameters"].clone(),
            consumer["output"]["outputVariables"]["echoed"].clone(),
        ),
        (
            json!("{\"mode\": \"echo\", \"text\": \"#{Rev.mirror}:after\"}"),
            json!(format!("{{\"mode\": \"echo\", \"text\": \"{mirrored}:after\"}}")),
            json!(format!("{mirrored}:after")),
        ),
        "case {case:?}: the reference must resolve in resolvedConfiguration while \
         configuration keeps the declaration, got {consumer}"
    );
}

/// RULE (same rule, the continuation row): a result that carries ONLY a continuation token
/// reports progress rather than an outcome, so the action is dispatched again and the run it
/// is dispatched to is handed exactly that token.
#[tokio::test]
async fn a_reported_continuation_token_reaches_the_run_the_action_is_dispatched_to_again() {
    let emulator = Emulator::new();
    let bucket = "job-plane-continuation";
    let key = "bundle.zip";
    let case = "a function that reports progress with a token";
    emulator.source_bucket(bucket, key).await;
    let worker_role = emulator
        .role("continuation-worker", "lambda.amazonaws.com", &worker_grant())
        .await;
    let pipeline_role = emulator
        .role(
            "continuation-pipeline",
            service_com_amazonaws_codepipeline_codepipeline_20150709::state::SERVICE_PRINCIPAL,
            &pipeline_grant(bucket),
        )
        .await;
    emulator.function("continuation-fn", &worker_role).await;
    let pipeline = "job-plane-continued";
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                &pipeline_role,
                bucket,
                key,
                vec![(
                    "Report",
                    invoke_action(
                        "Hold",
                        "continuation-fn",
                        &json!({"mode": "continue", "label": "phase"}).to_string(),
                        None,
                        Some("Bundle"),
                    ),
                )],
            ),
        )
        .await;

    let summary = settled_execution(&emulator, case, pipeline).await;
    assert_eq!(
        summary["status"],
        json!("Succeeded"),
        "case {case:?}: the continued action settles the execution, got {summary}"
    );
    let execution = summary["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let details = action_executions(&emulator, pipeline, &execution).await;
    let reported = action(&details, case, "Hold");
    let variables = &reported["output"]["outputVariables"];
    let handed = variables["handedToken"].as_str().unwrap_or_default();
    let continued = variables["continuedJob"].as_str().unwrap_or_default();
    assert!(
        handed.starts_with("phase/") && handed.len() > "phase/".len(),
        "case {case:?}: the continued run must be handed the token the first run published, \
         got {reported}"
    );
    assert_ne!(
        handed,
        format!("phase/{continued}"),
        "case {case:?}: the token names the FIRST job, so the run it reaches is a later one, \
         got {reported}"
    );
    // One action execution, not two: a continued action is the same run carrying on.
    let runs = details
        .iter()
        .filter(|detail| detail["actionName"] == json!("Hold"))
        .count();
    assert_eq!(
        runs, 1,
        "case {case:?}: a continued action is one action execution, got {details:?}"
    );
}

/// RULE (same rule, the refused row): a result stating BOTH a continuation token and output
/// variables is refused — "outputVariables can be included only when there is no continuation
/// token on the request" — and the refusal moves nothing, so a later result on the same job
/// still settles the action.
#[tokio::test]
async fn a_result_stating_both_a_continuation_and_an_output_is_refused_and_moves_nothing() {
    let emulator = Emulator::new();
    let bucket = "job-plane-both";
    let key = "bundle.zip";
    let case = "a function that states a continuation and an output at once";
    emulator.source_bucket(bucket, key).await;
    let worker_role = emulator
        .role("both-worker", "lambda.amazonaws.com", &worker_grant())
        .await;
    let pipeline_role = emulator
        .role(
            "both-pipeline",
            service_com_amazonaws_codepipeline_codepipeline_20150709::state::SERVICE_PRINCIPAL,
            &pipeline_grant(bucket),
        )
        .await;
    emulator.function("both-fn", &worker_role).await;
    let pipeline = "job-plane-refused";
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                &pipeline_role,
                bucket,
                key,
                vec![(
                    "Report",
                    invoke_action(
                        "Both",
                        "both-fn",
                        &json!({"mode": "both", "label": "phase"}).to_string(),
                        None,
                        Some("Bundle"),
                    ),
                )],
            ),
        )
        .await;

    let summary = settled_execution(&emulator, case, pipeline).await;
    assert_eq!(
        summary["status"],
        json!("Succeeded"),
        "case {case:?}: the later result on the same job settles the execution, got {summary}"
    );
    let execution = summary["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let details = action_executions(&emulator, pipeline, &execution).await;
    let reported = action(&details, case, "Both");
    assert_eq!(
        reported["output"]["outputVariables"],
        json!({
            "refusedCode": "ValidationException",
            "refusedMessage": BOTH_REFUSED,
        }),
        "case {case:?}: the combined result is refused with that code and that sentence, and \
         nothing it carried was published, got {reported}"
    );
}

/// RULE (same rule, the artifact row): the job a function is handed carries the artifact-store
/// session its action's artifacts are reached with, and `GetJobDetails` inside the run reports
/// that same job — so the worker can read the input artifact it was handed.
#[tokio::test]
async fn a_job_worker_reads_its_input_artifact_with_the_session_the_job_carries() {
    let emulator = Emulator::new();
    let bucket = "job-plane-digest";
    let key = "bundle.zip";
    let case = "a function that reads the artifact it was handed";
    emulator.source_bucket(bucket, key).await;
    let worker_role = emulator
        .role("digest-worker", "lambda.amazonaws.com", &worker_grant())
        .await;
    let pipeline_role = emulator
        .role(
            "digest-pipeline",
            service_com_amazonaws_codepipeline_codepipeline_20150709::state::SERVICE_PRINCIPAL,
            &pipeline_grant(bucket),
        )
        .await;
    emulator.function("digest-fn", &worker_role).await;
    let pipeline = "job-plane-read";
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                &pipeline_role,
                bucket,
                key,
                vec![(
                    "Report",
                    invoke_action(
                        "Read",
                        "digest-fn",
                        &json!({"mode": "digest"}).to_string(),
                        None,
                        Some("Bundle"),
                    ),
                )],
            ),
        )
        .await;

    let summary = settled_execution(&emulator, case, pipeline).await;
    assert_eq!(
        summary["status"],
        json!("Succeeded"),
        "case {case:?}: the worker's reported job settles the execution, got {summary}"
    );
    let execution = summary["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let details = action_executions(&emulator, pipeline, &execution).await;
    let reported = action(&details, case, "Read");
    let variables = &reported["output"]["outputVariables"];
    assert_eq!(
        (
            variables["credentialsIssued"].clone(),
            variables["detailsJob"].clone(),
        ),
        (json!("yes"), json!("the event's own")),
        "case {case:?}: all three members of the session are served with the job, and the job \
         GetJobDetails reports is the one the event named, got {reported}"
    );
    assert_eq!(
        variables["artifactDigest"].as_str(),
        Some(::hex::encode(<::sha2::Sha256 as ::sha2::Digest>::digest(SOURCE_BYTES)).as_str()),
        "case {case:?}: the worker read the artifact the source action produced, got \
         {reported}"
    );
}

/// RULE (same rule, the client that polls nothing): the execution is carried to its terminal
/// status by the engine itself and by the worker's own report — a client that makes no
/// CodePipeline call at all between the create and its first read finds the execution already
/// settled on that ONE read, rather than needing to poll for it.
///
/// Nothing of this test drives the pipeline: the only wait it makes is on the LAMBDA
/// service's own record of the invocation having run, so every step between the create and
/// the read was materialised by this service's own clock — the job the clock handed over
/// included, which is why the action's work here is the one that needs the artifact-store
/// session the job carries.
#[tokio::test]
async fn one_read_after_the_function_has_run_finds_the_execution_already_settled() {
    let emulator = Emulator::new();
    let bucket = "job-plane-unpolled";
    let key = "bundle.zip";
    let case = "a client that polls nothing between the create and its first read";
    emulator.source_bucket(bucket, key).await;
    let worker_role = emulator
        .role("unpolled-worker", "lambda.amazonaws.com", &worker_grant())
        .await;
    let pipeline_role = emulator
        .role(
            "unpolled-pipeline",
            service_com_amazonaws_codepipeline_codepipeline_20150709::state::SERVICE_PRINCIPAL,
            &pipeline_grant(bucket),
        )
        .await;
    emulator.function("unpolled-fn", &worker_role).await;
    let pipeline = "job-plane-unpolled";
    emulator
        .cp_ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                &pipeline_role,
                bucket,
                key,
                vec![(
                    "Report",
                    invoke_action(
                        "Say",
                        "unpolled-fn",
                        &json!({"mode": "digest"}).to_string(),
                        None,
                        Some("Bundle"),
                    ),
                )],
            ),
        )
        .await;

    // The one wait, on the Lambda service's own store: the function was invoked and its run
    // has settled, so whatever it reported for its job has already reached this service.
    emulator.function_has_run(case, "unpolled-fn").await;

    let listed = emulator
        .cp_ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    let newest = listed["pipelineExecutionSummaries"]
        .as_array()
        .and_then(|summaries| summaries.first())
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        newest["status"],
        json!("Succeeded"),
        "case {case:?}: the first read after the function reported its job must already \
         report a terminal status, got {newest}"
    );
}
