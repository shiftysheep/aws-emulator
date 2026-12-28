// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint the work of a pipeline execution is performed at — with request
//! authentication ON, so every call this service makes for an action is judged the way the
//! assembled emulator judges it.
//!
//! RULE: a call this service makes into another emulated service for an action's work is
//! addressed at the endpoint of the REGION it is signed for. A SigV4 credential scope names
//! the Region whose endpoint the request was built for, so a call signed for one Region and
//! addressed at another Region's endpoint presents a scope that endpoint does not sign under
//! and is refused for its authorization header rather than served (Amazon S3 answers
//! `AuthorizationHeaderMalformed` for exactly that, and serves a bucket only at the endpoint
//! of the Region it was created in). An execution therefore performs its actions' work in
//! every Region the emulator serves, not only in the one its ARNs default to.
//!
//! The rows differ along what the rule generalises over: the Region the pipeline, its
//! artifact store, its source object and its function all live in — the default Region and two
//! others. Everything else about the pipeline is held constant, so what a row changes is the
//! Region alone.
//!
//! What each row then asserts is the whole observable chain the work carries, which is
//! unreachable while the source action cannot read its object: an execution of a pipeline
//! whose second stage holds two `Invoke`/`Lambda` actions at one run order reaches the
//! TERMINAL status its reported jobs give it (`Failed`, one job having reported a failure),
//! the failing action reports `errorDetails` carrying the worker's own note, the succeeding
//! action carries the `outputVariables` its worker reported, and a success reported for the
//! already-terminated job is refused `InvalidJobStateException`.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::ComAmazonawsCodepipelineCodepipeline20150709State;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern, for the pipeline and for the
/// function. IAM is not mounted here, so no role lookup has an answer and the declarations
/// are accepted (only a definitive "no such role" refuses one).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The module and attribute the deployment package below carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The Region a request that states none is served in: "If you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1)" (`CreateBucket`), which
/// is also the Region this service mints an unsigned request's ARNs in.
const DEFAULT_REGION: &str = "us-east-1";

/// The object the source action reads, under a prefix, as a client lays a feed out.
const SOURCE_KEY: &str = "feed/input.zip";

/// The artifact the source action produces and both invoke actions read.
const ARTIFACT: &str = "Feed";

/// The prefix the failing action's `UserParameters` carry, which is what tells the one
/// function which of the two jobs it was handed.
const FAIL_PREFIX: &str = "fail:";

/// How long a wait for a condition the clock owes looks for it before giving up.
///
/// Each step of an execution becomes due `state::execution::ACTION_STEP` after the one
/// before it and a dispatched invocation is delivered on the Lambda service's own queueing
/// delay, so this is a generous ceiling at which a test reports what it last saw rather than
/// a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The handler both invoke actions of a row run: it reads the job out of
/// `event["CodePipeline.job"]` the way AWS documents, and reports that job either failed or
/// succeeded according to its own action's `UserParameters` — carrying the bucket its input
/// artifact lives in, which is what a worker can only name if the artifact really reached it.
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

/// One emulator with request authentication ON: CodePipeline, Amazon S3 and Lambda on one
/// engine, so the execution plane reaches the function and the artifact store the way the
/// assembled emulator does — and every request, this suite's own and the ones the execution
/// plane makes for an action, carries a signature the emulator VERIFIES.
struct Emulator {
    router: MultiServiceRouter,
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

    /// One CodePipeline operation in `region`, as its status and parsed body.
    async fn cp(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let (status, answered) = self
            .send(
                "codepipeline",
                region,
                "POST",
                &format!("https://codepipeline.{region}.amazonaws.com/"),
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
    async fn cp_ok(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self.cp(region, operation, body).await;
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// Create a bucket in `region` and write the source object into it.
    async fn source_bucket(&self, region: &str, bucket: &str) {
        // "If you don't specify a Region, the bucket is created in the US East (N. Virginia)
        // Region (us-east-1)" (`CreateBucket`), and a request to another Region's endpoint
        // has to STATE that Region as its location constraint — so a bucket of a row's own
        // Region carries the configuration naming it.
        let configuration = if region == DEFAULT_REGION {
            String::new()
        } else {
            format!(
                "<CreateBucketConfiguration><LocationConstraint>{region}\
                 </LocationConstraint></CreateBucketConfiguration>"
            )
        };
        let (status, answered) = self
            .send(
                "s3",
                region,
                "PUT",
                &format!("https://s3.{region}.amazonaws.com/{bucket}"),
                &[],
                configuration.as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "the bucket {bucket:?} must be created in {region}, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
        let (status, answered) = self
            .send(
                "s3",
                region,
                "PUT",
                &format!("https://s3.{region}.amazonaws.com/{bucket}/{SOURCE_KEY}"),
                &[],
                &package("the feed bytes"),
            )
            .await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{SOURCE_KEY} must be written in {region}, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Create the `python3.12` function `name` in `region` and wait for it to reach `Active`
    /// — the state an invocation needs.
    async fn function(&self, region: &str, name: &str) {
        let created = json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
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
                region,
                "POST",
                &format!("https://lambda.{region}.amazonaws.com/2015-03-31/functions"),
                &[("content-type", "application/json")],
                created.to_string().as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            201,
            "CreateFunction {name:?} in {region} must succeed, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
        let url = format!(
            "https://lambda.{region}.amazonaws.com/2015-03-31/functions/{name}/configuration"
        );
        let deadline = Instant::now() + WAIT;
        loop {
            let (status, answered) = self.send("lambda", region, "GET", &url, &[], b"").await;
            assert_eq!(
                status,
                200,
                "GetFunctionConfiguration {name:?} in {region} must succeed, got {}",
                String::from_utf8_lossy(&answered)
            );
            let configuration: Value = serde_json::from_slice(&answered).unwrap_or(Value::Null);
            if configuration["State"] == json!("Active") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the function {name:?} in {region} never became Active, last {configuration}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// Whether `value` is shaped like the UUID a job is identified by: five hyphen-separated
/// groups of 8-4-4-4-12 lower-case hexadecimal digits, which is the form
/// `JobId`'s modelled pattern (`smithy_query query="shape" shape="JobId"` ->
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

/// The pipeline the rows create: an S3 source stage producing [`ARTIFACT`] from
/// `bucket`/[`SOURCE_KEY`], and a second stage holding the two invoke actions of ONE run
/// order — the succeeding one and the failing one — both reading that artifact.
fn declaration(name: &str, bucket: &str, function: &str, pass: &str, fail: &str) -> Value {
    let invoke = |action: &str, parameters: &str| {
        json!({
            "name": action,
            "actionTypeId": {
                "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
            },
            "runOrder": 1,
            "configuration": {"FunctionName": function, "UserParameters": parameters},
            "inputArtifacts": [{"name": ARTIFACT}],
        })
    };
    json!({
        "pipeline": {
            "name": name,
            "roleArn": ROLE_ARN,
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
                {
                    "name": "Work",
                    "actions": [invoke("Echo", pass), invoke("Trip", fail)],
                },
            ],
        }
    })
}

/// The newest summary `ListPipelineExecutions` reports for `pipeline`, waited for until its
/// status is one an execution stops at — the status, and the execution it belongs to.
async fn settled_execution(
    emulator: &Emulator,
    case: &str,
    region: &str,
    pipeline: &str,
) -> (String, String) {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok(region, "ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let newest = listed["pipelineExecutionSummaries"]
            .as_array()
            .and_then(|summaries| summaries.first())
            .cloned()
            .unwrap_or_default();
        let status = newest["status"].as_str().unwrap_or_default().to_string();
        // PipelineExecutionStatus (`smithy_query query="shape"
        // shape="PipelineExecutionStatus"`): Cancelled, InProgress, Stopped, Stopping,
        // Succeeded, Superseded, Failed — of which these are the ones an execution stops at.
        if matches!(
            status.as_str(),
            "Cancelled" | "Stopped" | "Succeeded" | "Superseded" | "Failed"
        ) {
            let execution = newest["pipelineExecutionId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            return (execution, status);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no execution of {pipeline:?} ever finished, last {newest}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The `actionStates` entry `GetPipelineState` reports for `action`.
async fn action_state(emulator: &Emulator, region: &str, pipeline: &str, action: &str) -> Value {
    let state = emulator
        .cp_ok(region, "GetPipelineState", &json!({"name": pipeline}))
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
    region: &str,
    pipeline: &str,
    execution: &str,
    action: &str,
) -> Value {
    let listed = emulator
        .cp_ok(
            region,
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

/// RULE: an execution performs its actions' work at the endpoint of the Region the calls it
/// makes are signed for, so a pipeline runs to the end in every Region — its source action
/// reads its object, its two sibling invoke actions are each dispatched and settled from the
/// result reported for their own job, and the execution reaches the terminal status those
/// results give it.
#[tokio::test]
async fn an_execution_performs_its_work_in_the_region_it_is_signed_for() {
    // The Region a row's pipeline, artifact store, source object and function all live in:
    // the Region an unsigned request defaults to, and two others — one of which is the
    // Region the recorded client used.
    let regions = ["us-east-1", "us-west-2", "eu-central-1"];

    let emulator = Emulator::new();
    for (index, region) in regions.into_iter().enumerate() {
        let case = format!("a pipeline in {region}");
        let bucket = format!("feed-store-{index}");
        let function = format!("launcher-{index}");
        let pipeline = format!("two-invokes-{index}");
        let pass = format!("pass-{index}");
        let note = format!("the note of run {index}");
        let fail = format!("{FAIL_PREFIX}{note}");

        emulator.source_bucket(region, &bucket).await;
        emulator.function(region, &function).await;
        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &declaration(&pipeline, &bucket, &function, &pass, &fail),
            )
            .await;

        // The execution the creation started reaches a terminal status: one of its two jobs
        // reported a failure, so that status is `Failed`.
        let (execution, status) = settled_execution(&emulator, &case, region, &pipeline).await;
        assert_eq!(
            status, "Failed",
            "case {case:?}: the execution settles with the outcomes its jobs reported"
        );

        // The source action ran: it could not have produced the artifact both invoke actions
        // read otherwise, and its own state says so rather than reporting a read it could
        // not make.
        let source = action_state(&emulator, region, &pipeline, "Source").await;
        assert_eq!(
            source["latestExecution"]["status"],
            json!("Succeeded"),
            "case {case:?}: the source action reads its object in this Region, got {source}"
        );

        // The failing action carries what its worker reported: the class of the failure and
        // the worker's own note, which names the job and the bucket it read its input from.
        let tripped = action_state(&emulator, region, &pipeline, "Trip").await;
        let details = tripped["latestExecution"]["errorDetails"].clone();
        assert_eq!(
            (
                tripped["latestExecution"]["status"].clone(),
                details["code"].clone(),
            ),
            (json!("Failed"), json!("JobFailed")),
            "case {case:?}: the reported failure reaches the action, got {tripped}"
        );
        let reported: Value = details["message"]
            .as_str()
            .and_then(|message| serde_json::from_str(message).ok())
            .unwrap_or_default();
        assert_eq!(
            (reported["note"].clone(), reported["bucket"].clone()),
            (json!(note), json!(bucket)),
            "case {case:?}: the action's errorDetails carry the worker's own note, got \
             {details}"
        );

        // The succeeding sibling carries the variables ITS worker reported, for the same
        // artifact.
        let echoed = action_execution(&emulator, region, &pipeline, &execution, "Echo").await;
        assert_eq!(
            (
                echoed["status"].clone(),
                echoed["output"]["outputVariables"].clone(),
            ),
            (
                json!("Succeeded"),
                json!({"echo": pass, "bucket": bucket}),
            ),
            "case {case:?}: the succeeding action's output is what its worker reported, got \
             {echoed}"
        );

        // And the job that failed has TERMINATED: a success reported for it afterwards is
        // refused as the state error, naming the job the request named.
        let job_id = reported["job"].as_str().unwrap_or_default().to_string();
        assert!(
            uuid_shaped(&job_id),
            "case {case:?}: the job the worker reported for is identified by a UUID, got \
             {job_id:?}"
        );
        let (status, refused) = emulator
            .cp(region, "PutJobSuccessResult", &json!({"jobId": job_id}))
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
            "case {case:?}: a success for the terminated job is refused, got {status} with \
             {refused}"
        );

        // The refusal moved nothing: the job this service holds for that execution is the
        // one the worker reported for, and it is settled.
        let held: Vec<String> = {
            let state = emulator
                .engine
                .state::<ComAmazonawsCodepipelineCodepipeline20150709State>();
            let store = state.lock();
            store
                .jobs
                .values()
                .flatten()
                .filter(|job| job.pipeline_execution_id == execution)
                .map(|job| job.job_id.clone())
                .collect()
        };
        assert!(
            held.contains(&job_id),
            "case {case:?}: the job the worker reported for is one this service dispatched, \
             held {held:?}"
        );
    }
}
