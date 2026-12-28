// SPDX-License-Identifier: CC0-1.0

//! An image PUSH to Amazon ECR starts the CodePipeline pipeline an EventBridge rule
//! targets, and the execution it starts sources that image.
//!
//! The rule under test: **a push to an Amazon ECR repository publishes an `ECR Image
//! Action` event onto the account's default event bus (source `aws.ecr`, with the
//! repository, the action type, the image's digest and its tag in the event's `detail`); a
//! rule whose `EventPattern` matches it delivers the event to its targets, and a
//! CodePipeline target is delivered to by starting one execution of that pipeline under the
//! role the target names — so a rule whose filter does not match the push starts nothing,
//! and a target role that does not allow `codepipeline:StartPipelineExecution` starts
//! nothing while a correctly permissioned sibling rule still does. The execution that runs
//! then resolves the image its Amazon ECR source action names and records that image's
//! DIGEST as the action's source revision.**
//!
//! Five crates have to agree for that to hold (Amazon ECR publishes, EventBridge routes and
//! delivers, IAM holds the target role, CodePipeline runs the execution and Amazon S3 holds
//! its artifacts), so this suite lives here: a crate-local test can only ever see one side
//! of it.
//!
//! The rows differ along what the rule generalises over: which tag the push carries against
//! the tag the rule filters on, how many pushes are made (one image per push, each with its
//! own digest), whether the repository the push names is the one the pattern names, and
//! whether the target's role carries the grant the invocation needs — including the topology
//! in which TWO rules target the SAME pipeline and only one of the two roles carries it, so
//! the grant has to be decided per TARGET rather than per pipeline.
//!
//! Every "nothing was started" half is paired with a delivery that WAS observed on the same
//! wiring — a sibling rule's pipeline, a later push of the named repository, or the same
//! repository once a rule references it — so an absence is attributable to the
//! configuration under test rather than to a delivery path that carries nothing at all.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on a sized thread. Nothing here sleeps for an execution to finish: it
//! POLLS the reporting operations, exactly as a client does.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// CodePipeline's `X-Amz-Target` prefix, from that service's own model.
const CODEPIPELINE_TARGET_PREFIX: &str = "CodePipeline_20150709";

/// Amazon ECR's `X-Amz-Target` prefix, from that service's own model.
const ECR_TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";

/// EventBridge's `X-Amz-Target` prefix, from that service's own model.
const EVENTS_TARGET_PREFIX: &str = "AWSEvents";

/// The `PipelineExecutionStatus` values an execution never leaves.
const TERMINAL: [&str; 5] = [
    "Succeeded",
    "Failed",
    "Stopped",
    "Superseded",
    "Cancelled",
];

/// How long a wait for one execution's next state may take before the suite calls it
/// stalled. A generous ceiling, not an expectation.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(20);

/// How often a wait re-reads the reporting operation it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long a "nothing was started" assertion watches the pipeline. Longer than several of
/// the execution engine's per-step spans and of the delivery path, so an execution that was
/// going to be started would have been.
const NOTHING_STARTED_WINDOW: Duration = Duration::from_millis(1_500);

/// The trust policy a pipeline role carries.
const PIPELINE_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
"Principal":{"Service":"codepipeline.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The trust policy the role an EventBridge target names carries: EventBridge invokes the
/// target AS that role, so the role has to let that service assume it.
const EVENTS_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
"Principal":{"Service":"events.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The emulator this suite drives: the whole router over one engine, and the runtime its
/// requests are blocked on.
struct Emulator {
    router: MultiServiceRouter,
    runtime: tokio::runtime::Runtime,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
        let mut router = build_router(engine);
        router.set_request_authentication(false);
        Self {
            router,
            // A MULTI-thread runtime: a push delivers its event through in-process calls
            // into other services of this same router, and an action's work runs there
            // too.
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("a multi-thread runtime"),
        }
    }

    /// Drive one request and answer its status and body.
    fn send(
        &self,
        signing_name: &str,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, Vec<u8>) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            );
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.runtime.block_on(self.router.dispatch(request));
        let status = response.status().as_u16();
        (status, response.into_body().to_vec())
    }

    /// One awsJson1_1 operation of `signing_name`, under `prefix`.
    fn json_rpc(&self, signing_name: &str, prefix: &str, operation: &str, body: &Value) -> (u16, Value) {
        let (status, payload) = self.send(
            signing_name,
            "POST",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", &format!("{prefix}.{operation}")),
            ],
            serde_json::to_vec(body).expect("the request body serializes"),
        );
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or_else(|_| {
                json!({ "unparsed": String::from_utf8_lossy(&payload).into_owned() })
            })
        };
        (status, parsed)
    }

    /// One CodePipeline operation that has to succeed.
    fn cp_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answer) =
            self.json_rpc("codepipeline", CODEPIPELINE_TARGET_PREFIX, operation, body);
        assert_eq!(
            status, 200,
            "case {case:?}: codepipeline {operation} must answer 200, got {status} with {answer}"
        );
        answer
    }

    /// One Amazon ECR operation that has to succeed.
    fn ecr_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answer) = self.json_rpc("ecr", ECR_TARGET_PREFIX, operation, body);
        assert_eq!(
            status, 200,
            "case {case:?}: ecr {operation} must answer 200, got {status} with {answer}"
        );
        answer
    }

    /// One EventBridge operation that has to succeed.
    fn events_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answer) = self.json_rpc("events", EVENTS_TARGET_PREFIX, operation, body);
        assert_eq!(
            status, 200,
            "case {case:?}: events {operation} must answer 200, got {status} with {answer}"
        );
        answer
    }

    /// One IAM action (awsQuery, API version 2010-05-08).
    fn iam(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, payload) = self.send(
            "iam",
            "POST",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        );
        (status, String::from_utf8_lossy(&payload).into_owned())
    }

    /// Create a role carrying `trust`, and answer its ARN.
    fn role(&self, name: &str, trust: &str) -> String {
        let (status, body) = self.iam(
            "CreateRole",
            &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
        );
        assert_eq!(
            status, 200,
            "CreateRole {name}: expected 200, got {status} with body {body}"
        );
        element(&body, "Arn")
    }

    /// Attach an inline policy to `role` that allows `action` on `resource`.
    fn allow(&self, role: &str, action: &str, resource: &str) {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Allow", "Action": action, "Resource": resource}],
        })
        .to_string();
        let (status, body) = self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "allow-start"),
                ("PolicyDocument", &document),
            ],
        );
        assert_eq!(
            status, 200,
            "PutRolePolicy {role}: expected 200, got {status} with body {body}"
        );
    }

    /// Create a bucket for a pipeline's artifact store and its deliveries.
    fn bucket(&self, name: &str) {
        let (status, payload) = self.send("s3", "PUT", &format!("/{name}"), &[], Vec::new());
        assert_eq!(
            status,
            200,
            "CreateBucket {name}: expected 200, got {status} with {:?}",
            String::from_utf8_lossy(&payload)
        );
    }

    /// The bytes of one object, or `None` where S3 holds no such object.
    fn object(&self, bucket: &str, key: &str) -> Option<Vec<u8>> {
        let (status, body) = self.send("s3", "GET", &format!("/{bucket}/{key}"), &[], Vec::new());
        (status == 200).then_some(body)
    }

    /// Push one image manifest under `tag`, and answer the digest the registry stored it
    /// under.
    fn push(&self, case: &str, repository: &str, manifest: &str, tag: &str) -> String {
        let pushed = self.ecr_ok(
            case,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": manifest,
                "imageTag": tag,
            }),
        );
        pushed["image"]["imageId"]["imageDigest"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the push must report a digest, got {pushed}"))
            .to_string()
    }

    /// The ids of every execution of `pipeline`, as `ListPipelineExecutions` reports them.
    fn execution_ids(&self, case: &str, pipeline: &str) -> BTreeSet<String> {
        let answer = self.cp_ok(
            case,
            "ListPipelineExecutions",
            &json!({ "pipelineName": pipeline }),
        );
        answer["pipelineExecutionSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|summary| summary["pipelineExecutionId"].as_str().map(str::to_string))
            .collect()
    }

    /// One execution's summary, as `ListPipelineExecutions` reports it — which is where
    /// `sourceRevisions` lives (`PipelineExecution` itself carries `artifactRevisions`).
    fn execution_summary(&self, case: &str, pipeline: &str, id: &str) -> Value {
        let answer = self.cp_ok(
            case,
            "ListPipelineExecutions",
            &json!({ "pipelineName": pipeline }),
        );
        answer["pipelineExecutionSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|summary| summary["pipelineExecutionId"].as_str() == Some(id))
            .unwrap_or_else(|| panic!("case {case:?}: no summary for the execution {id}"))
    }

    /// One execution as `GetPipelineExecution` reports it.
    fn execution(&self, case: &str, pipeline: &str, id: &str) -> Value {
        let answer = self.cp_ok(
            case,
            "GetPipelineExecution",
            &json!({ "pipelineName": pipeline, "pipelineExecutionId": id }),
        );
        answer["pipelineExecution"].clone()
    }

    /// Wait until every execution of `pipeline` has reached a terminal status.
    fn drained(&self, case: &str, pipeline: &str) {
        settle(case, "every execution settled", || {
            let answer = self.cp_ok(
                case,
                "ListPipelineExecutions",
                &json!({ "pipelineName": pipeline }),
            );
            let pending: Vec<Value> = answer["pipelineExecutionSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|summary| !TERMINAL.contains(&summary["status"].as_str().unwrap_or_default()))
                .collect();
            if pending.is_empty() {
                Ok(())
            } else {
                Err(format!("{pending:?}"))
            }
        });
    }

    /// Wait until an execution of `pipeline` appears outside `baseline`, and answer its id.
    fn started_execution(&self, case: &str, pipeline: &str, baseline: &BTreeSet<String>) -> String {
        settle(case, "a new pipeline execution", || {
            let ids = self.execution_ids(case, pipeline);
            match ids.difference(baseline).next() {
                Some(id) => Ok(id.clone()),
                None => Err(format!("only the baseline executions {ids:?}")),
            }
        })
    }

    /// Create a pipeline whose Source action sources `repository` at `tag` and whose Deploy
    /// action delivers the image detail it produced to `bucket`.
    fn pipeline(&self, case: &str, name: &str, role: &str, bucket: &str, repository: &str, tag: &str) {
        let declaration = json!({
            "name": name,
            "roleArn": role,
            "artifactStore": { "type": "S3", "location": bucket },
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": "Image",
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "ECR",
                            "version": "1",
                        },
                        "configuration": { "RepositoryName": repository, "ImageTag": tag },
                        "outputArtifacts": [{ "name": "ImageArt" }],
                        "runOrder": 1,
                    }],
                },
                {
                    "name": "Deploy",
                    "actions": [{
                        "name": "Detail",
                        "actionTypeId": {
                            "category": "Deploy",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "BucketName": bucket,
                            "ObjectKey": format!("delivered/{name}.zip"),
                            "Extract": "false",
                        },
                        "inputArtifacts": [{ "name": "ImageArt" }],
                        "runOrder": 1,
                    }],
                },
            ],
        });
        self.cp_ok(case, "CreatePipeline", &json!({ "pipeline": declaration }));
    }

    /// Create a pipeline whose Amazon ECR source action sources `repository` at `tag` and
    /// whose second stage is a MANUAL APPROVAL: the shape a client puts in front of a
    /// release, and the one that leaves every execution it starts parked on the approval
    /// instead of running on to a terminal status.
    fn approval_gated_pipeline(
        &self,
        case: &str,
        name: &str,
        role: &str,
        bucket: &str,
        repository: &str,
        tag: &str,
    ) {
        let declaration = json!({
            "name": name,
            "roleArn": role,
            "artifactStore": { "type": "S3", "location": bucket },
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": "Image",
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "ECR",
                            "version": "1",
                        },
                        "configuration": { "RepositoryName": repository, "ImageTag": tag },
                        "outputArtifacts": [{ "name": "ImageArt" }],
                        "runOrder": 1,
                    }],
                },
                {
                    "name": "Approve",
                    "actions": [{
                        "name": "Release",
                        "actionTypeId": {
                            "category": "Approval",
                            "owner": "AWS",
                            "provider": "Manual",
                            "version": "1",
                        },
                        "runOrder": 1,
                    }],
                },
            ],
        });
        self.cp_ok(case, "CreatePipeline", &json!({ "pipeline": declaration }));
    }

    /// Put a rule matching a push of `tag` to `repository` on the default bus, with
    /// `pipeline_arn` as its target under `role_arn`, and answer the rule's own ARN.
    fn rule_for_push(
        &self,
        case: &str,
        rule: &str,
        repository: &str,
        tag: &str,
        pipeline_arn: &str,
        role_arn: &str,
    ) -> String {
        self.pipeline_rule(case, rule, repository, Some(tag), pipeline_arn, role_arn)
    }

    /// Put a rule matching a push to `repository`, whatever tag it carries, on the default
    /// bus, with `pipeline_arn` as its target under `role_arn`.
    ///
    /// The REPOSITORY is the only thing this pattern filters on, which is the dimension the
    /// suites below vary: a rule names the repository whose pushes it reacts to, and a push
    /// to any other repository is not an event it matches.
    fn rule_for_repository(
        &self,
        case: &str,
        rule: &str,
        repository: &str,
        pipeline_arn: &str,
        role_arn: &str,
    ) -> String {
        self.pipeline_rule(case, rule, repository, None, pipeline_arn, role_arn)
    }

    /// The one place a rule of this suite and its pipeline target are wired: a rule matching
    /// a push to `repository` — of `tag`, where the row filters on one — with `pipeline_arn`
    /// as its target under `role_arn`.
    ///
    /// Answers the `RuleArn` the service minted for the rule, which is the ARN an execution
    /// this rule starts names as the detail of its trigger.
    fn pipeline_rule(
        &self,
        case: &str,
        rule: &str,
        repository: &str,
        tag: Option<&str>,
        pipeline_arn: &str,
        role_arn: &str,
    ) -> String {
        let mut detail = json!({
            "action-type": ["PUSH"],
            "result": ["SUCCESS"],
            "repository-name": [repository],
        });
        if let Some(tag) = tag {
            detail["image-tag"] = json!([tag]);
        }
        let pattern = json!({
            "source": ["aws.ecr"],
            "detail-type": ["ECR Image Action"],
            "detail": detail,
        })
        .to_string();
        let put = self.events_ok(
            case,
            "PutRule",
            &json!({ "Name": rule, "EventPattern": pattern }),
        );
        let arn = put["RuleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: PutRule must answer a RuleArn, got {put}"))
            .to_string();
        let targeted = self.events_ok(
            case,
            "PutTargets",
            &json!({
                "Rule": rule,
                "Targets": [{ "Id": "to-pipeline", "Arn": pipeline_arn, "RoleArn": role_arn }],
            }),
        );
        assert_eq!(
            targeted["FailedEntryCount"].as_i64(),
            Some(0),
            "case {case:?}: the pipeline target must be accepted, got {targeted}"
        );
        arn
    }
}

/// Watch `pipeline` for the whole absence window and fail the moment an execution appears
/// beyond `baseline`.
///
/// A POLL loop rather than one wait: the reporting operation is re-read throughout the
/// window, so an execution that is started at any point in it is reported against the
/// configuration under test instead of only being noticed if it survives to the end.
fn nothing_started(
    emulator: &Emulator,
    case: &str,
    pipeline: &str,
    baseline: &BTreeSet<String>,
    what: &str,
) {
    let deadline = Instant::now() + NOTHING_STARTED_WINDOW;
    // Read at least once, whatever the window is, so no configuration passes this check
    // without the reporting operation having been asked at all.
    loop {
        let ids = emulator.execution_ids(case, pipeline);
        assert_eq!(
            &ids, baseline,
            "case {case:?}: {what} must start no execution of {pipeline}, got {ids:?} against \
             the baseline {baseline:?}"
        );
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Poll `read` until it answers `Ok`, or fail naming the case and the last state observed.
fn settle<T>(case: &str, what: &str, mut read: impl FnMut() -> Result<T, String>) -> T {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        match read() {
            Ok(value) => return value,
            Err(observed) => {
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: {what} was not reached within {SETTLE_TIMEOUT:?}; last \
                     observed {observed}"
                );
                std::thread::sleep(POLL_INTERVAL);
            }
        }
    }
}

/// The ARN a pipeline of `name` carries, which is what a rule's target names it by.
fn pipeline_arn(name: &str) -> String {
    format!("arn:aws:codepipeline:{REGION}:{ACCOUNT}:{name}")
}

/// The digest a registry addresses a manifest by: `sha256:<hex>` over the manifest bytes,
/// computed here independently of the services under test.
fn manifest_digest(manifest: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("sha256:{}", hex::encode(Sha256::digest(manifest.as_bytes())))
}

/// A manifest whose bytes — and so whose digest — are the row's own.
fn manifest_of(marker: &str) -> String {
    json!({"schemaVersion": 2, "layers": [{"size": 1}], "marker": marker}).to_string()
}

/// The source revision the execution recorded for its `Image` action, as the execution's
/// SUMMARY reports it (`PipelineExecutionSummary$sourceRevisions` is "a list of the source
/// artifact revisions that initiated a pipeline execution").
fn source_revision(summary: &Value) -> Option<String> {
    summary["sourceRevisions"]
        .as_array()?
        .iter()
        .find(|revision| revision["actionName"].as_str() == Some("Image"))?["revisionId"]
        .as_str()
        .map(str::to_string)
}

/// The revision the execution reports for the artifact its source action produced
/// (`PipelineExecution$artifactRevisions`).
fn artifact_revision(execution: &Value) -> Option<String> {
    execution["artifactRevisions"]
        .as_array()?
        .iter()
        .find(|revision| revision["name"].as_str() == Some("ImageArt"))?["revisionId"]
        .as_str()
        .map(str::to_string)
}

/// A push whose tag the rule's `image-tag` filter names starts ONE execution of the
/// targeted pipeline, and that execution sources the pushed image: its Source action's
/// source revision is the digest the push stored, and the detail it produced is delivered
/// by the stage after it. A push whose tag the filter does not name starts nothing.
#[test]
fn a_matched_push_starts_the_pipeline_and_records_the_pushed_image_digest() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "a matched push";
        let repository = "orders";
        let tag = "release";
        let bucket = "ecr-trigger-artifacts";
        let pipeline = "ecr-trigger";

        emulator.bucket(bucket);
        emulator.ecr_ok(
            case,
            "CreateRepository",
            &json!({ "repositoryName": repository }),
        );
        let pipeline_role = emulator.role("ecr-pipeline-role", PIPELINE_TRUST);
        emulator.pipeline(case, pipeline, &pipeline_role, bucket, repository, tag);
        // `CreatePipeline` starts an execution of its own, which runs before any image is
        // pushed: it is part of the baseline, whatever it ended as.
        emulator.drained(case, pipeline);

        let target_role = emulator.role("ecr-events-role", EVENTS_TRUST);
        emulator.allow(
            "ecr-events-role",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(pipeline),
        );
        emulator.rule_for_push(
            case,
            "ecr-push-rule",
            repository,
            tag,
            &pipeline_arn(pipeline),
            &target_role,
        );

        // (case, the tag the push carries, whether the rule's filter matches it)
        let rows: [(&str, &str, bool); 4] = [
            ("the first push of the matched tag", tag, true),
            ("a tag the rule does not name", "canary", false),
            ("a second push of the matched tag, with other bytes", tag, true),
            ("a tag that merely starts like the matched one", "release-2", false),
        ];

        let mut baseline = emulator.execution_ids(case, pipeline);
        for (index, (row, pushed_tag, matched)) in rows.into_iter().enumerate() {
            let digest = emulator.push(
                row,
                repository,
                &manifest_of(&format!("{row}-{index}")),
                pushed_tag,
            );
            assert_eq!(
                digest,
                manifest_digest(&manifest_of(&format!("{row}-{index}"))),
                "case {row:?}: the registry must store the manifest under the digest of its \
                 own bytes, got {digest}"
            );

            if !matched {
                // Nothing the rule does not match starts an execution: the set of
                // executions is WATCHED for the absence window and stays the baseline
                // throughout it.
                nothing_started(
                    &emulator,
                    row,
                    pipeline,
                    &baseline,
                    "a push the rule's filter does not match",
                );
                continue;
            }

            let started = emulator.started_execution(row, pipeline, &baseline);
            // The revision is the execution's from the START: an execution is started FOR
            // a revision of its source, so it reports that revision as soon as it exists —
            // before the stage that produces the artifact from it has run.
            let at_start = emulator.execution(row, pipeline, &started);
            assert_eq!(
                artifact_revision(&at_start).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the execution must report the revision it was started for \
                 ({digest}) as soon as it exists, got {at_start}"
            );
            emulator.drained(row, pipeline);
            let execution = emulator.execution(row, pipeline, &started);
            assert_eq!(
                execution["status"].as_str(),
                Some("Succeeded"),
                "case {row:?}: the execution the push started must run every stage, got \
                 {execution}"
            );
            assert_eq!(
                artifact_revision(&execution).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the artifact the source action produced must carry the digest \
                 the push stored ({digest}), got {execution}"
            );
            let summary = emulator.execution_summary(row, pipeline, &started);
            assert_eq!(
                source_revision(&summary).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the Source action's source revision must be the digest the \
                 push stored ({digest}), got {summary}"
            );
            assert!(
                emulator
                    .object(bucket, &format!("delivered/{pipeline}.zip"))
                    .is_some_and(|object| object.starts_with(b"PK")),
                "case {row:?}: the stage after the source must have delivered the archive \
                 the source action produced"
            );
            baseline = emulator.execution_ids(row, pipeline);
        }
    });
}

/// A target role that does NOT allow `codepipeline:StartPipelineExecution` starts no
/// execution, while a correctly permissioned sibling rule matching the same push does —
/// which is what makes the two configurations distinguishable.
#[test]
fn a_target_role_without_the_start_permission_starts_nothing() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "a target role without the grant";
        let repository = "payments";
        let tag = "live";
        let bucket = "ecr-permission-artifacts";

        emulator.bucket(bucket);
        emulator.ecr_ok(
            case,
            "CreateRepository",
            &json!({ "repositoryName": repository }),
        );
        let pipeline_role = emulator.role("ecr-permission-pipeline-role", PIPELINE_TRUST);

        // Two pipelines, so each rule's delivery is observable on its own: the one whose
        // target role carries the grant, and the one whose role does not.
        let permissioned = "ecr-permissioned";
        let withheld = "ecr-withheld";
        for pipeline in [permissioned, withheld] {
            emulator.pipeline(case, pipeline, &pipeline_role, bucket, repository, tag);
            emulator.drained(case, pipeline);
        }

        let granting = emulator.role("ecr-events-granting", EVENTS_TRUST);
        emulator.allow(
            "ecr-events-granting",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(permissioned),
        );
        // The same trust, so EventBridge may assume it — and no policy allowing the call
        // the invocation makes.
        let withholding = emulator.role("ecr-events-withholding", EVENTS_TRUST);

        emulator.rule_for_push(
            case,
            "ecr-permissioned-rule",
            repository,
            tag,
            &pipeline_arn(permissioned),
            &granting,
        );
        emulator.rule_for_push(
            case,
            "ecr-withheld-rule",
            repository,
            tag,
            &pipeline_arn(withheld),
            &withholding,
        );

        let permissioned_baseline = emulator.execution_ids(case, permissioned);
        let withheld_baseline = emulator.execution_ids(case, withheld);
        emulator.push(case, repository, &manifest_of("permission-control"), tag);

        // The positive control: the correctly permissioned rule started an execution.
        let started = emulator.started_execution(case, permissioned, &permissioned_baseline);
        assert!(
            !started.is_empty(),
            "case {case:?}: the correctly permissioned rule must start an execution"
        );
        // And the rule whose role withholds the call started nothing, throughout a window
        // in which it would have.
        nothing_started(
            &emulator,
            case,
            withheld,
            &withheld_baseline,
            "a target role that allows no codepipeline:StartPipelineExecution",
        );
    });
}

/// TWO rules whose targets are the SAME pipeline, each scoped to its own repository: the one
/// whose target role allows `codepipeline:StartPipelineExecution` on that pipeline starts an
/// execution of it, and the one whose role allows only another service's action starts none —
/// so what decides a delivery is the ROLE THE INVOKING TARGET names, not whether the pipeline
/// it addresses has been started through some other rule.
///
/// The dimension this adds to [`a_target_role_without_the_start_permission_starts_nothing`],
/// which gives each rule a pipeline of its own: here one pipeline stands behind both roles, so
/// a decision taken per pipeline — or cached from the rule that was granted — would start the
/// withheld rule's push as well. The rows differ along which of the two repositories the push
/// names, and every withheld push is followed by a push through the granted rule whose
/// delivery IS observed, so an absence is attributable to the role rather than to a path that
/// carries nothing at all.
#[test]
fn one_pipeline_behind_two_rules_is_started_only_through_the_granted_role() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "two rules on one pipeline";
        let granted_repository = "shared-good";
        let withheld_repository = "shared-bad";
        let tag = "live";
        let bucket = "ecr-shared-artifacts";
        let pipeline = "ecr-shared";

        emulator.bucket(bucket);
        for repository in [granted_repository, withheld_repository] {
            emulator.ecr_ok(
                case,
                "CreateRepository",
                &json!({ "repositoryName": repository }),
            );
        }
        let pipeline_role = emulator.role("ecr-shared-pipeline-role", PIPELINE_TRUST);
        // ONE pipeline, sourcing the repository the granted rule reacts to: both rules below
        // address it, so its executions are where both halves of the differential show.
        emulator.pipeline(
            case,
            pipeline,
            &pipeline_role,
            bucket,
            granted_repository,
            tag,
        );
        emulator.drained(case, pipeline);

        let granting = emulator.role("ecr-shared-granting", EVENTS_TRUST);
        emulator.allow(
            "ecr-shared-granting",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(pipeline),
        );
        // The same trust, so EventBridge may assume this role too — and a grant of another
        // service's action instead of the one the invocation performs.
        let withholding = emulator.role("ecr-shared-withholding", EVENTS_TRUST);
        emulator.allow("ecr-shared-withholding", "sqs:GetQueueAttributes", "*");

        emulator.rule_for_push(
            case,
            "ecr-shared-granted-rule",
            granted_repository,
            tag,
            &pipeline_arn(pipeline),
            &granting,
        );
        emulator.rule_for_push(
            case,
            "ecr-shared-withheld-rule",
            withheld_repository,
            tag,
            &pipeline_arn(pipeline),
            &withholding,
        );

        // (case, the repository the push names, whether the rule matching it may start the
        // pipeline)
        let rows: [(&str, &str, bool); 4] = [
            ("the granted rule's repository", granted_repository, true),
            ("the withheld rule's repository", withheld_repository, false),
            (
                "the withheld rule's repository, pushed again",
                withheld_repository,
                false,
            ),
            (
                "the granted rule's repository, pushed again",
                granted_repository,
                true,
            ),
        ];

        let before_the_table = emulator.execution_ids(case, pipeline);
        let mut baseline = before_the_table.clone();
        let mut granted_pushes = 0usize;
        for (index, (row, repository, starts)) in rows.into_iter().enumerate() {
            let manifest = manifest_of(&format!("{row}-{index}"));
            let digest = emulator.push(row, repository, &manifest, tag);
            assert_eq!(
                digest,
                manifest_digest(&manifest),
                "case {row:?}: the registry must store the manifest under the digest of its \
                 own bytes, got {digest}"
            );

            if !starts {
                nothing_started(
                    &emulator,
                    row,
                    pipeline,
                    &baseline,
                    "a push whose rule's target role allows no \
                     codepipeline:StartPipelineExecution",
                );
                continue;
            }

            let started = emulator.started_execution(row, pipeline, &baseline);
            granted_pushes += 1;
            let execution = emulator.execution(row, pipeline, &started);
            assert_eq!(
                artifact_revision(&execution).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the execution the granted rule started must report the digest \
                 the push stored ({digest}), got {execution}"
            );
            emulator.drained(row, pipeline);
            baseline = emulator.execution_ids(row, pipeline);
        }

        // Exactly the pushes delivered through the granted role started executions. Every
        // withheld push was made before the closing granted one, whose delivery was observed
        // to arrive, so an execution any of them had started would be in this set.
        let ids = emulator.execution_ids(case, pipeline);
        let started: BTreeSet<String> = ids.difference(&before_the_table).cloned().collect();
        assert_eq!(
            started.len(),
            granted_pushes,
            "case {case:?}: expected {granted_pushes} execution(s) of {pipeline}, one per push \
             delivered through the granted role, got {started:?}"
        );
    });
}

/// A rule names the REPOSITORY whose pushes it reacts to: a push to that repository starts
/// one execution of the targeted pipeline, and a push to any other repository — one no rule
/// references — starts nothing, however much its name resembles the one the rule names.
///
/// The rows differ along the repository the push names and how it relates to the one the
/// pattern names: the named one itself, an unrelated name, a name that extends it, a name it
/// extends, and the same name inside a namespace path. The closing row pushes the named
/// repository again, so every unmatched push of the table is followed by a delivery that was
/// observed to arrive: an execution any of them had started would be in the final set.
#[test]
fn only_a_push_to_the_repository_the_rule_names_starts_its_pipeline() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "a rule scoped to one repository";
        let named = "scoped-orders";
        let tag = "latest";
        let bucket = "ecr-scope-artifacts";
        let pipeline = "ecr-scope";

        // (case, the repository the push names, whether the rule's pattern names it)
        let rows: [(&str, &str, bool); 6] = [
            ("the repository the rule names", named, true),
            ("a repository no rule references", "scoped-payments", false),
            // A pattern value matches a repository name whole, not as a prefix or a suffix
            // of one: neither of the two neighbours below is the repository it names.
            ("a repository whose name extends the named one", "scoped-orders-staging", false),
            ("a repository whose name the named one extends", "scoped", false),
            // A repository name may hold `/` (`project-a/nginx` in `CreateRepository`'s own
            // documentation), and such a name is its own repository rather than the one its
            // last segment spells.
            ("the named name inside a namespace path", "team/scoped-orders", false),
            ("the repository the rule names, pushed again", named, true),
        ];

        emulator.bucket(bucket);
        // Each repository of the table once: two rows push to the repository the rule names.
        for repository in rows
            .iter()
            .map(|(_, repository, _)| *repository)
            .collect::<BTreeSet<&str>>()
        {
            emulator.ecr_ok(
                case,
                "CreateRepository",
                &json!({ "repositoryName": repository }),
            );
        }
        let pipeline_role = emulator.role("ecr-scope-pipeline-role", PIPELINE_TRUST);
        emulator.pipeline(case, pipeline, &pipeline_role, bucket, named, tag);
        // `CreatePipeline` starts an execution of its own, before any image is pushed.
        emulator.drained(case, pipeline);

        let target_role = emulator.role("ecr-scope-events-role", EVENTS_TRUST);
        emulator.allow(
            "ecr-scope-events-role",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(pipeline),
        );
        emulator.rule_for_repository(
            case,
            "ecr-scope-rule",
            named,
            &pipeline_arn(pipeline),
            &target_role,
        );

        let before_the_table = emulator.execution_ids(case, pipeline);
        let mut baseline = before_the_table.clone();
        let mut matched_pushes = 0usize;
        for (index, (row, repository, matched)) in rows.into_iter().enumerate() {
            let manifest = manifest_of(&format!("{row}-{index}"));
            let digest = emulator.push(row, repository, &manifest, tag);
            assert_eq!(
                digest,
                manifest_digest(&manifest),
                "case {row:?}: the registry must store the manifest under the digest of its \
                 own bytes, got {digest}"
            );

            if !matched {
                nothing_started(
                    &emulator,
                    row,
                    pipeline,
                    &baseline,
                    "a push to a repository the rule's pattern does not name",
                );
                continue;
            }

            let started = emulator.started_execution(row, pipeline, &baseline);
            matched_pushes += 1;
            // The execution the push started is an execution FOR the image it pushed, which
            // is what makes it that push's execution and not an unrelated run.
            let execution = emulator.execution(row, pipeline, &started);
            assert_eq!(
                artifact_revision(&execution).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the execution the push started must report the digest the \
                 push stored ({digest}), got {execution}"
            );
            baseline = emulator.execution_ids(row, pipeline);
        }

        // Exactly the matched rows started executions. Every unmatched push was made before
        // the closing matched one, whose delivery was observed to arrive, so an execution
        // any of them had started would be in this set.
        let ids = emulator.execution_ids(case, pipeline);
        let started: BTreeSet<String> = ids.difference(&before_the_table).cloned().collect();
        assert_eq!(
            started.len(),
            matched_pushes,
            "case {case:?}: expected {matched_pushes} execution(s), one per push to the \
             repository the rule names, got {started:?}"
        );
    });
}

/// The absence is attributable to the RULE: the very repository whose push started nothing
/// starts an execution of the same pipeline, under the same role, once a rule references it
/// — so a client can tell a correctly wired topology that filtered the push out from an
/// emulator that delivers nothing at all.
#[test]
fn a_repository_starts_its_pipeline_once_a_rule_references_it() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "a repository no rule references yet";
        let repository = "unwired-orders";
        let tag = "latest";
        let bucket = "ecr-unwired-artifacts";
        let pipeline = "ecr-unwired";

        emulator.bucket(bucket);
        emulator.ecr_ok(
            case,
            "CreateRepository",
            &json!({ "repositoryName": repository }),
        );
        let pipeline_role = emulator.role("ecr-unwired-pipeline-role", PIPELINE_TRUST);
        emulator.pipeline(case, pipeline, &pipeline_role, bucket, repository, tag);
        emulator.drained(case, pipeline);

        // No rule references the repository, so the push it serves starts nothing.
        let baseline = emulator.execution_ids(case, pipeline);
        emulator.push(case, repository, &manifest_of("before-the-rule"), tag);
        nothing_started(
            &emulator,
            case,
            pipeline,
            &baseline,
            "a push to a repository no rule references",
        );

        // The same repository, the same pipeline and the same push, now with a rule that
        // references it: one execution, for the image the push stored.
        let target_role = emulator.role("ecr-unwired-events-role", EVENTS_TRUST);
        emulator.allow(
            "ecr-unwired-events-role",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(pipeline),
        );
        emulator.rule_for_repository(
            case,
            "ecr-unwired-rule",
            repository,
            &pipeline_arn(pipeline),
            &target_role,
        );
        let digest = emulator.push(case, repository, &manifest_of("after-the-rule"), tag);
        let started = emulator.started_execution(case, pipeline, &baseline);
        let ids = emulator.execution_ids(case, pipeline);
        let new: BTreeSet<String> = ids.difference(&baseline).cloned().collect();
        assert_eq!(
            new.len(),
            1,
            "case {case:?}: expected the one execution the referenced push started, got {new:?}"
        );
        let execution = emulator.execution(case, pipeline, &started);
        assert_eq!(
            artifact_revision(&execution).as_deref(),
            Some(digest.as_str()),
            "case {case:?}: the execution must report the digest the push stored ({digest}), \
             got {execution}"
        );
    });
}

/// The `ExecutionTrigger$triggerType` an execution reports, wherever it is read from.
fn trigger_type(reported: &Value) -> Option<String> {
    reported["trigger"]["triggerType"]
        .as_str()
        .map(str::to_string)
}

/// The `ExecutionTrigger$triggerDetail` an execution reports, wherever it is read from.
fn trigger_detail(reported: &Value) -> Option<String> {
    reported["trigger"]["triggerDetail"]
        .as_str()
        .map(str::to_string)
}

/// The ARN prefix of every resource of the service that invokes a rule's targets: what the
/// detail of a rule-started trigger begins with, and what no other start's detail does.
const EVENTS_ARN_PREFIX: &str = "arn:aws:events:";

/// An execution reports WHAT started it: one a rule's target invocation started carries the
/// `TriggerType` member named for an Amazon EventBridge event and names THAT RULE as its
/// detail, and a start made any other way carries the member named for the call that made it.
///
/// `ExecutionTrigger$triggerType` is "the type of change-detection method, command, or user
/// interaction that started a pipeline execution" (`TriggerType` = `CreatePipeline` |
/// `StartPipelineExecution` | `PollForSourceChanges` | `Webhook` | `CloudWatchEvent` |
/// `PutActionRevision` | `WebhookV2` | `ManualRollback` | `AutomatedRollback`) and
/// `ExecutionTrigger$triggerDetail` is "detail related to the event that started a pipeline
/// execution", which for a rule-started one is the rule — the only thing that tells a client
/// reading the pipeline's history that a matched push ran it, and through which wiring.
///
/// The rows differ along the mechanism that started the execution and, for the rule-started
/// ones, along WHICH of two rules targeting the SAME pipeline matched the push: a trigger
/// decided per pipeline, or carried over from the rule that was wired first, would name the
/// wrong rule for one of them. Both reporting operations that publish the trigger
/// (`ListPipelineExecutions`'s summary and `GetPipelineExecution`) are read, so the two
/// cannot disagree about who started a run.
#[test]
fn each_execution_reports_the_mechanism_that_started_it() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "the trigger an execution reports";
        let first_repository = "attributed-orders";
        let second_repository = "attributed-invoices";
        let tag = "release";
        let bucket = "ecr-attribution-artifacts";
        let pipeline = "ecr-attribution";

        emulator.bucket(bucket);
        for repository in [first_repository, second_repository] {
            emulator.ecr_ok(
                case,
                "CreateRepository",
                &json!({ "repositoryName": repository }),
            );
        }
        let pipeline_role = emulator.role("ecr-attribution-pipeline-role", PIPELINE_TRUST);
        emulator.pipeline(case, pipeline, &pipeline_role, bucket, first_repository, tag);
        emulator.drained(case, pipeline);

        // The run creating the pipeline starts is the first execution it has, and it reports
        // the member of `TriggerType` named for that call.
        let created = emulator.execution_ids(case, pipeline);
        assert_eq!(
            created.len(),
            1,
            "case {case:?}: expected the one execution creating the pipeline starts, got \
             {created:?}"
        );
        let initial = created
            .iter()
            .next()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the pipeline must have an execution"));
        let initial_summary = emulator.execution_summary(case, pipeline, &initial);
        assert_eq!(
            trigger_type(&initial_summary).as_deref(),
            Some("CreatePipeline"),
            "case {case:?}: the run creating the pipeline starts must report its own trigger \
             type, got {initial_summary}"
        );

        // A client's own start reports the call it made, and names no rule: that is the
        // reading a rule-started execution has to be distinguishable from.
        let answer = emulator.cp_ok(
            case,
            "StartPipelineExecution",
            &json!({ "name": pipeline }),
        );
        let own = answer["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start must answer an id, got {answer}"))
            .to_string();
        let own_summary = emulator.execution_summary(case, pipeline, &own);
        assert_eq!(
            trigger_type(&own_summary).as_deref(),
            Some("StartPipelineExecution"),
            "case {case:?}: a client's own start must report the call that made it, got \
             {own_summary}"
        );
        // The detail of a client's own start is the ARN of the PRINCIPAL that made the call —
        // an identity of this account, never a rule — which is what a rule-started execution
        // has to be distinguishable from.
        let own_detail = trigger_detail(&own_summary).unwrap_or_default();
        assert!(
            own_detail.starts_with("arn:")
                && own_detail.contains(ACCOUNT)
                && !own_detail.starts_with(EVENTS_ARN_PREFIX),
            "case {case:?}: a client's own start must name the calling principal of {ACCOUNT} \
             as its detail, got {own_detail:?}"
        );
        emulator.drained(case, pipeline);

        let target_role = emulator.role("ecr-attribution-events-role", EVENTS_TRUST);
        emulator.allow(
            "ecr-attribution-events-role",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(pipeline),
        );
        // Two rules on the SAME pipeline, each reacting to pushes of its own repository.
        let first_rule = emulator.rule_for_push(
            case,
            "ecr-attribution-first-rule",
            first_repository,
            tag,
            &pipeline_arn(pipeline),
            &target_role,
        );
        let second_rule = emulator.rule_for_push(
            case,
            "ecr-attribution-second-rule",
            second_repository,
            tag,
            &pipeline_arn(pipeline),
            &target_role,
        );

        // (case, the repository the push names, the rule whose pattern matches that push)
        let rows: [(&str, &str, &str); 3] = [
            (
                "a push the first rule matches",
                first_repository,
                first_rule.as_str(),
            ),
            (
                "a push the second rule matches",
                second_repository,
                second_rule.as_str(),
            ),
            (
                "a second push the first rule matches",
                first_repository,
                first_rule.as_str(),
            ),
        ];

        let mut baseline = emulator.execution_ids(case, pipeline);
        for (index, (row, repository, rule)) in rows.into_iter().enumerate() {
            emulator.push(
                row,
                repository,
                &manifest_of(&format!("{row}-{index}")),
                tag,
            );
            let started = emulator.started_execution(row, pipeline, &baseline);
            let summary = emulator.execution_summary(row, pipeline, &started);
            assert_eq!(
                trigger_type(&summary).as_deref(),
                Some("CloudWatchEvent"),
                "case {row:?}: an execution a rule's target invocation started must report the \
                 event trigger type, got {summary}"
            );
            assert_eq!(
                trigger_detail(&summary).as_deref(),
                Some(rule),
                "case {row:?}: the trigger must name the rule that matched the push ({rule}), \
                 got {summary}"
            );
            let execution = emulator.execution(row, pipeline, &started);
            assert_eq!(
                (
                    trigger_type(&execution).as_deref(),
                    trigger_detail(&execution).as_deref()
                ),
                (Some("CloudWatchEvent"), Some(rule)),
                "case {row:?}: both reporting operations must report the same trigger, got \
                 {execution}"
            );
            emulator.drained(row, pipeline);
            baseline = emulator.execution_ids(row, pipeline);
        }
    });
}

/// The revision the execution reports FIRST in `PipelineExecution$artifactRevisions` — the
/// entry a client reads when the execution has exactly one source action, without naming the
/// artifact.
fn first_artifact_revision(execution: &Value) -> Option<String> {
    execution["artifactRevisions"]
        .as_array()?
        .first()?["revisionId"]
        .as_str()
        .map(str::to_string)
}

/// A rule whose pattern pins `detail.image-tag` admits ONLY that tag's push: a push carrying
/// it starts exactly one execution of the pipeline the rule targets — even where that
/// pipeline's stage after the source is a manual approval, so the execution it starts is
/// parked rather than run to a terminal status — and that execution reports the pushed
/// image's digest as the revision of the artifact its Amazon ECR source action produced. A
/// push of ANY other tag to the same repository starts nothing.
///
/// A SECOND rule, pinning the same tag on the same repository and targeting the same
/// pipeline under a role allowing only another service's action, stands beside the admitting
/// one throughout: so each admitted push is a positive control for the rule whose role
/// carries `codepipeline:StartPipelineExecution` and, by starting exactly ONE execution, a
/// negative one for the rule whose role does not — the grant is decided per TARGET, and a
/// powerless target adds no second execution of a pipeline the granted target does start.
///
/// The rows differ along the tag the push carries against the tag both rules pin: the tag
/// itself, a tag sharing none of it, one the pinned tag is a prefix of, one ending in the
/// pinned tag, and the pinned tag again with other manifest bytes (so a second admission is
/// not the first one re-reported).
#[test]
fn a_tag_filtered_rule_admits_only_that_tags_push_onto_an_approval_gated_pipeline() {
    on_a_sized_thread(|| {
        let emulator = Emulator::new();
        let case = "a tag-filtered release rule";
        let repository = "ecr-releases";
        let tag = "prod-release";
        let bucket = "ecr-release-artifacts";
        let pipeline = "ecr-release";

        emulator.bucket(bucket);
        emulator.ecr_ok(
            case,
            "CreateRepository",
            &json!({ "repositoryName": repository }),
        );
        let pipeline_role = emulator.role("ecr-release-pipeline-role", PIPELINE_TRUST);
        emulator.approval_gated_pipeline(
            case,
            pipeline,
            &pipeline_role,
            bucket,
            repository,
            tag,
        );

        // `CreatePipeline` starts an execution of its own. The approval stage parks whatever
        // reaches it, so there is nothing to drain here: the baseline is taken once that
        // execution has registered, and every row below is measured against it.
        let initial = settle(case, "the execution creating the pipeline starts", || {
            let ids = emulator.execution_ids(case, pipeline);
            if ids.is_empty() {
                Err("no execution of the pipeline yet".to_string())
            } else {
                Ok(ids)
            }
        });

        let granting = emulator.role("ecr-release-events-granting", EVENTS_TRUST);
        emulator.allow(
            "ecr-release-events-granting",
            "codepipeline:StartPipelineExecution",
            &pipeline_arn(pipeline),
        );
        // The same trust, so EventBridge may assume this role too — and a grant of another
        // service's action instead of the one a pipeline target's invocation performs.
        let withholding = emulator.role("ecr-release-events-withholding", EVENTS_TRUST);
        emulator.allow("ecr-release-events-withholding", "sqs:GetQueueAttributes", "*");

        emulator.rule_for_push(
            case,
            "ecr-release-granted-rule",
            repository,
            tag,
            &pipeline_arn(pipeline),
            &granting,
        );
        emulator.rule_for_push(
            case,
            "ecr-release-withheld-rule",
            repository,
            tag,
            &pipeline_arn(pipeline),
            &withholding,
        );

        // (case, the tag the push carries, whether the rules' `image-tag` filter names it)
        let rows: [(&str, &str, bool); 5] = [
            ("a tag sharing nothing with the pinned one", "dev-build", false),
            ("the pinned tag", tag, true),
            ("a tag the pinned one is a prefix of", "prod-release-candidate", false),
            ("a tag ending in the pinned one", "staging-prod-release", false),
            ("the pinned tag again, with other bytes", tag, true),
        ];

        let mut baseline = initial;
        let mut admitted = 0usize;
        for (index, (row, pushed_tag, matched)) in rows.into_iter().enumerate() {
            let manifest = manifest_of(&format!("{row}-{index}"));
            let digest = emulator.push(row, repository, &manifest, pushed_tag);
            assert_eq!(
                digest,
                manifest_digest(&manifest),
                "case {row:?}: the registry must store the manifest under the digest of its \
                 own bytes, got {digest}"
            );

            if !matched {
                nothing_started(
                    &emulator,
                    row,
                    pipeline,
                    &baseline,
                    "a push whose tag the rules' image-tag filter does not name",
                );
                continue;
            }

            let started = emulator.started_execution(row, pipeline, &baseline);
            admitted += 1;
            let execution = emulator.execution(row, pipeline, &started);
            assert_eq!(
                first_artifact_revision(&execution).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the admitted execution must report the digest the push stored \
                 ({digest}) as the revision it runs, got {execution}"
            );
            let summary = emulator.execution_summary(row, pipeline, &started);
            assert_eq!(
                source_revision(&summary).as_deref(),
                Some(digest.as_str()),
                "case {row:?}: the Source action's source revision must be the digest the push \
                 stored ({digest}), got {summary}"
            );
            // Two rules match this push and only one target's role allows the invocation, so
            // the admission is ONE execution: a second would be the powerless target's.
            let ids = emulator.execution_ids(row, pipeline);
            let new: BTreeSet<String> = ids.difference(&baseline).cloned().collect();
            assert_eq!(
                new.len(),
                1,
                "case {row:?}: only the target whose role allows the start may add an \
                 execution, so the push must add exactly one, got {new:?}"
            );
            baseline = ids;
        }
        assert_eq!(
            admitted, 2,
            "case {case:?}: both pushes of the pinned tag must have been admitted, got \
             {admitted}"
        );
    });
}

/// Run `body` on a thread with the stack the whole-router assembly needs.
///
/// The body is handed to a non-generic inner driver as a trait object, so the thread and the
/// wait are compiled ONCE for this test target rather than once per caller: this target links
/// every service crate and its compiled code has to stay inside the link budget.
fn on_a_sized_thread(body: impl FnOnce() + Send + 'static) {
    fn driven(body: Box<dyn FnOnce() + Send + 'static>) {
        let handle = std::thread::Builder::new()
            .stack_size(BOOT_STACK_SIZE)
            .spawn(body)
            .expect("the sized thread starts");
        handle.join().expect("the suite's thread does not panic");
    }
    driven(Box::new(body));
}
