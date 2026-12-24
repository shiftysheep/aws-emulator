// SPDX-License-Identifier: CC0-1.0

//! WHAT an action execution reports as its `output`, over the wire the service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: `ActionExecutionDetail$output` targets `ActionExecutionOutput
//! {outputArtifacts: ArtifactDetailList, executionResult: ActionExecutionResult,
//! outputVariables: OutputVariablesMap}`
//! (`smithy_query query="shape" shape="ActionExecutionOutput"`), and it is the record of
//! what the action's run has PRODUCED — so it belongs to every action execution a reader
//! can see, whatever that run has done so far:
//!
//! * `outputArtifacts` and `outputVariables` are collections of what the run produced, so
//!   they are PRESENT and EMPTY while it has produced nothing (a client polling an action
//!   may iterate them without first telling an action that produced nothing from one whose
//!   output member is absent), and carry what it wrote once it has;
//! * `executionResult` states the run the work was performed as, so it is reported only
//!   once something has been reported for that run — an id, the provider's summary, or the
//!   details of a failure — and is absent for a run nothing has reported anything about.
//!
//! The rows differ along what the rule generalises over: the category and owner of the
//! action (an `AWS`/`Manual` approval waiting on a human, a `Custom` action waiting for its
//! worker, an `AWS`/`S3` source action), whether the action DECLARES an output artifact at
//! all, and the outcome its run reached (still running, abandoned, succeeded, failed).
//!
//! The harness is `tests/all/execution_engine.rs`'s, because an artifact is only produced
//! when the action's real work runs against the emulated Amazon S3 service, and every
//! assertion goes through the router — which is also what lets the produced artifact be
//! read back out of the artifact store at the very key the record publishes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, Emulator, WAIT,
};

/// The bucket every row's source object lives in.
const SOURCE_BUCKET: &str = "output-record-source";

/// The key of that object.
const SOURCE_KEY: &str = "source.zip";

/// The bytes that object carries, which are the bytes a delivered artifact holds.
const SOURCE_BYTES: &[u8] = b"the source bytes";

/// The bucket the deploy stage of a row that needs a second stage delivers to.
const DELIVERY_BUCKET: &str = "output-record-delivery";

/// The output artifact each row's source action produces.
const ARTIFACT: &str = "Bundle";

/// The name the harness's source stage gives its action.
const SOURCE_ACTION: &str = "Src";

/// The fixed words the Amazon S3 source provider's summary for an action execution begins
/// with, before the version of the object it delivered
/// (`ActionExecutionResult$externalExecutionSummary` is "the action provider's summary for
/// the action execution").
const S3_SUMMARY_PREFIX: &str = "Amazon S3 version id: ";

/// The variables an Amazon S3 source action publishes, by name (CodePipeline's variables
/// reference for the Amazon S3 source action: `BucketName`, `ETag`, `ObjectKey`,
/// `VersionId`).
const S3_SOURCE_VARIABLES: &[&str] = &["BucketName", "ETag", "ObjectKey", "VersionId"];

/// The `output` record an action that has produced nothing reports: both collections,
/// empty, and no result.
fn produced_nothing() -> Value {
    json!({"outputArtifacts": [], "outputVariables": {}})
}

/// A manual approval stage: an action of category `Approval`, owner `AWS`, provider
/// `Manual`, which declares no output artifact and waits for a human.
fn approval_stage(stage: &str, action: &str) -> Value {
    json!({
        "name": stage,
        "actions": [{
            "name": action,
            "actionTypeId": {
                "category": "Approval", "owner": "AWS", "provider": "Manual", "version": "1"
            },
            "configuration": {"CustomData": "Approve the release candidate"},
        }],
    })
}

/// A stage holding one action of a `Custom` action type, which consumes [`ARTIFACT`] and
/// declares an output artifact of its own: the execution dispatches it as a job and the
/// action waits for the worker that polls for it.
fn custom_stage(stage: &str, action: &str, provider: &str, output: &str) -> Value {
    json!({
        "name": stage,
        "actions": [{
            "name": action,
            "actionTypeId": {
                "category": "Build", "owner": "Custom", "provider": provider, "version": "1"
            },
            "inputArtifacts": [{"name": ARTIFACT}],
            "outputArtifacts": [{"name": output}],
        }],
    })
}

/// The action execution of `action` in `execution`, or `None` while the execution has not
/// reached that action.
async fn detail_of(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    action: &str,
) -> Option<Value> {
    let page = emulator
        .ok(
            "ListActionExecutions",
            &json!({"pipelineName": pipeline, "filter": {"pipelineExecutionId": execution}}),
        )
        .await;
    page["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(action))
        .cloned()
}

/// Poll the listing until the run of `action` reports `status`, answering its detail.
///
/// The wait is for that CONDITION — the status the execution plane's own steps bring the
/// run to — rather than for a span of the clock.
async fn detail_at(
    emulator: &Emulator,
    case: &str,
    pipeline: &str,
    execution: &str,
    action: &str,
    status: &str,
) -> Value {
    let deadline = Instant::now() + WAIT;
    let mut last = None;
    loop {
        last = detail_of(emulator, pipeline, execution, action)
            .await
            .or(last);
        if let Some(detail) = last
            .as_ref()
            .filter(|detail| detail["status"] == json!(status))
        {
            return detail.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run of {action} never reached {status:?} within {WAIT:?}, last \
             was {last:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Create the pipeline `name` with `stages` and answer the id of the execution its
/// creation started.
async fn run(emulator: &Emulator, name: &str, stages: Value) -> String {
    emulator.bucket(&artifact_bucket(name)).await;
    emulator
        .ok("CreatePipeline", &declaration(name, stages, None))
        .await;
    creation_run(emulator, name).await
}

/// RULE: an action execution whose run has produced nothing reports both output
/// collections, empty, and no `executionResult`.
///
/// The rows differ in the kind of action that produced nothing (an approval waiting on a
/// human, a `Custom` action waiting for its worker, and an approval a stop abandoned),
/// in whether the action declares an output artifact at all, and in whether its run is
/// still in flight or already terminal.
#[tokio::test]
async fn a_run_that_produced_nothing_reports_empty_output_collections() {
    let emulator = Emulator::new();
    emulator.bucket(SOURCE_BUCKET).await;
    emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, SOURCE_BYTES)
        .await;

    // An approval waiting on a human: it declares no output artifact, and nothing has run
    // it.
    let waiting = "output-record-approval";
    let approval_run = run(
        &emulator,
        waiting,
        json!([
            source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
            approval_stage("Hold", "Signoff"),
        ]),
    )
    .await;

    // An action of a Custom action type, which DECLARES an output artifact and is waiting
    // for the worker that will produce it: declaring one is not producing one.
    let dispatched = "output-record-custom";
    emulator
        .ok(
            "CreateCustomActionType",
            &json!({
                "category": "Build",
                "provider": "OutputRecordWorker",
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
            }),
        )
        .await;
    let custom_run = run(
        &emulator,
        dispatched,
        json!([
            source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
            custom_stage("Build", "Worker", "OutputRecordWorker", "Built"),
        ]),
    )
    .await;

    /// One row: the case, the pipeline, the execution, the action and the
    /// `ActionExecutionStatus` its run reports when it has produced nothing.
    struct Row<'a> {
        case: &'a str,
        pipeline: &'a str,
        execution: &'a str,
        action: &'a str,
        status: &'a str,
    }

    let rows = [
        Row {
            case: "an approval waiting on a human, which declares no output artifact",
            pipeline: waiting,
            execution: &approval_run,
            action: "Signoff",
            status: "InProgress",
        },
        Row {
            case: "a Custom action waiting for its worker, which declares one it has not \
                   written",
            pipeline: dispatched,
            execution: &custom_run,
            action: "Worker",
            status: "InProgress",
        },
    ];

    for row in rows {
        let detail = detail_at(
            &emulator,
            row.case,
            row.pipeline,
            row.execution,
            row.action,
            row.status,
        )
        .await;
        assert_eq!(
            detail["output"],
            produced_nothing(),
            "case {:?}: expected {}, got {detail}",
            row.case,
            produced_nothing()
        );
    }

    // ... and the same holds once such a run is TERMINAL without anything having been
    // reported for it: a stop abandons the approval, which produced nothing either way.
    emulator
        .ok(
            "StopPipelineExecution",
            &json!({
                "pipelineName": waiting,
                "pipelineExecutionId": approval_run,
                "abandon": true,
                "reason": "the release was called off",
            }),
        )
        .await;
    let case = "an approval a stop abandoned, which nothing reported a result for";
    let abandoned = detail_at(
        &emulator,
        case,
        waiting,
        &approval_run,
        "Signoff",
        "Abandoned",
    )
    .await;
    assert_eq!(
        abandoned["output"],
        produced_nothing(),
        "case {case:?}: expected {}, got {abandoned}",
        produced_nothing()
    );
}

/// RULE: once a run HAS produced something, the same record carries it — the artifacts it
/// wrote, the variables it published and the result the provider reported — and a run that
/// only reported a failure carries that result beside the two empty collections.
///
/// The rows differ in the outcome the run reached (`Succeeded` against `Failed`) and so in
/// which members of the record are populated.
#[tokio::test]
async fn a_run_reports_what_it_produced_and_what_it_reported() {
    let emulator = Emulator::new();
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(DELIVERY_BUCKET).await;
    let version = emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, SOURCE_BYTES)
        .await
        .unwrap_or_else(|| panic!("a versioned bucket reports the version it wrote"));

    // A source action that delivered the object it names.
    let delivered = "output-record-delivered";
    let delivered_run = run(
        &emulator,
        delivered,
        json!([
            source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
            deploy_stage("Deploy", ARTIFACT, DELIVERY_BUCKET, "delivered.zip", false),
        ]),
    )
    .await;
    let case = "an Amazon S3 source action that delivered its object";
    let detail = detail_at(
        &emulator,
        case,
        delivered,
        &delivered_run,
        SOURCE_ACTION,
        "Succeeded",
    )
    .await;
    let output = &detail["output"];
    assert_eq!(
        (
            output["executionResult"]["externalExecutionId"].clone(),
            output["executionResult"]["externalExecutionSummary"].clone(),
        ),
        (
            json!(version),
            json!(format!("{S3_SUMMARY_PREFIX}{version}")),
        ),
        "case {case:?}: the result names the object version the run delivered, got {detail}"
    );
    let mut published: Vec<String> = output["outputVariables"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: outputVariables is a map, got {detail}"))
        .keys()
        .cloned()
        .collect();
    published.sort();
    assert_eq!(
        published,
        S3_SOURCE_VARIABLES
            .iter()
            .map(|name| (*name).to_string())
            .collect::<Vec<String>>(),
        "case {case:?}: the run publishes the Amazon S3 source variables, got {detail}"
    );
    assert_eq!(
        (
            output["outputArtifacts"][0]["name"].clone(),
            output["outputArtifacts"][0]["s3location"]["bucket"].clone(),
        ),
        (json!(ARTIFACT), json!(artifact_bucket(delivered))),
        "case {case:?}: the artifact it wrote is reported in the pipeline's artifact store, \
         got {detail}"
    );
    // ... and the key it reports is where the run really WROTE it: the record is a handle
    // on the object in the artifact store, so reading that key out of the bucket the
    // record names answers the bytes the source delivered.
    let key = output["outputArtifacts"][0]["s3location"]["key"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the location names a key, got {detail}"))
        .to_string();
    let (status, bytes) = emulator.get_object(&artifact_bucket(delivered), &key).await;
    assert_eq!(
        (status, bytes.as_slice()),
        (200, SOURCE_BYTES),
        "case {case:?}: the published key names the object the run wrote, got HTTP {status} \
         for {key:?}"
    );

    // ... and a source action whose object is not there: nothing was produced, and what the
    // provider reported about the failure is the result.
    let failed = "output-record-failed";
    let failed_run = run(
        &emulator,
        failed,
        json!([
            source_stage(SOURCE_BUCKET, "absent/object.zip", ARTIFACT),
            deploy_stage("Deploy", ARTIFACT, DELIVERY_BUCKET, "delivered.zip", false),
        ]),
    )
    .await;
    let case = "an Amazon S3 source action whose object the bucket does not hold";
    let detail = detail_at(
        &emulator,
        case,
        failed,
        &failed_run,
        SOURCE_ACTION,
        "Failed",
    )
    .await;
    let output = &detail["output"];
    assert_eq!(
        (
            output["outputArtifacts"].clone(),
            output["outputVariables"].clone(),
        ),
        (json!([]), json!({})),
        "case {case:?}: a run that produced nothing reports both collections empty, got \
         {detail}"
    );
    assert!(
        output["executionResult"]["errorDetails"]["code"]
            .as_str()
            .is_some_and(|code| !code.is_empty()),
        "case {case:?}: the result states the failure the provider classified, got {detail}"
    );
}
