// SPDX-License-Identifier: CC0-1.0

//! What decides the TERMINAL STATUS of a pipeline execution: the work its actions
//! performed, and nothing the declaration says about itself.
//!
//! The rule under test: `PipelineExecution$status` reports `Succeeded` for a run whose
//! every action's work was performed and `Failed` only for one whose work was not, so a
//! declaration's `pipelineType` and `executionMode` — which decide which action types it
//! may carry and how concurrent runs take a stage, not whether a run's work succeeds —
//! and the BUCKETS its artifact store, its Amazon S3 source action and its Amazon S3
//! deploy action name leave that outcome unchanged. One bucket may serve all three: the
//! artifact store's objects are under the pipeline's own prefix
//! (`state::driver::artifact_keys`), the source object is the one the source action's
//! `S3ObjectKey` names, and the delivered object the one the deploy action's `ObjectKey`
//! does, so the three never collide and a pipeline reading from and writing back to its
//! own artifact bucket runs exactly as one addressing three separate buckets.
//!
//! The rows span what the rule generalises over: each `pipelineType` and each
//! `ExecutionMode` the model publishes (`smithy_query query="shape" shape="ExecutionMode"`
//! -> `QUEUED`, `SUPERSEDED`, `PARALLEL`; `PipelineType` -> `V1`, `V2`), a declaration
//! that states neither, one bucket serving every role against buckets of their own, a
//! delivered key at the root against one nested under several segments, whether the
//! buckets hold object versions, and whether the source action declares
//! `PollForSourceChanges` at all. The graded run is the one the pipeline's own CREATION
//! started, which is the run a client that creates a pipeline with its source object
//! already in place observes.
//!
//! Each row also reads the delivered OBJECT back out of Amazon S3 and the per-action and
//! per-stage status `GetPipelineState` reports, so a row can only pass when the two
//! actions' work really ran: a `Succeeded` reported over work that did not happen would
//! leave the delivery absent.
//!
//! The harness comes from `tests/all/execution_engine.rs` — its router, its bucket and
//! object helpers, and its `declaration`/`source_stage`/`deploy_stage` builders, so the
//! shape of a declaration has one definition and this suite adds only the members those
//! builders do not take — so every assertion goes through the same router the production
//! emulator builds. That suite's own table grades the run a TEST starts over one
//! declaration shape; this one grades the run a CREATION starts across the declaration
//! shapes above. The EventBridge events such a run publishes — `STARTED` and then
//! `SUCCEEDED` for the execution and for each of its stages — are the subject of
//! `tests/all/state_change_events.rs`, which grades them on the queue an EventBridge rule
//! targets.

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, latest_execution, source_stage,
    wait_for_terminal, zip_of, Emulator,
};

/// The key the source object is written under.
const SOURCE_KEY: &str = "source.zip";

/// The artifact the source action produces and the deploy action consumes.
const ARTIFACT: &str = "SourceOutput";

/// The names the harness's own stage builders give the source and the deploy action,
/// which every reader reports the two by.
const SOURCE_ACTION: &str = "Src";
const DEPLOY_ACTION: &str = "Dep";

/// The name of the deploy STAGE (the harness names the source stage `Source`).
const DEPLOY_STAGE: &str = "Deploy";

/// Where one row's source object and delivered object live.
#[derive(Debug, Clone, Copy)]
enum Buckets {
    /// One bucket is the artifact store, the source bucket and the delivery target.
    One,
    /// The source object and the delivery live in buckets of their own, beside the
    /// pipeline's artifact store.
    Separate,
}

/// One row of the table: a declaration shape whose two actions' work all succeeds.
struct Row {
    /// What this row is about, named in every assertion.
    case: &'static str,
    /// The `pipelineType` the declaration states, or none at all.
    pipeline_type: Option<&'static str>,
    /// The `executionMode` the declaration states, or none at all.
    execution_mode: Option<&'static str>,
    /// Which buckets the source and the delivery use.
    buckets: Buckets,
    /// The key the deploy action delivers the unextracted artifact under.
    object_key: &'static str,
    /// What the source action's `PollForSourceChanges` states, or none at all.
    poll_for_source_changes: Option<&'static str>,
    /// Whether the buckets hold object VERSIONS, which is what decides whether the start
    /// can pin the run to a version of the source object at all.
    versioned: bool,
}

impl Row {
    /// The declaration this row submits, over `pipeline`'s own buckets.
    ///
    /// Built from the harness's own builders — `declaration`, `source_stage` and
    /// `deploy_stage` of `tests/all/execution_engine.rs` — so the shape of a pipeline, of
    /// an Amazon S3 source action and of an Amazon S3 deploy action has ONE definition in
    /// this crate's tests; this row only adds the members those builders do not take: the
    /// `pipelineType` and the source action's `PollForSourceChanges`.
    fn declaration(&self, pipeline: &str, source_bucket: &str, deploy_bucket: &str) -> Value {
        let mut source = source_stage(source_bucket, SOURCE_KEY, ARTIFACT);
        if let Some(polls) = self.poll_for_source_changes {
            source["actions"][0]["configuration"]["PollForSourceChanges"] = json!(polls);
        }
        let deploy = deploy_stage(DEPLOY_STAGE, ARTIFACT, deploy_bucket, self.object_key, false);
        let mut asked = declaration(pipeline, json!([source, deploy]), self.execution_mode);
        if let Some(pipeline_type) = self.pipeline_type {
            asked["pipeline"]["pipelineType"] = json!(pipeline_type);
        }
        asked
    }
}

/// The bucket `name`, created as this row's bucket: with versioning enabled, or left as
/// created so an object written to it carries no version id at all.
async fn given_bucket(emulator: &Emulator, name: &str, versioned: bool) {
    match versioned {
        true => emulator.bucket(name).await,
        false => emulator.unversioned_bucket(name).await,
    }
}

#[tokio::test]
async fn a_run_whose_actions_all_did_their_work_succeeds_whatever_the_declaration_states() {
    let rows = [
        Row {
            case: "a V2 pipeline in QUEUED mode, one bucket serving the store, the source \
                   and the delivery",
            pipeline_type: Some("V2"),
            execution_mode: Some("QUEUED"),
            buckets: Buckets::One,
            object_key: "deployed/out.zip",
            poll_for_source_changes: Some("false"),
            versioned: true,
        },
        Row {
            case: "a V2 pipeline in QUEUED mode over a bucket holding no object versions",
            pipeline_type: Some("V2"),
            execution_mode: Some("QUEUED"),
            buckets: Buckets::One,
            object_key: "unversioned/out.zip",
            poll_for_source_changes: Some("false"),
            versioned: false,
        },
        Row {
            case: "a V2 pipeline in PARALLEL mode, one bucket, the delivery at the root",
            pipeline_type: Some("V2"),
            execution_mode: Some("PARALLEL"),
            buckets: Buckets::One,
            object_key: "out.zip",
            poll_for_source_changes: Some("false"),
            versioned: true,
        },
        Row {
            case: "a V2 pipeline in SUPERSEDED mode, a source and a deploy bucket of their \
                   own",
            pipeline_type: Some("V2"),
            execution_mode: Some("SUPERSEDED"),
            buckets: Buckets::Separate,
            object_key: "nested/under/several/segments.zip",
            poll_for_source_changes: None,
            versioned: true,
        },
        Row {
            case: "a V1 pipeline stating no execution mode, one bucket",
            pipeline_type: Some("V1"),
            execution_mode: None,
            buckets: Buckets::One,
            object_key: "v1/out.zip",
            poll_for_source_changes: Some("false"),
            versioned: false,
        },
        Row {
            case: "a declaration stating neither a type nor a mode, a source bucket of its \
                   own",
            pipeline_type: None,
            execution_mode: None,
            buckets: Buckets::Separate,
            object_key: "defaults/out.zip",
            poll_for_source_changes: None,
            versioned: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let pipeline = format!("outcome-{index}");
        let store = artifact_bucket(&pipeline);
        let (source_bucket, deploy_bucket) = match row.buckets {
            Buckets::One => (store.clone(), store.clone()),
            Buckets::Separate => (
                format!("outcome-source-{index}"),
                format!("outcome-deploy-{index}"),
            ),
        };
        // Each DISTINCT bucket the row names is created once: a row serving every role
        // from one bucket names the same one three times.
        given_bucket(&emulator, &store, row.versioned).await;
        if source_bucket != store {
            given_bucket(&emulator, &source_bucket, row.versioned).await;
        }
        if deploy_bucket != store && deploy_bucket != source_bucket {
            given_bucket(&emulator, &deploy_bucket, row.versioned).await;
        }

        // The source object is in place BEFORE the pipeline is created, so the run the
        // creation starts has the revision it sources.
        let archive = zip_of(&[
            ("app/main.txt", b"the source bytes".as_slice()),
            ("app/data.bin", &[9_u8; 2_048]),
        ]);
        emulator
            .put_object(&source_bucket, SOURCE_KEY, &archive)
            .await;

        let (status, created) = emulator
            .cp(
                "CreatePipeline",
                &row.declaration(&pipeline, &source_bucket, &deploy_bucket),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the declaration is well formed, so the create must be served, \
             got HTTP {status} with {created}"
        );

        let execution = creation_run(&emulator, &pipeline).await;
        let answer = wait_for_terminal(&emulator, &pipeline, &execution).await;
        let reported = answer["pipelineExecution"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let summary = answer["pipelineExecution"]["statusSummary"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported, "Succeeded",
            "case {case:?}: every action of {execution} had its work performed, so the \
             execution must report Succeeded, got {reported:?} with {summary:?}"
        );

        // The delivery really happened: the object the deploy action's ObjectKey names
        // carries the artifact the source action produced.
        let (read, delivered) = emulator.get_object(&deploy_bucket, row.object_key).await;
        assert_eq!(
            read, 200,
            "case {case:?}: s3://{deploy_bucket}/{} must be delivered, got HTTP {read}",
            row.object_key
        );
        assert_eq!(
            delivered.len(),
            archive.len(),
            "case {case:?}: s3://{deploy_bucket}/{} must carry the {} bytes the source \
             object holds, got {}",
            row.object_key,
            archive.len(),
            delivered.len()
        );
        assert!(
            delivered == archive,
            "case {case:?}: s3://{deploy_bucket}/{} must carry the source object's own \
             bytes, got {} bytes that differ",
            row.object_key,
            delivered.len()
        );

        // ... and the state reports each action as having succeeded, which is the status
        // each stage's own SUCCEEDED follows from.
        for action in [SOURCE_ACTION, DEPLOY_ACTION] {
            let latest = latest_execution(&emulator, &pipeline, action).await;
            assert_eq!(
                latest["status"],
                json!("Succeeded"),
                "case {case:?}: the action {action} performed its work, so the state must \
                 report it Succeeded, got {latest}"
            );
        }

        // The same for each STAGE of the graded run: both of them carried it, and both
        // finished it successfully.
        let state = emulator
            .ok("GetPipelineState", &json!({"name": &pipeline}))
            .await;
        let stages = state["stageStates"].as_array().cloned().unwrap_or_default();
        let reached: Vec<(String, String, String)> = stages
            .iter()
            .map(|stage| {
                (
                    stage["stageName"].as_str().unwrap_or_default().to_string(),
                    stage["latestExecution"]["status"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    stage["latestExecution"]["pipelineExecutionId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        assert_eq!(
            reached,
            vec![
                (
                    "Source".to_string(),
                    "Succeeded".to_string(),
                    execution.clone()
                ),
                (
                    DEPLOY_STAGE.to_string(),
                    "Succeeded".to_string(),
                    execution.clone()
                ),
            ],
            "case {case:?}: both stages of {execution} must report Succeeded, got {state}"
        );
    }
}
