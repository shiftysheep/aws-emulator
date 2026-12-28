// SPDX-License-Identifier: CC0-1.0

//! The artifact location an execution's RECORDS report is backed by the object the artifact
//! store holds — in whatever Region the execution ran — read over the wire the services speak
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`, and Amazon
//! S3's own REST wire), with every request's signature VERIFIED.
//!
//! The rule under test: the `s3location` an `ActionExecutionDetail` reports for a produced
//! artifact names the object that artifact's bytes were actually written to — the pipeline's
//! `artifactStore` bucket and the key the store wrote it under — so a client that reads the
//! record and fetches that key gets the artifact rather than a 404, and the location is
//! reported the same way whatever Region the pipeline runs in. The emulator's own
//! `ActionExecutionOutput` is only as true as the object behind it: this suite therefore
//! reads BOTH the produced artifact and the object the deploy delivered back out of Amazon S3
//! at the Region's own endpoint, rather than trusting the record.
//!
//! The rows differ along what the rule generalises over: the Region the pipeline, its artifact
//! store, its source object and its delivery bucket all live in — the Region this emulator
//! answers a request that names none in, and one other — so a reported location cannot be
//! backed in one Region only.
//!
//! Signatures are ON, as the assembled emulator serves them, and each request is signed by the
//! tree's own in-process signer (`service_common::in_process_sigv4`) rather than by a recipe
//! of this suite's. WHICH endpoint the execution performs its work at is the rule of
//! `execution_work_reaches_the_signed_region.rs`; what this suite adds is the object behind
//! the reported location.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern; IAM is not mounted here, so the
/// declaration's role check has no definitive answer and the declaration is accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The Region a request that states none is served in: "If you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1)" (`CreateBucket`), which
/// is also the Region this service mints an unsigned request's ARNs in.
const DEFAULT_REGION: &str = "us-east-1";

/// The object each row's source action reads.
const SOURCE_KEY: &str = "input/bundle.zip";

/// The artifact that action produces, which is also the action's own name.
const ARTIFACT: &str = "Bundle";

/// The object each row's deploy action delivers.
const DELIVERED_KEY: &str = "delivered.zip";

/// The bytes the source object carries.
const SOURCE_BYTES: &[u8] = b"the recorded bytes";

/// How long a row looks for the condition the clock owes before giving up: a GENEROUS ceiling,
/// not a span anything sleeps for.
const WAIT: Duration = Duration::from_secs(30);

/// How often that wait re-reads the execution it polls.
const POLL: Duration = Duration::from_millis(50);

/// The Regions the table spans.
const REGIONS: &[&str] = &[DEFAULT_REGION, "ap-southeast-2"];

/// CodePipeline and Amazon S3 over ONE shared engine, with every request's signature verified.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // ON, which is what publishes the key pair this process signs and verifies with.
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// Dispatch one SIGNED request, answering its status, headers and body.
    ///
    /// The signature is the one the emulator's own verifier computes, made by the shared
    /// in-process signer with the key pair turning authentication on published; the secret
    /// reaches the request's `Authorization` and nothing else.
    async fn send(
        &self,
        signing_name: &str,
        region: &str,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, ::http::HeaderMap, Vec<u8>) {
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
        let response = self
            .router
            .dispatch(::http::Request::from_parts(
                parts,
                bytes::Bytes::from(signed_body),
            ))
            .await;
        let (parts, answered) = response.into_parts();
        (parts.status.as_u16(), parts.headers, answered.to_vec())
    }

    /// One operation of this service in `region` that must succeed.
    async fn cp_ok(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, _, answered) = self
            .send(
                "codepipeline",
                region,
                "POST",
                &format!("https://codepipeline.{region}.amazonaws.com/"),
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("{TARGET_PREFIX}.{operation}")),
                ],
                body.to_string().as_bytes(),
            )
            .await;
        let parsed: Value = match answered.is_empty() {
            true => Value::Null,
            false => serde_json::from_slice(&answered).unwrap_or_else(|error| {
                panic!(
                    "{operation} in {region}: the body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&answered)
                )
            }),
        };
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// One path-style Amazon S3 request at `region`'s endpoint.
    async fn s3(
        &self,
        region: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, ::http::HeaderMap) {
        let (status, answered, _) = self
            .send(
                "s3",
                region,
                method,
                &format!("https://s3.{region}.amazonaws.com{path}"),
                headers,
                body,
            )
            .await;
        (status, answered)
    }

    /// Create a versioned bucket in `region` — what a CodePipeline source bucket is.
    async fn bucket(&self, region: &str, name: &str) {
        // A create at another Region's endpoint has to STATE that Region as its location
        // constraint; one at the default Region's endpoint states none.
        let configuration = match region {
            DEFAULT_REGION => String::new(),
            region => format!(
                "<CreateBucketConfiguration><LocationConstraint>{region}</LocationConstraint>\
                 </CreateBucketConfiguration>"
            ),
        };
        let (status, _) = self
            .s3(
                region,
                "PUT",
                &format!("/{name}"),
                &[("content-type", "application/xml")],
                configuration.as_bytes(),
            )
            .await;
        assert_eq!(
            status, 200,
            "the bucket {name:?} must be created in {region}, got HTTP {status}"
        );
        let (status, _) = self
            .s3(
                region,
                "PUT",
                &format!("/{name}?versioning"),
                &[("content-type", "application/xml")],
                b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>",
            )
            .await;
        assert_eq!(
            status, 200,
            "versioning must be enabled on {name:?} in {region}, got HTTP {status}"
        );
    }
}

/// The pipeline declaration one row drives: a source stage reading one object and a deploy
/// stage delivering the artifact it produced.
fn declaration(pipeline: &str, source: &str, artifacts: &str, delivery: &str) -> Value {
    json!({
        "pipeline": {
            "name": pipeline,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": artifacts},
            "stages": [
                {
                    "name": "Fetch",
                    "actions": [{
                        "name": ARTIFACT,
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "S3Bucket": source,
                            "S3ObjectKey": SOURCE_KEY,
                            "PollForSourceChanges": "false",
                        },
                        "outputArtifacts": [{"name": ARTIFACT}],
                    }],
                },
                {
                    "name": "Ship",
                    "actions": [{
                        "name": "Dep",
                        "actionTypeId": {
                            "category": "Deploy",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "BucketName": delivery,
                            "ObjectKey": DELIVERED_KEY,
                            "Extract": "false",
                        },
                        "inputArtifacts": [{"name": ARTIFACT}],
                    }],
                },
            ],
        }
    })
}

/// The id of the execution the pipeline's own creation started.
async fn creation_run(emulator: &Emulator, region: &str, pipeline: &str) -> String {
    let listed = emulator
        .cp_ok(region, "ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|summary| summary["trigger"]["triggerType"] == json!("CreatePipeline"))
        .and_then(|summary| summary["pipelineExecutionId"].as_str())
        .unwrap_or_else(|| panic!("case {region:?}: creating {pipeline} ran it once, got {listed}"))
        .to_string()
}

/// Poll one execution until it reaches a terminal `PipelineExecutionStatus`, answering what
/// `GetPipelineExecution` last reported for it.
async fn settled(emulator: &Emulator, region: &str, pipeline: &str, execution: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let last = emulator
            .cp_ok(
                region,
                "GetPipelineExecution",
                &json!({"pipelineName": pipeline, "pipelineExecutionId": execution}),
            )
            .await["pipelineExecution"]
            .clone();
        let status = last["status"].as_str().unwrap_or_default();
        if matches!(
            status,
            "Succeeded" | "Failed" | "Stopped" | "Superseded" | "Cancelled"
        ) {
            return last;
        }
        assert!(
            Instant::now() < deadline,
            "case {region:?}: execution {execution} never settled; last was {last}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: the artifact location an action-execution record reports names the object the
/// artifact store holds, whatever Region the execution ran in.
#[tokio::test]
async fn a_reported_artifact_location_names_the_object_the_store_holds() {
    let emulator = Emulator::new();
    for region in REGIONS {
        let region = *region;
        let pipeline = format!("backed-artifact-{region}");
        let source = format!("{pipeline}-source");
        let artifacts = format!("{pipeline}-artifacts");
        let delivery = format!("{pipeline}-delivery");
        for name in [&source, &artifacts, &delivery] {
            emulator.bucket(region, name).await;
        }
        let (status, headers) = emulator
            .s3(
                region,
                "PUT",
                &format!("/{source}/{SOURCE_KEY}"),
                &[],
                SOURCE_BYTES,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {region:?}: the source object must be written, got HTTP {status}"
        );
        let version = headers
            .get("x-amz-version-id")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_else(|| {
                panic!("case {region:?}: a versioned bucket reports the version it wrote")
            })
            .to_string();

        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &declaration(&pipeline, &source, &artifacts, &delivery),
            )
            .await;
        let execution = creation_run(&emulator, region, &pipeline).await;
        let reported = settled(&emulator, region, &pipeline, &execution).await;
        assert_eq!(
            reported["status"],
            json!("Succeeded"),
            "case {region:?}: the run must do its work, got {reported}"
        );

        // What the source action's own record says it produced: the version of the object it
        // read, and the location of the artifact it wrote.
        let page = emulator
            .cp_ok(
                region,
                "ListActionExecutions",
                &json!({
                    "pipelineName": pipeline,
                    "filter": {"pipelineExecutionId": execution},
                }),
            )
            .await;
        let detail = page["actionExecutionDetails"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| detail["actionName"] == json!(ARTIFACT))
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {region:?}: the run of the source action is reported, got {page}")
            });
        assert_eq!(
            (
                detail["status"].clone(),
                detail["output"]["executionResult"]["externalExecutionId"].clone(),
            ),
            (json!("Succeeded"), json!(version)),
            "case {region:?}: the source action reports the object version it delivered, got \
             {detail}"
        );
        let location = &detail["output"]["outputArtifacts"][0]["s3location"];
        assert_eq!(
            location["bucket"],
            json!(artifacts),
            "case {region:?}: the artifact is reported in the pipeline's store, got {detail}"
        );
        let key = location["key"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {region:?}: the produced artifact names a key, got {detail}")
            })
            .to_string();

        // ... and the object is THERE: the key a client reads out of the record is the key the
        // artifact store holds the artifact under, and the deploy that consumed it delivered
        // its own object too.
        let (status, _) = emulator
            .s3(region, "HEAD", &format!("/{artifacts}/{key}"), &[], b"")
            .await;
        assert_eq!(
            status, 200,
            "case {region:?}: the artifact store holds the reported key {key:?}, got HTTP \
             {status}"
        );
        let (status, _) = emulator
            .s3(
                region,
                "HEAD",
                &format!("/{delivery}/{DELIVERED_KEY}"),
                &[],
                b"",
            )
            .await;
        assert_eq!(
            status, 200,
            "case {region:?}: the deploy delivered {DELIVERED_KEY:?}, got HTTP {status}"
        );
    }
}
