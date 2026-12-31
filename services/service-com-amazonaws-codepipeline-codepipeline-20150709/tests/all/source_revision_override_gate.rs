// SPDX-License-Identifier: CC0-1.0

//! The gate a source-revision OVERRIDE is admitted through — end to end over the wire each
//! service speaks, with Amazon S3 mounted beside CodePipeline so the source an admitted
//! override names is really read.
//!
//! RULE: `StartPipelineExecution$sourceRevisions` states the revision one source action runs
//! on, and an override is the caller's to state only where the pipeline's DECLARATION permits
//! that revision type for the action it names: the Amazon S3 source provider publishes
//! `AllowOverrideForS3ObjectKey` ("Whether S3 Object Key can be overridden during
//! StartPipelineExecution"), so an `S3_OBJECT_KEY` override of an action whose configuration
//! does not declare that opt-in is refused with `ValidationException` and the provider's own
//! sentence, and nothing is started — while the same override, once the declaration allows
//! it, is admitted and the action sources the object the override names.
//!
//! The rows differ along what the rule generalises over: whether the action declares the
//! opt-in at all and what value it declares, which revision type the override states, and
//! which action of the declaration it names.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::source_revision_overrides::s3_object_key_override_refused_message;

use crate::execution_engine::{artifact_bucket, declaration, Emulator, WAIT};

/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// The bucket the source objects live in.
const SOURCE_BUCKET: &str = "override-gate-source";

/// The object the source action's configuration names.
const DECLARED_KEY: &str = "drops/configured.zip";

/// The object an override names instead.
const OVERRIDING_KEY: &str = "drops/other.zip";

/// The source action every row overrides (or tries to).
const SOURCE_ACTION: &str = "Fetch";

/// The approval action the second stage declares, which holds every admitted run where a
/// row can read what the source did.
const APPROVAL_ACTION: &str = "Review";

/// One `AWS/S3` source action: it declares the object it reads and, when `allow_override` is
/// stated, the opt-in that lets a start override that object's key.
fn s3_source_stage(allow_override: Option<&str>) -> Value {
    let mut configuration = json!({
        "S3Bucket": SOURCE_BUCKET,
        "S3ObjectKey": DECLARED_KEY,
        "PollForSourceChanges": "false",
    });
    if let Some(stated) = allow_override {
        configuration["AllowOverrideForS3ObjectKey"] = json!(stated);
    }
    json!({
        "name": "Source",
        "actions": [{
            "name": SOURCE_ACTION,
            "actionTypeId": {
                "category": "Source", "owner": "AWS", "provider": "S3", "version": "1",
            },
            "configuration": configuration,
            "outputArtifacts": [{"name": "Bundle"}],
        }],
    })
}

/// The manual-approval stage after it: the non-source action a declaration must carry, and
/// the gate an admitted run parks at so the row can read the revision it sourced.
fn approval_stage() -> Value {
    json!({
        "name": "Review",
        "actions": [{
            "name": APPROVAL_ACTION,
            "actionTypeId": {
                "category": "Approval", "owner": "AWS", "provider": "Manual", "version": "1",
            },
        }],
    })
}

/// The revision-summary metadata each source object carries, which is what the Amazon S3
/// source provider publishes as the summary of the revision a run delivered
/// (`ArtifactRevision$revisionSummary`: "the user-provided content of a
/// `codepipeline-artifact-revision-summary` key specified in the object metadata"). The two
/// objects state different summaries, so what a run reports says WHICH of them it read.
const SUMMARY_METADATA: &str = "codepipeline-artifact-revision-summary";
/// See [`SUMMARY_METADATA`].
const DECLARED_SUMMARY: &str = "the declared drop";
/// See [`SUMMARY_METADATA`].
const OVERRIDING_SUMMARY: &str = "the overriding drop";

/// Create the pipeline `name` whose source action declares `allow_override`, with its
/// artifact store and both source objects in place.
async fn pipeline_with(emulator: &Emulator, name: &str, allow_override: Option<&str>) {
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(&artifact_bucket(name)).await;
    emulator
        .put_object_with_metadata(
            SOURCE_BUCKET,
            DECLARED_KEY,
            &[(SUMMARY_METADATA, DECLARED_SUMMARY)],
            b"declared",
        )
        .await;
    emulator
        .put_object_with_metadata(
            SOURCE_BUCKET,
            OVERRIDING_KEY,
            &[(SUMMARY_METADATA, OVERRIDING_SUMMARY)],
            b"overriding",
        )
        .await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                name,
                json!([s3_source_stage(allow_override), approval_stage()]),
                // `PARALLEL`, so the run a row starts never waits behind the one the
                // create itself started.
                Some("PARALLEL"),
            ),
        )
        .await;
}

/// How many executions the pipeline holds right now.
async fn execution_count(emulator: &Emulator, pipeline: &str) -> usize {
    let listed = emulator
        .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// One `sourceRevisions` entry.
fn override_of(action: &str, revision_type: &str, value: &str) -> Value {
    json!({"actionName": action, "revisionType": revision_type, "revisionValue": value})
}

/// RULE (above): an `S3_OBJECT_KEY` override of an action that has not declared the opt-in is
/// refused with the provider's sentence and starts nothing.
#[tokio::test]
async fn an_object_key_override_without_the_opt_in_is_refused() {
    // (case, what the action declares for the opt-in)
    let rows: [(&str, Option<&str>); 4] = [
        ("the opt-in is not declared at all", None),
        ("the opt-in is declared false", Some("false")),
        ("the opt-in carries a value that is not a boolean", Some("yes")),
        ("the opt-in is declared no", Some("no")),
    ];

    for (index, (case, declared)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("override-gate-{index}");
        pipeline_with(&emulator, &pipeline, declared).await;
        let before = execution_count(&emulator, &pipeline).await;

        let (status, answer) = emulator
            .cp(
                "StartPipelineExecution",
                &json!({
                    "name": pipeline,
                    "sourceRevisions": [
                        override_of(SOURCE_ACTION, "S3_OBJECT_KEY", OVERRIDING_KEY),
                    ],
                }),
            )
            .await;
        let code = answer["__type"].as_str().unwrap_or_default();
        let message = answer["message"].as_str().unwrap_or_default();
        assert_eq!(
            (status, code.rsplit('#').next().unwrap_or_default(), message),
            (
                400,
                "ValidationException",
                s3_object_key_override_refused_message(SOURCE_ACTION).as_str(),
            ),
            "case {case:?}: unexpected refusal, got {status} with {answer}"
        );
        // Nothing was started: the pipeline holds exactly the executions it held.
        let after = execution_count(&emulator, &pipeline).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused start mints no execution, got {after} after {before}"
        );
    }
}

/// RULE (above): an override the declaration permits is admitted, and the action sources the
/// object it names — while an override of a type the provider does not gate is admitted
/// whatever the opt-in says.
#[tokio::test]
async fn an_admitted_override_starts_a_run_that_sources_the_object_it_names() {
    // (case, what the action declares, the override's revision type and value)
    let rows: [(&str, Option<&str>, &str, &str); 4] = [
        (
            "the opt-in is declared true",
            Some("true"),
            "S3_OBJECT_KEY",
            OVERRIDING_KEY,
        ),
        (
            "the opt-in is declared in another case",
            Some("TRUE"),
            "S3_OBJECT_KEY",
            OVERRIDING_KEY,
        ),
        (
            "a version override needs no object-key opt-in",
            None,
            "S3_OBJECT_VERSION_ID",
            "null",
        ),
        (
            "an override naming an action the declaration does not declare",
            None,
            "S3_OBJECT_KEY",
            OVERRIDING_KEY,
        ),
    ];

    for (index, (case, declared, revision_type, value)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("override-admitted-{index}");
        pipeline_with(&emulator, &pipeline, declared).await;
        // The last row addresses an action no stage declares, which this gate decides
        // nothing about.
        let action = match case.starts_with("an override naming an action") {
            true => "NoSuchAction",
            false => SOURCE_ACTION,
        };

        let answer = emulator
            .ok(
                "StartPipelineExecution",
                &json!({
                    "name": pipeline,
                    "sourceRevisions": [override_of(action, revision_type, value)],
                }),
            )
            .await;
        let started = answer["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an admitted start reports its execution, got {answer}"))
            .to_string();

        // The run the start admitted is the pipeline's own, reported with the revision the
        // override stated.
        let listed = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let holds = listed["pipelineExecutionSummaries"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|summary| summary["pipelineExecutionId"] == json!(started));
        assert!(
            holds,
            "case {case:?}: the admitted start's execution is listed, got {listed}"
        );
    }
}

/// RULE (above): the admitted object-key override is what the source action really READS —
/// the revision it delivers is the overriding object's, while a run with no override
/// delivers the declared object's.
#[tokio::test]
async fn the_admitted_object_key_is_the_object_the_action_sources() {
    let emulator = Emulator::new();
    let pipeline = "override-sourced";
    pipeline_with(&emulator, pipeline, Some("true")).await;

    // (case, the `sourceRevisions` the start states, the summary the run must report)
    let rows: [(&str, Value, &str); 2] = [
        (
            "an admitted object-key override",
            json!([override_of(SOURCE_ACTION, "S3_OBJECT_KEY", OVERRIDING_KEY)]),
            OVERRIDING_SUMMARY,
        ),
        ("no override at all", json!([]), DECLARED_SUMMARY),
    ];

    for (case, revisions, expected) in rows {
        let started = emulator
            .ok(
                "StartPipelineExecution",
                &json!({"name": pipeline, "sourceRevisions": revisions}),
            )
            .await["pipelineExecutionId"]
            .as_str()
            .expect("a start reports its execution")
            .to_string();
        let summary = settled_source_summary(&emulator, pipeline, &started, case).await;
        assert_eq!(
            summary, expected,
            "case {case:?}: the run delivers the object its revision names (the overriding \
             object states {OVERRIDING_SUMMARY:?} and the declared one {DECLARED_SUMMARY:?}), \
             got {summary:?}"
        );
    }
}

/// Wait for the source action of `execution` to succeed and answer the summary the provider
/// published for it — which says WHICH object it read.
async fn settled_source_summary(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let last = emulator
            .ok(
                "ListActionExecutions",
                &json!({
                    "pipelineName": pipeline,
                    "filter": {"pipelineExecutionId": execution},
                }),
            )
            .await;
        let settled = last["actionExecutionDetails"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| detail["actionName"] == json!(SOURCE_ACTION))
            .filter(|detail| detail["status"] == json!("Succeeded"))
            .cloned();
        if let Some(detail) = settled {
            return detail["output"]["executionResult"]["externalExecutionSummary"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the source action of {execution} never succeeded within {WAIT:?}, \
             last {last}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

