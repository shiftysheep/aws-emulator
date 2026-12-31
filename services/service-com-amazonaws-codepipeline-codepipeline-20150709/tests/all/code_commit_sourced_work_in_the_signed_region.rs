// SPDX-License-Identifier: CC0-1.0

//! WHERE a pipeline whose source lives in a CodeCommit repository performs its work, with
//! request authentication ON so every call this service makes for an action is judged the
//! way the assembled emulator judges it.
//!
//! RULE: a call this service makes into another emulated service for an action's work is
//! addressed at the endpoint of the REGION it is signed for. A SigV4 credential scope
//! names the Region whose endpoint the request was built for, so a call signed for one
//! Region and addressed at another Region's endpoint presents a scope that endpoint does
//! not sign under and is refused for its authorization header rather than served — and a
//! bucket is served through the endpoint of the Region it was created in and through no
//! other one. An execution therefore does its work in every Region the emulator serves,
//! whichever provider its actions name, and not only in the Region its ARNs default to.
//!
//! The rows differ along what the rule generalises over: the Region the pipeline, its
//! artifact store, its repository and its delivery bucket all live in — the Region a
//! request that names none is served in, and two others — and, with it, the revision the
//! source action reads (how many files it holds and which paths, including one under a
//! folder). The sibling suite `execution_work_reaches_the_signed_region` pins the same
//! rule for the `S3` source and `Lambda` invoke providers; what these rows add is the
//! provider whose work is a read of a REPOSITORY, so the rule is pinned for every service
//! this crate reads an action's revision out of rather than for the one a report cited.
//!
//! Each row asserts the whole observable chain, every link of which is a call made at the
//! row's Region: the source action resolves the branch tip, the artifact store holds the
//! object the record names, the deploy delivers every file of the revision with its own
//! bytes, and the execution reaches `Succeeded`. That the Region is load-bearing rather
//! than incidental is pinned from the other side too: the bucket the row delivered into is
//! answered `PermanentRedirect` at the DEFAULT Region's endpoint, naming the row's Region,
//! so the delivery cannot have been made anywhere else.

use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// The `X-Amz-Target` prefix CodeCommit's OPERATIONS.md records.
const COMMIT_TARGET: &str = "CodeCommit_20150413";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern. IAM is not mounted here, so no role
/// lookup has an answer and the declaration is accepted (only a definitive "no such role"
/// refuses one).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The Region a request that states none is served in: "If you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1)" (`CreateBucket`),
/// which is also the Region this service mints an unsigned request's ARNs in.
const DEFAULT_REGION: &str = "us-east-1";

/// The artifact the source action produces and the deploy action consumes.
const ARTIFACT: &str = "SourceArtifact";

/// The branch each row's revision lives on.
const BRANCH: &str = "main";

/// The name of the source action, and of the deploy action behind it.
const SOURCE_ACTION: &str = "Src";
/// See [`SOURCE_ACTION`].
const DEPLOY_ACTION: &str = "Dep";

/// How long a wait for a condition the clock owes looks for it before giving up.
///
/// Each step of an execution becomes due `state::execution::ACTION_STEP` after the one
/// before it, so this is a generous ceiling at which a row reports what it last saw rather
/// than a span anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The answer Amazon S3 gives a request for a bucket that reached ANOTHER Region's
/// endpoint: HTTP 301 `PermanentRedirect`, whose `x-amz-bucket-region` field names the
/// Region the bucket resides in.
const REDIRECT_STATUS: u16 = 301;
/// See [`REDIRECT_STATUS`].
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// One emulator with request authentication ON: CodePipeline, CodeCommit and Amazon S3 on
/// one engine, so an execution reaches the repository and the artifact store the way the
/// assembled emulator does — and every request, this suite's own and the ones the execution
/// plane makes for an action, carries a signature the emulator VERIFIES.
struct Emulator {
    router: MultiServiceRouter,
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
        router.register_service(
            service_com_amazonaws_codecommit_codecommit_20150413::EmulatedService::new(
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
    /// The signature is the one the emulator's own verifier computes, produced by the shared
    /// in-process signer rather than by a recipe of this suite's own, with the key pair
    /// turning authentication on published.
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

    /// One awsJson1_1 operation of the service `signing_name` at `region`'s endpoint, as its
    /// status and parsed body.
    async fn json_call(
        &self,
        signing_name: &str,
        target: &str,
        region: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let (status, _, answered) = self
            .send(
                signing_name,
                region,
                "POST",
                &format!("https://{signing_name}.{region}.amazonaws.com/"),
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("{target}.{operation}")),
                ],
                body.to_string().as_bytes(),
            )
            .await;
        let parsed = if answered.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&answered).unwrap_or_else(|error| {
                panic!(
                    "{operation} in {region}: the body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&answered)
                )
            })
        };
        (status, parsed)
    }

    /// One CodePipeline operation at `region`'s endpoint that must succeed.
    async fn cp_ok(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .json_call("codepipeline", PIPELINE_TARGET, region, operation, body)
            .await;
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One CodeCommit operation at `region`'s endpoint that must succeed.
    async fn cc_ok(&self, region: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .json_call("codecommit", COMMIT_TARGET, region, operation, body)
            .await;
        assert_eq!(
            status, 200,
            "{operation} in {region}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One path-style Amazon S3 request at `region`'s endpoint, signed for `region`.
    async fn s3(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> (u16, ::http::HeaderMap, Vec<u8>) {
        self.send(
            "s3",
            region,
            method,
            &format!("https://s3.{region}.amazonaws.com{path}"),
            &[],
            body,
        )
        .await
    }

    /// Create the bucket `name` in `region`.
    async fn bucket(&self, region: &str, name: &str) {
        // "If you don't specify a Region, the bucket is created in the US East (N. Virginia)
        // Region (us-east-1)" (`CreateBucket`), and a create at another Region's endpoint
        // has to STATE that Region as its location constraint.
        let configuration = match region == DEFAULT_REGION {
            true => String::new(),
            false => format!(
                "<CreateBucketConfiguration><LocationConstraint>{region}\
                 </LocationConstraint></CreateBucketConfiguration>"
            ),
        };
        let (status, _, answered) = self
            .s3(region, "PUT", &format!("/{name}"), configuration.as_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "the bucket {name:?} must be created in {region}, got HTTP {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Create the repository `name` in `region` holding `files` on [`BRANCH`], and answer the
    /// id of the commit that branch's tip ends up at.
    async fn repository(&self, region: &str, name: &str, files: &[(&str, &[u8])]) -> String {
        self.cc_ok(region, "CreateRepository", &json!({"repositoryName": name}))
            .await;
        let mut tip: Option<String> = None;
        for (path, content) in files {
            let mut body = json!({
                "repositoryName": name,
                "branchName": BRANCH,
                "filePath": path,
                // `fileContent` is a blob, which awsJson1_1 carries base64-encoded.
                "fileContent": base64::engine::general_purpose::STANDARD.encode(content),
                "commitMessage": format!("add {path}"),
            });
            if let Some(parent) = &tip {
                body["parentCommitId"] = json!(parent);
            }
            let answered = self.cc_ok(region, "PutFile", &body).await;
            tip = Some(
                answered["commitId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("PutFile in {region} reports the commit it made, got {answered}")
                    })
                    .to_string(),
            );
        }
        tip.unwrap_or_else(|| panic!("a row seeds {name:?} in {region} with at least one file"))
    }
}

/// The pipeline one row creates: a `CodeCommit` source stage producing [`ARTIFACT`] from the
/// repository's branch tip, and a deploy stage extracting that artifact into `delivery`, so
/// every file of the revision is delivered as its own object.
fn declaration(pipeline: &str, repository: &str, artifacts: &str, delivery: &str) -> Value {
    json!({
        "pipeline": {
            "name": pipeline,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": artifacts},
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": SOURCE_ACTION,
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "CodeCommit",
                            "version": "1",
                        },
                        "configuration": {
                            "RepositoryName": repository,
                            "BranchName": BRANCH,
                        },
                        "outputArtifacts": [{"name": ARTIFACT}],
                    }],
                },
                {
                    "name": "Deploy",
                    "actions": [{
                        "name": DEPLOY_ACTION,
                        "actionTypeId": {
                            "category": "Deploy",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {"BucketName": delivery, "Extract": "true"},
                        "inputArtifacts": [{"name": ARTIFACT}],
                    }],
                },
            ],
        }
    })
}

/// The newest summary `ListPipelineExecutions` reports for `pipeline`, waited for until its
/// status is one an execution stops at.
async fn settled(emulator: &Emulator, case: &str, region: &str, pipeline: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok(
                region,
                "ListPipelineExecutions",
                &json!({"pipelineName": pipeline}),
            )
            .await;
        let newest = listed["pipelineExecutionSummaries"]
            .as_array()
            .and_then(|summaries| summaries.first())
            .cloned()
            .unwrap_or(Value::Null);
        // `PipelineExecutionStatus` (`smithy_query query="shape"
        // shape="PipelineExecutionStatus"`): Cancelled, InProgress, Stopped, Stopping,
        // Succeeded, Superseded, Failed — of which these are the ones an execution stops at.
        if matches!(
            newest["status"].as_str().unwrap_or_default(),
            "Cancelled" | "Stopped" | "Succeeded" | "Superseded" | "Failed"
        ) {
            return newest;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no execution of {pipeline} ever settled, last {newest}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The action-execution detail `ListActionExecutions` reports for `action` of `pipeline`.
async fn action_execution(emulator: &Emulator, region: &str, pipeline: &str, action: &str) -> Value {
    let page = emulator
        .cp_ok(
            region,
            "ListActionExecutions",
            &json!({"pipelineName": pipeline}),
        )
        .await;
    page["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(action))
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: an execution performs its actions' work at the endpoint of the Region the calls it
/// makes are signed for — so a pipeline sourcing a CodeCommit repository runs to the end in
/// every Region: the source action resolves the branch tip and writes its artifact into the
/// store, and the deploy action delivers every file of that revision, all of it at the
/// Region's own endpoint.
#[tokio::test]
async fn a_code_commit_sourced_pipeline_does_its_work_in_every_signed_region() {
    /// One row: the case, the Region everything lives in, and the files the revision holds.
    type Row = (
        &'static str,
        &'static str,
        Vec<(&'static str, &'static [u8])>,
    );

    let rows: Vec<Row> = vec![
        (
            "the Region a request naming none is served in",
            DEFAULT_REGION,
            vec![("etl.py", b"print(\"etl\")\n" as &[u8])],
        ),
        (
            "another Region, a revision of three files",
            "us-west-2",
            vec![
                ("etl.py", b"print(\"etl\")\n" as &[u8]),
                ("README.md", b"# the pipeline's source\n" as &[u8]),
                ("jobs/load.py", b"load()\n" as &[u8]),
            ],
        ),
        (
            "a Region in another partition zone's continent",
            "eu-central-1",
            vec![
                ("app.txt", b"the application\n" as &[u8]),
                ("app.txt.sha", b"0123456789\n" as &[u8]),
            ],
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, region, files)) in rows.into_iter().enumerate() {
        let pipeline = format!("sourced-in-region-{index}");
        let repository = format!("{pipeline}-repo");
        let artifacts = format!("{pipeline}-artifacts");
        let delivery = format!("{pipeline}-delivery");
        for bucket in [&artifacts, &delivery] {
            emulator.bucket(region, bucket).await;
        }
        let tip = emulator.repository(region, &repository, &files).await;

        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &declaration(&pipeline, &repository, &artifacts, &delivery),
            )
            .await;

        // The run the creation started did its work: every call it made — the repository
        // read, the artifact-store write and the delivery — reached this Region's endpoint
        // signed for this Region.
        let reported = settled(&emulator, case, region, &pipeline).await;
        assert_eq!(
            reported["status"],
            json!("Succeeded"),
            "case {case:?}: the execution in {region} must do its work, got {reported}"
        );
        assert_eq!(
            reported["sourceRevisions"][0]["revisionId"],
            json!(tip),
            "case {case:?}: the revision the execution ran is the branch tip {tip}, got \
             {reported}"
        );

        // The source action resolved the branch tip in THIS Region and reports the artifact
        // it produced into the pipeline's store.
        let source = action_execution(&emulator, region, &pipeline, SOURCE_ACTION).await;
        assert_eq!(
            (
                source["status"].clone(),
                source["output"]["executionResult"]["externalExecutionId"].clone(),
            ),
            (json!("Succeeded"), json!(tip)),
            "case {case:?}: the source action reads its repository in {region}, got {source}"
        );
        let location = &source["output"]["outputArtifacts"][0]["s3location"];
        assert_eq!(
            location["bucket"],
            json!(artifacts),
            "case {case:?}: the artifact is produced into the pipeline's store, got {source}"
        );
        let key = location["key"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the produced artifact names a key, got {source}")
            })
            .to_string();

        // And the object is THERE, in the store the record names, read at this Region's own
        // endpoint: the write was made where the call was signed for.
        let (status, _, _) = emulator
            .s3(region, "HEAD", &format!("/{artifacts}/{key}"), b"")
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the artifact store in {region} holds the reported key {key:?}, got \
             HTTP {status}"
        );

        // The bytes moved the whole way: the deploy extracted the artifact, so every file of
        // the revision is delivered as its own object with its own content.
        let deploy = action_execution(&emulator, region, &pipeline, DEPLOY_ACTION).await;
        assert_eq!(
            deploy["status"],
            json!("Succeeded"),
            "case {case:?}: the deploy action in {region} delivered the artifact, got {deploy}"
        );
        for (path, content) in &files {
            let (status, _, delivered) = emulator
                .s3(region, "GET", &format!("/{delivery}/{path}"), b"")
                .await;
            assert_eq!(
                (status, delivered.as_slice()),
                (200, *content),
                "case {case:?}: the file {path} of the revision must be delivered in {region}, \
                 got HTTP {status} with {} byte(s)",
                delivered.len()
            );
        }

        // The Region is load-bearing, not incidental: the bucket this row delivered into is
        // served through ITS Region's endpoint and no other, so the same read addressed at
        // the default Region's endpoint is answered the permanent redirect naming the Region
        // the bucket resides in. A row whose Region IS the default one has no other endpoint
        // to make that read at.
        if region != DEFAULT_REGION {
            let path = format!("/{delivery}/{}", files[0].0);
            let (status, headers, _) = emulator.s3(DEFAULT_REGION, "GET", &path, b"").await;
            assert_eq!(
                (
                    status,
                    headers
                        .get(BUCKET_REGION_HEADER)
                        .and_then(|value| value.to_str().ok()),
                ),
                (REDIRECT_STATUS, Some(region)),
                "case {case:?}: {delivery} is served only at {region}'s endpoint, so a read at \
                 {DEFAULT_REGION}'s is redirected to {region}, got HTTP {status}"
            );
        }
    }
}
