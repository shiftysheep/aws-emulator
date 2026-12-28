// SPDX-License-Identifier: CC0-1.0

//! What `ListActionExecutions` reports for the actions of an execution a caller STOPPED,
//! over the wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListActionExecutions`).
//!
//! The rule under test: an `ActionExecutionDetail` projects what the run it reports HOLDS,
//! and a stop takes none of it away — so the action that had already finished its work
//! reports its input (the action type it ran, the configuration its declaration carries and
//! that configuration resolved, and the Region it ran in) together with everything its work
//! produced (the artifact it wrote into the pipeline's artifact store, at a key that store
//! really holds the object under, the provider's own id
//! and summary for the external run, and the variables it published), while the action the
//! stop abandoned reports the members ITS run holds and no others: an approval produced no
//! artifact, so its output lists are empty rather than absent. Neither names a service role,
//! because `ActionExecutionInput$roleArn` is the role the ACTION's own declaration gave it
//! and neither of these declares one.
//!
//! So a client reading the history of a stopped execution can still find what the source
//! action resolved to — the object version it picked up and the variables it exported
//! downstream — which is exactly what the run abandoned beside it cannot tell it.
//!
//! The rows differ along what the rule generalises over: the outcome of the run (a
//! `Succeeded` action and the `Abandoned` one beside it in the same execution), the
//! category of the action and whether its work produced an artifact at all.
//!
//! The harness is `tests/all/execution_engine.rs`'s, so the source action does its real
//! work against the emulated Amazon S3 service and every assertion goes through the router.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, source_stage, Emulator, WAIT,
};

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "stopped-detail-source";

/// The key of that object.
const SOURCE_KEY: &str = "source.zip";

/// The pipeline this suite drives.
const PIPELINE: &str = "stopped-detail";

/// The output artifact the source action produces.
const ARTIFACT: &str = "Bundle";

/// The stage holding the approval the stop abandons, and the approval's name.
const GATE_STAGE: &str = "Approve";
/// See [`GATE_STAGE`].
const GATE_ACTION: &str = "Review";

/// The message the approval carries, which is also what the approval provider reports as
/// its summary for the request.
const APPROVAL_MESSAGE: &str = "please review";

/// The fixed words the Amazon S3 source provider's summary for an action execution begins
/// with, before the version of the object it delivered
/// (`ActionExecutionResult$externalExecutionSummary` is "the action provider's summary for
/// the action execution").
const S3_SUMMARY_PREFIX: &str = "Amazon S3 version id: ";

/// The name the harness's source stage gives its action.
const SOURCE_ACTION: &str = "Src";

/// One row of the table below: an action of the stopped execution and what its detail must
/// report.
struct Row {
    case: &'static str,
    action: &'static str,
    status: &'static str,
    /// The members its `input` carries, by name.
    input_members: &'static [&'static str],
    /// The members its `output` carries, by name.
    output_members: &'static [&'static str],
    /// The names of the variables its run published.
    variables: &'static [&'static str],
    /// How many artifacts its work produced.
    produced: usize,
}

/// The two actions the stopped execution reached.
///
/// Source: `ActionExecutionInput` and `ActionExecutionOutput`
/// (`smithy_query query="shape" shape="ActionExecutionInput"`,
/// `shape="ActionExecutionOutput"`) — the members a detail may carry — read against what
/// each of these runs holds: the source action produced an artifact and the variables an
/// Amazon S3 source publishes, the approval produced neither, and neither declares a
/// `roleArn` of its own.
const ROWS: &[Row] = &[
    Row {
        case: "the source action, which had finished its work when the stop arrived",
        action: SOURCE_ACTION,
        status: "Succeeded",
        input_members: &[
            "actionTypeId",
            "configuration",
            "resolvedConfiguration",
            "region",
            "inputArtifacts",
            "namespace",
        ],
        output_members: &["outputArtifacts", "executionResult", "outputVariables"],
        variables: &["BucketName", "ETag", "ObjectKey", "VersionId"],
        produced: 1,
    },
    Row {
        case: "the approval the stop abandoned, which declares no role either",
        action: GATE_ACTION,
        status: "Abandoned",
        input_members: &[
            "actionTypeId",
            "configuration",
            "resolvedConfiguration",
            "region",
            "inputArtifacts",
        ],
        // Nothing performed the approval, so it has no external result to state: its
        // output is the two collections its run produced nothing into.
        output_members: &["outputArtifacts", "outputVariables"],
        variables: &[],
        produced: 0,
    },
];

/// The member names one structure of a reported detail carries.
fn members(detail: &Value, member: &str, case: &str) -> Vec<String> {
    let mut names: Vec<String> = detail[member]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: {member} is a structure, got {detail}"))
        .keys()
        .cloned()
        .collect();
    names.sort();
    names
}

/// The same list as a row writes it.
fn wanted(names: &[&str]) -> Vec<String> {
    let mut sorted: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    sorted.sort();
    sorted
}

/// RULE: a stop leaves every member each run of the stopped execution holds reported.
#[tokio::test]
async fn a_stopped_executions_history_reports_what_each_of_its_runs_holds() {
    let emulator = Emulator::new();
    emulator.bucket(&artifact_bucket(PIPELINE)).await;
    emulator.bucket(SOURCE_BUCKET).await;
    let version = emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, b"the stopped bytes")
        .await
        .unwrap_or_else(|| panic!("a versioned bucket reports the version it wrote"));
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                PIPELINE,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                    {
                        "name": GATE_STAGE,
                        "actions": [{
                            "name": GATE_ACTION,
                            "actionTypeId": {
                                "category": "Approval",
                                "owner": "AWS",
                                "provider": "Manual",
                                "version": "1",
                            },
                            "configuration": {"CustomData": APPROVAL_MESSAGE},
                        }],
                    },
                ]),
                None,
            ),
        )
        .await;
    let execution = creation_run(&emulator, PIPELINE).await;

    // The approval holds the stage open, which is the state the stop is taken in: the wait
    // is for that CONDITION rather than for a span of the clock.
    let deadline = Instant::now() + WAIT;
    loop {
        let state = emulator
            .ok("GetPipelineState", &json!({"name": PIPELINE}))
            .await;
        let pending = state["stageStates"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|stage| stage["actionStates"].as_array().into_iter().flatten())
            .any(|action| {
                action["actionName"] == json!(GATE_ACTION)
                    && action["latestExecution"]["status"] == json!("InProgress")
            });
        assert!(
            pending || Instant::now() < deadline,
            "the approval must be reached and hold its stage, got {state}"
        );
        if pending {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    emulator
        .ok(
            "StopPipelineExecution",
            &json!({
                "pipelineName": PIPELINE,
                "pipelineExecutionId": execution,
                "abandon": true,
                "reason": "the release was called off",
            }),
        )
        .await;

    let page = emulator
        .ok(
            "ListActionExecutions",
            &json!({"pipelineName": PIPELINE, "filter": {"pipelineExecutionId": execution}}),
        )
        .await;
    let reported = page["actionExecutionDetails"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("a listing reports actionExecutionDetails, got {page}"));

    for row in ROWS {
        let detail = reported
            .iter()
            .find(|detail| detail["actionName"] == json!(row.action))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the run of {} is reported, got {page}",
                    row.case, row.action
                )
            });
        assert_eq!(
            detail["status"],
            json!(row.status),
            "case {:?}: unexpected status, got {detail}",
            row.case
        );
        assert_eq!(
            members(detail, "input", row.case),
            wanted(row.input_members),
            "case {:?}: expected exactly these input members, got {detail}",
            row.case
        );
        assert_eq!(
            members(detail, "output", row.case),
            wanted(row.output_members),
            "case {:?}: expected exactly these output members, got {detail}",
            row.case
        );
        assert_eq!(
            members(&detail["output"], "outputVariables", row.case),
            wanted(row.variables),
            "case {:?}: expected exactly these output variables, got {detail}",
            row.case
        );
        let produced = detail["output"]["outputArtifacts"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: outputArtifacts is a list either way, got {detail}",
                    row.case
                )
            });
        assert_eq!(
            produced.len(),
            row.produced,
            "case {:?}: expected {} produced artifact(s), got {detail}",
            row.case,
            row.produced
        );
    }

    // What the source action's work actually resolved to: the object version it picked up
    // is the provider's external run id and the version its summary names, the variables it
    // published name that same version, and the artifact it wrote is in the pipeline's
    // artifact store under that artifact's own name.
    let source = reported
        .iter()
        .find(|detail| detail["actionName"] == json!(SOURCE_ACTION))
        .unwrap_or_else(|| panic!("the source action's run is reported, got {page}"));
    let result = &source["output"]["executionResult"];
    assert_eq!(
        (
            result["externalExecutionId"].clone(),
            result["externalExecutionSummary"].clone(),
            source["output"]["outputVariables"]["VersionId"].clone(),
        ),
        (
            json!(version),
            json!(format!("{S3_SUMMARY_PREFIX}{version}")),
            json!(version),
        ),
        "the source action reports the object version it delivered, got {source}"
    );
    let location = &source["output"]["outputArtifacts"][0]["s3location"];
    assert_eq!(
        (
            source["output"]["outputArtifacts"][0]["name"].clone(),
            location["bucket"].clone(),
        ),
        (json!(ARTIFACT), json!(artifact_bucket(PIPELINE))),
        "the produced artifact is reported in the pipeline's artifact store, got {source}"
    );
    assert!(
        location["key"]
            .as_str()
            .is_some_and(|key| key.starts_with(&format!("{PIPELINE}/{ARTIFACT}/"))),
        "the produced artifact is reported under the artifact store's layout, got {source}"
    );
    // ... and that location is backed by the object the run WROTE: the key a client reads
    // out of a stopped run's history is the one the artifact store holds the artifact
    // under, rather than a location nothing was written to.
    let key = location["key"]
        .as_str()
        .unwrap_or_else(|| panic!("the location names a key, got {source}"))
        .to_string();
    let (status, _) = emulator.head_object(&artifact_bucket(PIPELINE), &key).await;
    assert_eq!(
        status, 200,
        "the reported key {key:?} names the object the run wrote into \
         {:?}, got HTTP {status}",
        artifact_bucket(PIPELINE)
    );
}
