// SPDX-License-Identifier: CC0-1.0

//! WHICH source revision a pipeline execution is tied to, as BOTH of the operations that
//! report one answer it.
//!
//! The rule under test: an execution is started FOR a particular revision of each of its
//! sources, and it reports that revision to every reporting operation whose shape carries
//! one, from the instant the execution exists until it ends.
//! `PipelineExecutionSummary$sourceRevisions` is "a list of the source artifact revisions
//! that initiated a pipeline execution" (`SourceRevision`: the action that processed the
//! revision, the revision id, and "summary information about the most recent revision of
//! the artifact … for Amazon S3 buckets or actions, the user-provided content of a
//! `codepipeline-artifact-revision-summary` key specified in the object metadata"), while
//! `PipelineExecution$artifactRevisions` is "a list of `ArtifactRevision` objects included
//! in a pipeline execution" — the same revision, named per ARTIFACT rather than per action,
//! with a `revisionSummary` documented in exactly those words. So the two readers name the
//! same revision and summarise it the same way, whether they are asked before the source
//! action has read the object or after the execution has finished.
//!
//! This is the pair a client joins a run to the artifact version it deployed through: the
//! summary says which object version initiated the run, and the execution record says which
//! artifact that version became.
//!
//! The rows differ along what the rule generalises over: what started the execution (the
//! pipeline's own creation, which carries no caller input at all, and an explicit
//! `StartPipelineExecution`) and whether the source object states a revision summary of its
//! own, so the summary reported comes from the object's metadata in one row and from the
//! provider's own words for the version in the others. Every row asks both readers twice:
//! while the source action is still held, and once the execution has finished.
//!
//! The harness comes from `tests/all/execution_engine.rs`, so the object really is written
//! to the emulated Amazon S3 service and every assertion goes through the router.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, wait_for_terminal,
    Emulator,
};

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "revision-readers-source";

/// The bucket the deploy action delivers the artifact to.
const DEPLOY_BUCKET: &str = "revision-readers-deploy";

/// The source object's key.
const SOURCE_KEY: &str = "bundle.zip";

/// The artifact the source action produces and the deploy action delivers, and the name
/// `source_stage` gives the source action.
const ARTIFACT: &str = "SourceArtifact";
const SOURCE_ACTION: &str = "Src";

/// The key the deploy action delivers the artifact under.
const DELIVERED: &str = "delivered";

/// The object metadata key whose content IS a source object's revision summary
/// (`SourceRevision$revisionSummary` / `ArtifactRevision$revisionSummary`: "the
/// user-provided content of a `codepipeline-artifact-revision-summary` key specified in the
/// object metadata").
const SUMMARY_KEY: &str = "codepipeline-artifact-revision-summary";

/// The fixed words the Amazon S3 source provider names a version by, before the version id,
/// when the object states no summary of its own.
const VERSION_PREFIX: &str = "Amazon S3 version id: ";

/// The bytes the source object carries.
const BYTES: &[u8] = b"the version the execution is tied to";

/// How far a hold moves a step's due instant: well past anything a row does, so a step held
/// this way waits for the row to release it rather than for the clock.
const HELD_FOR: Duration = Duration::from_secs(3_600);

/// How the execution under test was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Started {
    /// By the pipeline's own creation, which carries no caller input at all.
    TheCreation,
    /// By an explicit `StartPipelineExecution`.
    AStart,
}

/// What one row writes and expects.
#[derive(Debug)]
struct Row {
    /// What this case is, named in every assertion of it.
    case: &'static str,
    /// The content of the source object's revision-summary metadata key, when the row's
    /// object states one.
    stated_summary: Option<&'static str>,
    /// What started the execution under test.
    started: Started,
}

/// RULE: both execution readers name the revision the execution was started for, and
/// summarise it the same way, before its source action has run and after it has finished.
#[tokio::test]
async fn both_execution_readers_name_the_revision_the_execution_was_started_for() {
    let rows = vec![
        Row {
            case: "the pipeline's own creation, over an object stating no summary",
            stated_summary: None,
            started: Started::TheCreation,
        },
        Row {
            case: "the pipeline's own creation, over an object stating its own summary",
            stated_summary: Some("release 4.2: the quarterly cut"),
            started: Started::TheCreation,
        },
        Row {
            case: "an explicit start, over an object stating no summary",
            stated_summary: None,
            started: Started::AStart,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            stated_summary,
            started,
        } = row;
        // One pipeline and one emulator per row, so what a row reads back is its own
        // execution's.
        let emulator = Emulator::new();
        let pipeline = format!("revision-readers-{index}");
        emulator.bucket(&artifact_bucket(&pipeline)).await;
        emulator.bucket(DEPLOY_BUCKET).await;
        emulator.bucket(SOURCE_BUCKET).await;

        let metadata: Vec<(&str, &str)> = stated_summary
            .map(|summary| vec![(SUMMARY_KEY, summary)])
            .unwrap_or_default();
        let (version, _) = emulator
            .put_object_with_metadata(SOURCE_BUCKET, SOURCE_KEY, &metadata, BYTES)
            .await;
        let version = version.unwrap_or_else(|| {
            panic!("case {case:?}: a versioned bucket mints a version id for the write")
        });

        emulator
            .ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    json!([
                        source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                        deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, DELIVERED, false),
                    ]),
                    // PARALLEL: the run the creation owes waits for no other execution, so a
                    // row that starts one of its own is not held behind the held run.
                    Some("PARALLEL"),
                ),
            )
            .await;
        // Creating a pipeline runs it once. Every step that run owes is held before anything
        // else happens, so a row reads both reporting operations while the source action has
        // not read the object yet — whatever the host's speed.
        let created = creation_run(&emulator, &pipeline).await;
        emulator.hold_steps_of(case, &created, SystemTime::now() + HELD_FOR);

        let execution = match started {
            Started::TheCreation => created.clone(),
            Started::AStart => {
                let answered = emulator
                    .ok("StartPipelineExecution", &json!({"name": pipeline}))
                    .await;
                let id = answered["pipelineExecutionId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the start reports an execution id, got {answered}")
                    })
                    .to_string();
                emulator.hold_steps_of(case, &id, SystemTime::now() + HELD_FOR);
                id
            }
        };

        // `RevisionSummary` is modelled `@length(min: 1, max: 2048)`, so an object stating no
        // summary of its own is summarised by the provider's words for the version.
        let expected_summary = stated_summary
            .map(str::to_string)
            .unwrap_or_else(|| format!("{VERSION_PREFIX}{version}"));
        let expected_source = vec![json!({
            "actionName": SOURCE_ACTION,
            "revisionId": version,
            "revisionSummary": expected_summary,
        })];
        let expected_artifact = vec![json!({
            "name": ARTIFACT,
            "revisionId": version,
            "revisionSummary": expected_summary,
        })];

        // Reported from the START, by BOTH readers: the revision the execution was started
        // for is named before the action that reads the object has run at all.
        let held_source = source_revisions(&emulator, &pipeline, &execution).await;
        let held_artifact = artifact_revisions(&emulator, &pipeline, &execution).await;
        assert_eq!(
            held_source, expected_source,
            "case {case:?}: expected the held execution to report the source revision it \
             started on, got {held_source:?}"
        );
        assert_eq!(
            held_artifact, expected_artifact,
            "case {case:?}: expected the held execution to report its artifact at the \
             revision it started on, got {held_artifact:?}"
        );
        let before = action_status(&emulator, &pipeline, &execution, SOURCE_ACTION).await;
        assert!(
            before.is_none_or(|status| status != "Succeeded"),
            "case {case:?}: both revisions must be reported before the source action has \
             run, but it had already settled"
        );

        // Released, the execution runs that revision, and the two readers still agree on it
        // once the artifact really exists.
        emulator.hold_steps_of(case, &execution, SystemTime::now());
        let settled = wait_for_terminal(&emulator, &pipeline, &execution).await;
        assert_eq!(
            settled["pipelineExecution"]["status"],
            json!("Succeeded"),
            "case {case:?}: the version the row sources can be read, so the execution must \
             finish, got {settled}"
        );
        let (status, delivered) = emulator.get_object(DEPLOY_BUCKET, DELIVERED).await;
        assert_eq!(
            (status, delivered.as_slice()),
            (200, BYTES),
            "case {case:?}: expected the sourced version's bytes to be delivered, got {:?}",
            String::from_utf8_lossy(&delivered)
        );
        let ran_source = source_revisions(&emulator, &pipeline, &execution).await;
        let ran_artifact = artifact_revisions(&emulator, &pipeline, &execution).await;
        assert_eq!(
            ran_source, expected_source,
            "case {case:?}: expected the finished execution to report the same source \
             revision, got {ran_source:?}"
        );
        assert_eq!(
            ran_artifact, expected_artifact,
            "case {case:?}: expected the finished execution to report its artifact at the \
             same revision, got {ran_artifact:?}"
        );
    }
}

/// The `sourceRevisions` `ListPipelineExecutions` reports for one execution.
async fn source_revisions(emulator: &Emulator, pipeline: &str, execution: &str) -> Vec<Value> {
    let listed = emulator
        .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|summary| summary["pipelineExecutionId"] == json!(execution))
        .and_then(|summary| summary["sourceRevisions"].as_array().cloned())
        .unwrap_or_else(|| {
            panic!("the execution {execution} is listed with its source revisions, got {listed}")
        })
}

/// The `artifactRevisions` `GetPipelineExecution` reports for one execution.
async fn artifact_revisions(emulator: &Emulator, pipeline: &str, execution: &str) -> Vec<Value> {
    let got = emulator
        .ok(
            "GetPipelineExecution",
            &json!({"pipelineName": pipeline, "pipelineExecutionId": execution}),
        )
        .await;
    got["pipelineExecution"]["artifactRevisions"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("the execution {execution} is reported with its artifact revisions, got {got}")
        })
}

/// The status `ListActionExecutions` reports for one action of one execution, or `None`
/// where that action has not started.
async fn action_status(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    action: &str,
) -> Option<String> {
    let listed = emulator
        .ok(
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
        .and_then(|detail| detail["status"].as_str().map(str::to_string))
}
