// SPDX-License-Identifier: CC0-1.0

//! What a client reading `GetPipelineState` learns about an execution's actions, over the
//! wire each service speaks, with CodePipeline and Amazon S3 mounted on one engine and
//! request authentication ON — so every call this service makes for an action's work is
//! signed and judged the way the assembled emulator signs and judges it.
//!
//! Two rules, each asserted over a SET of inputs rather than one case:
//!
//! * an action whose job a worker settles with `PutJobFailureResult` is reported `Failed`
//!   carrying what that worker reported: `ActionExecution$errorDetails` is
//!   `ErrorDetails{code, message}` (`smithy_query query="shape" shape="ErrorDetails"`),
//!   whose `code` is the `FailureType` the worker chose and whose `message` is the
//!   `FailureDetails$message` it supplied, and the stage AFTER that action is never
//!   entered, so its actions report no `latestExecution` at all. Reported for EVERY
//!   modelled `FailureType`, so the diagnosis a client reads is the worker's own whatever
//!   class of failure it reported;
//! * a call this service makes into another emulated service for an action's work is
//!   addressed at the endpoint of the REGION it is signed for, so an `S3`/`Source` action
//!   reads the object its configuration names in every Region the emulator serves: the
//!   action reaches `Succeeded` with NO `errorDetails`, publishes the source variables of
//!   the object it read, and the execution carries on into the stage after it.
//!
//! The second rule is what makes the first one observable at all through a pipeline whose
//! source is an S3 object: a source action that cannot read its object fails the execution
//! before any later action runs.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// The `X-Amz-Target` prefix Amazon ECR's own OPERATIONS.md records.
const ECR_TARGET: &str = "AmazonEC2ContainerRegistry_V20150921";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern. IAM is not mounted here, so no
/// role lookup has an answer and the declarations are accepted (only a definitive "no such
/// role" refuses one).
///
/// `pub(crate)` with the harness below: the `artifact_store_key_in_the_signed_region` suite
/// drives the same signed, multi-Region emulator through it rather than growing a second
/// copy of it.
pub(crate) const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The Region a request that states none is served in: "If you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1)" (`CreateBucket`),
/// which is also the Region this service mints an unsigned request's ARNs in.
pub(crate) const DEFAULT_REGION: &str = "us-east-1";

/// The stage every pipeline here carries after the one under test, and the manual approval
/// in it: an approval does no work of its own, so the action before it is what settles its
/// stage — and the approval publishes `latestExecution.token` only once the execution has
/// ENTERED its stage, which is what tells a reader whether the stage was entered at all.
const GATE_STAGE: &str = "Gate";
/// See [`GATE_STAGE`].
const GATE_ACTION: &str = "Approve";

/// The custom action type the worker rows poll for. Its category is `Source` because the
/// first stage of a pipeline must hold a source action.
const WORKER_CATEGORY: &str = "Source";
/// See [`WORKER_CATEGORY`].
const WORKER_PROVIDER: &str = "MyWorker";

/// How long a wait for a condition the clock owes looks for it before giving up.
///
/// Each step of an execution becomes due `state::execution::ACTION_STEP` after the one
/// before it, so this is a generous ceiling at which a test reports what it last saw
/// rather than a schedule anything is timed against.
pub(crate) const WAIT: Duration = Duration::from_secs(60);

/// How often a wait looks again.
pub(crate) const LOOK: Duration = Duration::from_millis(50);

/// One emulator with request authentication ON: CodePipeline, Amazon S3, AWS KMS and Amazon
/// ECR on one engine, so a source action's read reaches the object store or the registry it
/// sources from and the data key its artifact is encrypted under reaches the key service the
/// way the assembled emulator does — and every request, this suite's own and the ones the
/// execution plane makes for an action, carries a signature the emulator VERIFIES.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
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
        // The key an artifact store declares is a key of the KMS service: the engine takes
        // the data key each artifact object is encrypted under from it, so without KMS
        // mounted there is no key for that encryption to come from.
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        // The registry an `ECR`/`Source` action sources its image from: the execution plane
        // reads that image out of Amazon ECR itself, so without it mounted there is no
        // registry for such an action to resolve a revision against.
        router.register_service(
            service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        Self { router }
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
        let (status, _, answered) = self
            .answered(signing_name, region, method, url, headers, body)
            .await;
        (status, answered)
    }

    /// The same dispatch, with the response HEADERS as well: what Amazon S3 reports about an
    /// object it answers no body for travels in them.
    async fn answered(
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
        let request = ::http::Request::from_parts(parts, bytes::Bytes::from(signed_body));
        let response = self.router.dispatch(request).await;
        let (parts, answered) = response.into_parts();
        (parts.status.as_u16(), parts.headers, answered.to_vec())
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
    pub(crate) async fn cp_ok(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self.cp(region, operation, body).await;
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One KMS operation in `region` that must succeed.
    ///
    /// KMS speaks `awsJson1_1` under the `TrentService` target prefix
    /// (`smithy_query query="service_info"` of the KMS model -> `service: TrentService`,
    /// `protocols: [awsJson1_1]`), at the endpoint of the Region it is signed for.
    pub(crate) async fn kms(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .send(
                "kms",
                region,
                "POST",
                &format!("https://kms.{region}.amazonaws.com/"),
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("TrentService.{operation}")),
                ],
                body.to_string().as_bytes(),
            )
            .await;
        let parsed: Value = serde_json::from_slice(&answered).unwrap_or(Value::Null);
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// One Amazon ECR operation in `region` that must succeed.
    ///
    /// Amazon ECR speaks `awsJson1_1` under the target prefix its own OPERATIONS.md records
    /// ([`ECR_TARGET`]), at the endpoint of the Region it is signed for.
    pub(crate) async fn ecr(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .send(
                "ecr",
                region,
                "POST",
                &format!("https://ecr.{region}.amazonaws.com/"),
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("{ECR_TARGET}.{operation}")),
                ],
                body.to_string().as_bytes(),
            )
            .await;
        let parsed: Value = serde_json::from_slice(&answered).unwrap_or(Value::Null);
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// What Amazon S3 reports ABOUT one object in `region`: the status of the `HEAD` and the
    /// headers it answered, which is where the server-side encryption an object carries is
    /// reported.
    pub(crate) async fn head_object(
        &self,
        region: &str,
        bucket: &str,
        key: &str,
    ) -> (u16, ::http::HeaderMap) {
        let (status, headers, _) = self
            .answered(
                "s3",
                region,
                "HEAD",
                &format!("https://s3.{region}.amazonaws.com/{bucket}/{key}"),
                &[],
                b"",
            )
            .await;
        (status, headers)
    }

    /// Read one object in `region`: the status, and the bytes it answered.
    pub(crate) async fn get_object(
        &self,
        region: &str,
        bucket: &str,
        key: &str,
    ) -> (u16, Vec<u8>) {
        self.send(
            "s3",
            region,
            "GET",
            &format!("https://s3.{region}.amazonaws.com/{bucket}/{key}"),
            &[],
            b"",
        )
        .await
    }

    /// Create a bucket in `region`, the Region it is then served at.
    pub(crate) async fn bucket(&self, region: &str, bucket: &str) {
        // "If you don't specify a Region, the bucket is created in the US East (N.
        // Virginia) Region (us-east-1)" (`CreateBucket`), and a request to another
        // Region's endpoint has to STATE that Region as its location constraint — so a
        // bucket of a row's own Region carries the configuration naming it.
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
    }

    /// Create a bucket in `region` and write `key` into it.
    pub(crate) async fn source_object(&self, region: &str, bucket: &str, key: &str, body: &[u8]) {
        self.bucket(region, bucket).await;
        let (status, answered) = self
            .send(
                "s3",
                region,
                "PUT",
                &format!("https://s3.{region}.amazonaws.com/{bucket}/{key}"),
                &[],
                body,
            )
            .await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{key} must be written in {region}, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }
}

/// The manual-approval stage every pipeline here carries after the stage under test.
fn gate_stage() -> Value {
    json!({
        "name": GATE_STAGE,
        "actions": [{
            "name": GATE_ACTION,
            "actionTypeId": {
                "category": "Approval",
                "owner": "AWS",
                "provider": "Manual",
                "version": "1",
            },
        }],
    })
}

/// What `GetPipelineState` reports for the stage `stage`.
async fn stage_state(emulator: &Emulator, region: &str, pipeline: &str, stage: &str) -> Value {
    let state = emulator
        .cp_ok(region, "GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|reported| reported["stageName"] == json!(stage))
        .cloned()
        .unwrap_or_else(|| panic!("no stage state for {stage} in {state}"))
}

/// What `GetPipelineState` reports for one action of `stage`.
async fn action_state(
    emulator: &Emulator,
    region: &str,
    pipeline: &str,
    stage: &str,
    action: &str,
) -> Value {
    let reported = stage_state(emulator, region, pipeline, stage).await;
    reported["actionStates"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|state| state["actionName"] == json!(action))
        .cloned()
        .unwrap_or_else(|| panic!("no action state for {stage}/{action} in {reported}"))
}

/// Wait until `action` of `stage` reports a status an action stops at, answering what
/// `GetPipelineState` then reports for it.
pub(crate) async fn settled_action(
    emulator: &Emulator,
    case: &str,
    region: &str,
    pipeline: &str,
    stage: &str,
    action: &str,
) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let reported = action_state(emulator, region, pipeline, stage, action).await;
        // ActionExecutionStatus (`smithy_query query="shape"
        // shape="ActionExecutionStatus"`): InProgress, Abandoned, Succeeded, Failed — of
        // which these are the ones an action stops at.
        let status = reported["latestExecution"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if matches!(status.as_str(), "Abandoned" | "Succeeded" | "Failed") {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {stage}/{action} never settled, last {reported}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Wait until the newest execution of `pipeline` reports a status an execution stops at,
/// answering `(its id, that status)`.
pub(crate) async fn settled_execution(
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
        // Succeeded, Superseded, Failed — of which these are the ones an execution stops
        // at.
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

/// The action-execution detail `ListActionExecutions` reports for `action`.
pub(crate) async fn action_execution(
    emulator: &Emulator,
    region: &str,
    pipeline: &str,
    action: &str,
) -> Value {
    let listed = emulator
        .cp_ok(region, "ListActionExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(action))
        .cloned()
        .unwrap_or_else(|| panic!("no action execution for {action} in {listed}"))
}

/// Register the custom action type the worker rows poll for: a poll is served only for an
/// action type this account registered.
async fn register_worker_type(emulator: &Emulator, region: &str) {
    emulator
        .cp_ok(
            region,
            "CreateCustomActionType",
            &json!({
                "category": WORKER_CATEGORY,
                "provider": WORKER_PROVIDER,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
}

/// The identity of that custom action type, as a declaration and a poll name it.
fn worker_action_type() -> Value {
    json!({
        "category": WORKER_CATEGORY,
        "owner": "Custom",
        "provider": WORKER_PROVIDER,
        "version": "1",
    })
}

/// Poll until a job of that action type is served and CLAIM it, answering its id.
async fn claimed_job(emulator: &Emulator, case: &str, region: &str) -> String {
    let deadline = Instant::now() + WAIT;
    let (job_id, nonce) = loop {
        let polled = emulator
            .cp_ok(
                region,
                "PollForJobs",
                &json!({"actionTypeId": worker_action_type(), "maxBatchSize": 10}),
            )
            .await;
        if let Some(job) = polled["jobs"].as_array().and_then(|jobs| jobs.first()) {
            break (
                job["id"]
                    .as_str()
                    .expect("a served job carries its id")
                    .to_string(),
                job["nonce"]
                    .as_str()
                    .expect("a served job carries the nonce that claims it")
                    .to_string(),
            );
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no job was served, last {polled}"
        );
        tokio::time::sleep(LOOK).await;
    };
    let acknowledged = emulator
        .cp_ok(
            region,
            "AcknowledgeJob",
            &json!({"jobId": job_id, "nonce": nonce}),
        )
        .await;
    assert_eq!(
        acknowledged["status"],
        json!("InProgress"),
        "case {case:?}: a claimed job is InProgress, got {acknowledged}"
    );
    job_id
}

/// RULE: an action whose job a worker settles with `PutJobFailureResult` is reported
/// `Failed` carrying what that worker reported — `errorDetails.code` is the `FailureType`
/// it chose and `errorDetails.message` is the message it supplied — and the stage AFTER
/// that action is never entered, so neither it nor its actions report a `latestExecution`.
///
/// The rows differ along what the rule generalises over: the modelled `FailureType` the
/// worker reports, and the shape of the message it reports with it (a plain sentence, a
/// JSON document, text outside ASCII, the shortest message the model admits and a long
/// one).
#[tokio::test]
async fn a_reported_failure_is_the_actions_diagnosis_and_withholds_the_next_stage() {
    // The modelled `FailureType` values, from this service's own model
    // (`smithy_query query="shape" shape="FailureType"` -> JobFailed, ConfigurationError,
    // PermissionError, RevisionOutOfSync, RevisionUnavailable, SystemUnavailable), each
    // reported with a message of a different shape. `FailureDetails$message` is modelled
    // `@length(min: 1, max: 5000)`, so the rows span that range from its floor upwards.
    let longest = "x".repeat(2_000);
    let rows: [(&str, &str, String); 6] = [
        (
            "the work itself failed",
            "JobFailed",
            "the build broke".to_string(),
        ),
        (
            "a worker reporting a document as its message",
            "ConfigurationError",
            json!({"note": "the action is misconfigured", "attempt": 2}).to_string(),
        ),
        (
            "a message outside ASCII",
            "PermissionError",
            "the worker was refused: accès refusé ✗".to_string(),
        ),
        (
            "the shortest message the model admits",
            "RevisionOutOfSync",
            "x".to_string(),
        ),
        (
            "a long message",
            "RevisionUnavailable",
            longest.clone(),
        ),
        (
            "a message carrying the sentence's own punctuation",
            "SystemUnavailable",
            "unavailable: 'eu-central-1' is wrong; expecting \"us-east-1\"".to_string(),
        ),
    ];

    for (index, (case, failure_type, message)) in rows.into_iter().enumerate() {
        // The Region the row is served in alternates, so the rule is asserted both in the
        // Region an unsigned request defaults to and in another one.
        let region = if index % 2 == 0 {
            DEFAULT_REGION
        } else {
            "us-west-2"
        };
        let pipeline = format!("worker-run-{index}");
        let emulator = Emulator::new();
        register_worker_type(&emulator, region).await;
        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &json!({"pipeline": {
                    "name": pipeline,
                    "roleArn": ROLE_ARN,
                    "artifactStore": {"type": "S3", "location": format!("{pipeline}-store")},
                    "stages": [
                        {
                            "name": "Work",
                            "actions": [{
                                "name": "Run",
                                "actionTypeId": worker_action_type(),
                                "runOrder": 1,
                                "configuration": {"ProjectName": pipeline},
                            }],
                        },
                        gate_stage(),
                    ],
                }}),
            )
            .await;

        let job_id = claimed_job(&emulator, case, region).await;
        emulator
            .cp_ok(
                region,
                "PutJobFailureResult",
                &json!({
                    "jobId": job_id,
                    "failureDetails": {"type": failure_type, "message": message},
                }),
            )
            .await;

        let (_, status) = settled_execution(&emulator, case, region, &pipeline).await;
        assert_eq!(
            status, "Failed",
            "case {case:?}: the execution takes the outcome the worker reported"
        );

        // The action carries the worker's own diagnosis: the class it reported and the
        // text it reported with it, both of them.
        let reported = action_state(&emulator, region, &pipeline, "Work", "Run").await;
        let latest = &reported["latestExecution"];
        assert_eq!(
            (
                latest["status"].clone(),
                latest["errorDetails"]["code"].clone(),
                latest["errorDetails"]["message"].clone(),
            ),
            (
                json!("Failed"),
                json!(failure_type),
                json!(message),
            ),
            "case {case:?}: the action reports the failure the worker reported, got \
             {reported}"
        );

        // And the history of that action execution carries the same two facts: the class
        // under `errorDetails.code`, and the worker's text as the summary the party that
        // PERFORMED the work published for the run.
        let detail = action_execution(&emulator, region, &pipeline, "Run").await;
        assert_eq!(
            (
                detail["status"].clone(),
                detail["output"]["executionResult"]["errorDetails"]["code"].clone(),
                detail["output"]["executionResult"]["externalExecutionSummary"].clone(),
            ),
            (
                json!("Failed"),
                json!(failure_type),
                json!(message),
            ),
            "case {case:?}: the action execution records the reported failure, got {detail}"
        );

        // The stage after the failed action was never entered: a client reading the state
        // sees no execution of it at all, so nothing downstream ran on a failure.
        let gate = stage_state(&emulator, region, &pipeline, GATE_STAGE).await;
        assert_eq!(
            (
                gate["latestExecution"].clone(),
                gate["actionStates"][0]["latestExecution"].clone(),
            ),
            (Value::Null, Value::Null),
            "case {case:?}: the stage after the failed action is withheld, got {gate}"
        );
    }
}

/// RULE: a call this service makes into another emulated service for an action's work is
/// addressed at the endpoint of the Region it is signed for, so an `S3`/`Source` action
/// reads the object its configuration names in every Region the emulator serves: the
/// action reaches `Succeeded` with NO `errorDetails`, publishes the source variables of
/// the object it read, and the execution carries on into the stage after it.
///
/// The rows differ along what the rule generalises over: the Region the pipeline, its
/// artifact store and its source object all live in — the Region an unsigned request
/// defaults to and two others — and the key the object is written under. Everything else
/// is held constant.
#[tokio::test]
async fn an_s3_source_action_reads_its_object_in_the_region_it_is_signed_for() {
    // (case, the Region everything lives in, the key the source object is written under)
    let rows: [(&str, &str, &str); 3] = [
        ("the Region an unsigned request defaults to", DEFAULT_REGION, "source/input.zip"),
        ("another Region of the same partition", "us-west-2", "feed/input.zip"),
        ("a Region on another continent", "eu-central-1", "nested/prefix/bundle.zip"),
    ];

    let emulator = Emulator::new();
    for (index, (case, region, key)) in rows.into_iter().enumerate() {
        let bucket = format!("feed-store-{index}");
        let pipeline = format!("s3-source-{index}");
        emulator
            .source_object(region, &bucket, key, b"the source bytes")
            .await;
        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &json!({"pipeline": {
                    "name": pipeline,
                    "roleArn": ROLE_ARN,
                    "artifactStore": {"type": "S3", "location": bucket},
                    "stages": [
                        {
                            "name": "Ingest",
                            "actions": [{
                                "name": "Fetch",
                                "actionTypeId": {
                                    "category": "Source",
                                    "owner": "AWS",
                                    "provider": "S3",
                                    "version": "1",
                                },
                                "configuration": {
                                    "S3Bucket": bucket,
                                    "S3ObjectKey": key,
                                    "PollForSourceChanges": "false",
                                },
                                "outputArtifacts": [{"name": "Feed"}],
                            }],
                        },
                        gate_stage(),
                    ],
                }}),
            )
            .await;

        // The source action READ its object: it reports the outcome of that read rather
        // than a refusal of this emulator's own call, so it carries no error details at
        // all.
        let reported =
            settled_action(&emulator, case, region, &pipeline, "Ingest", "Fetch").await;
        let latest = &reported["latestExecution"];
        assert_eq!(
            (
                latest["status"].clone(),
                latest["errorDetails"].clone(),
            ),
            (json!("Succeeded"), Value::Null),
            "case {case:?}: the source action reads its object in this Region, got \
             {reported}"
        );

        // What it read is what it published: the S3 source variables name the bucket and
        // the key the declaration pointed at, which only a run that answered the read can
        // report.
        let detail = action_execution(&emulator, region, &pipeline, "Fetch").await;
        assert_eq!(
            (
                detail["output"]["outputVariables"]["BucketName"].clone(),
                detail["output"]["outputVariables"]["ObjectKey"].clone(),
            ),
            (json!(bucket), json!(key)),
            "case {case:?}: the source action publishes what it read, got {detail}"
        );

        // And the execution carried on into the stage after the source: the approval there
        // publishes the token a caller answers it with, which only an ENTERED stage has.
        let deadline = Instant::now() + WAIT;
        loop {
            let gate = action_state(&emulator, region, &pipeline, GATE_STAGE, GATE_ACTION).await;
            if gate["latestExecution"]["token"].is_string() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stage after the source action was never entered, last \
                 {gate}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}
