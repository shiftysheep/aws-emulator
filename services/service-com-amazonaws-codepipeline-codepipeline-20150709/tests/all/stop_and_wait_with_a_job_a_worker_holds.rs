// SPDX-License-Identifier: CC0-1.0

//! What a stop-and-WAIT does to a run whose only action in flight is a job handed to a job
//! worker outside this service — end to end over the wire this service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: `StopPipelineExecution` stops a run "by completing in-progress
//! actions without starting subsequent actions", and "after all in-progress actions are
//! completed or abandoned, the pipeline execution is in a Stopped state" — so a stop-and-wait
//! waits out exactly the actions THIS service carries to completion. An action whose work was
//! handed over to a worker outside it is not one of those: `PollForJobs` "is valid only for
//! action types with "Custom" in the owner field", so a `Custom`-owned action's job belongs to
//! the account's own worker, which reports its outcome back whenever it likes or never. Such a
//! run has nothing left for the service to complete, so it settles at `Stopped` with that
//! action abandoned, and a stop addressed at it afterwards is the not-stoppable refusal —
//! HTTP 400 `PipelineExecutionNotStoppableException`, whose sentence states that the run
//! cannot be stopped now, with the `pipelineExecutionId` and the `pipelineName` taken from the
//! request — rather than the `DuplicatedStopRequestException` of a run that is genuinely still
//! settling. The other half of that rule, a run whose in-flight action is one the service
//! itself holds the request for (a manual approval), is pinned by
//! `tests/all/stop_and_wait_on_a_stopping_run.rs`: that run stays `Stopping` and a repeated
//! stop-and-wait IS the duplicated request.
//!
//! The rows span what the rule generalises over: how far the worker got with the job (nobody
//! polled for it, a worker was handed it, a worker acknowledged it) and where the custom
//! action sits in the pipeline (its source action, or a build action behind an Amazon S3
//! source stage).
//!
//! The harness is the execution plane's own (`tests/all/execution_engine.rs`) plus the
//! custom-action helpers `tests/all/worker_driven_runs_and_stops.rs` publishes, so these
//! pipelines run their real actions through the emulated S3 service and every assertion goes
//! through the router.

use std::time::Instant;

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, source_stage, status_of, Emulator, WAIT,
};
use crate::worker_driven_runs_and_stops::{
    action_statuses, not_stoppable_message, stop, BUILD_ACTION, BUILD_STAGE, POLL,
};

/// The bucket the source object of the build-shaped pipelines lives in.
const SOURCE_BUCKET: &str = "stop-handed-over-source";

/// That object's key.
const SOURCE_KEY: &str = "source.zip";

/// The artifact a source action produces.
const ARTIFACT: &str = "SourceOutput";

/// Where the custom action whose job a worker holds sits in the pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// The pipeline's SOURCE action is the `Custom`-owned one, so the run's first action is
    /// already the one waiting for a worker, and the stage after it is a manual approval the
    /// run never reaches.
    CustomSource,
    /// An Amazon S3 source stage the service runs itself, then a `Custom`-owned build action:
    /// the run has a finished stage behind it when the stop arrives.
    CustomBuild,
}

/// How far the worker got with the job of the run the stop is addressed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Worker {
    /// The job is waiting: no worker has polled for it.
    NeverPolled,
    /// A worker was handed the job and holds a nonce for it.
    Polled,
    /// A worker acknowledged the job, so the job is in progress with it.
    Acknowledged,
}

/// The `actionTypeId` of the custom action one row declares.
fn action_type(shape: Shape, provider: &str) -> Value {
    let category = match shape {
        Shape::CustomSource => "Source",
        Shape::CustomBuild => "Build",
    };
    json!({"category": category, "owner": "Custom", "provider": provider, "version": "1"})
}

/// The stage and action the custom action of one row is declared as.
fn custom_action_names(shape: Shape) -> (&'static str, &'static str) {
    match shape {
        Shape::CustomSource => ("Source", "Src"),
        Shape::CustomBuild => (BUILD_STAGE, BUILD_ACTION),
    }
}

/// Create the pipeline one row runs, and answer the id of the run its creation started.
async fn create_pipeline(
    emulator: &Emulator,
    pipeline: &str,
    provider: &str,
    shape: Shape,
) -> String {
    match shape {
        Shape::CustomSource => {
            emulator.bucket(&artifact_bucket(pipeline)).await;
            emulator
                .ok(
                    "CreateCustomActionType",
                    &json!({
                        "category": "Source",
                        "provider": provider,
                        "version": "1",
                        "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 0},
                        "outputArtifactDetails": {"minimumCount": 1, "maximumCount": 1},
                    }),
                )
                .await;
            emulator
                .ok(
                    "CreatePipeline",
                    &declaration(
                        pipeline,
                        json!([
                            {
                                "name": "Source",
                                "actions": [{
                                    "name": "Src",
                                    "actionTypeId": action_type(shape, provider),
                                    "outputArtifacts": [{"name": ARTIFACT}],
                                }],
                            },
                            {
                                "name": "Approve",
                                "actions": [{
                                    "name": "Approve",
                                    "actionTypeId": {
                                        "category": "Approval",
                                        "owner": "AWS",
                                        "provider": "Manual",
                                        "version": "1",
                                    },
                                }],
                            },
                        ]),
                        None,
                    ),
                )
                .await;
        }
        Shape::CustomBuild => {
            emulator.bucket(&artifact_bucket(pipeline)).await;
            emulator.bucket(SOURCE_BUCKET).await;
            emulator
                .put_object(SOURCE_BUCKET, SOURCE_KEY, b"the bytes a worker was handed")
                .await;
            emulator
                .ok(
                    "CreateCustomActionType",
                    &json!({
                        "category": "Build",
                        "provider": provider,
                        "version": "1",
                        "inputArtifactDetails": {"minimumCount": 1, "maximumCount": 1},
                        "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 0},
                    }),
                )
                .await;
            emulator
                .ok(
                    "CreatePipeline",
                    &declaration(
                        pipeline,
                        json!([
                            source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                            {
                                "name": BUILD_STAGE,
                                "actions": [{
                                    "name": BUILD_ACTION,
                                    "actionTypeId": action_type(shape, provider),
                                    "inputArtifacts": [{"name": ARTIFACT}],
                                    "runOrder": 1,
                                }],
                            },
                        ]),
                        None,
                    ),
                )
                .await;
        }
    }
    creation_run(emulator, pipeline).await
}

/// Poll until `execution`'s run of `action` in `stage` is `InProgress`, which is the run
/// having reached it and queued the job for a worker.
///
/// The wait is for the CONDITION with a generous deadline: reaching an action is a step the
/// clock owes, so nothing here waits for a span of time.
async fn wait_until_the_job_is_queued(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    stage: &str,
    case: &str,
) {
    let deadline = Instant::now() + WAIT;
    loop {
        let reported = action_statuses(emulator, pipeline, execution, stage).await;
        if reported.iter().any(|status| status == "InProgress") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the custom action was never reached, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Poll `PollForJobs` for `action_type` until a job is handed out, and answer it.
async fn poll_for_job(emulator: &Emulator, action_type: &Value, case: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let answer = emulator
            .ok("PollForJobs", &json!({"actionTypeId": action_type}))
            .await;
        if let Some(job) = answer["jobs"].as_array().and_then(|jobs| jobs.first()) {
            return job.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no job reached a worker, last answer {answer}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Poll `GetPipelineExecution` until `execution` reports `expected`.
///
/// The wait is for the CONDITION with a generous deadline, like every other wait here.
async fn wait_for_status(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    expected: &str,
    case: &str,
) {
    let deadline = Instant::now() + WAIT;
    let mut last = String::new();
    while Instant::now() < deadline {
        last = status_of(emulator, pipeline, execution).await;
        if last == expected {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
    panic!("case {case:?}: expected {execution} to report {expected}, got {last:?}");
}

/// RULE: a stop-and-wait against a run whose only action in flight is a job a worker outside
/// this service holds settles that run to `Stopped` with the action abandoned — there is
/// nothing left for the service to complete — so the stop that follows it is refused
/// `PipelineExecutionNotStoppableException` with AWS's statement, not the duplicated-stop
/// refusal, and the run keeps the terminal status it reached.
#[tokio::test]
async fn a_stop_and_wait_settles_a_run_whose_job_a_worker_holds() {
    // (case, where the custom action sits, how far the worker got with its job)
    let rows: Vec<(&str, Shape, Worker)> = vec![
        (
            "the source action's job, which nobody polled for",
            Shape::CustomSource,
            Worker::NeverPolled,
        ),
        (
            "the source action's job, handed to a worker",
            Shape::CustomSource,
            Worker::Polled,
        ),
        (
            "the source action's job, acknowledged by a worker",
            Shape::CustomSource,
            Worker::Acknowledged,
        ),
        (
            "a build action's job, acknowledged by a worker",
            Shape::CustomBuild,
            Worker::Acknowledged,
        ),
        (
            "a build action's job, which nobody polled for",
            Shape::CustomBuild,
            Worker::NeverPolled,
        ),
    ];

    for (row, (case, shape, worker)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("stop-handed-{row}");
        let provider = format!("HandedOver{row}");
        let execution = create_pipeline(&emulator, &pipeline, &provider, shape).await;
        let (stage, action) = custom_action_names(shape);

        // The run reaches the custom action and queues its job: from here on the only thing
        // in flight is work a party outside this service would have to report on.
        wait_until_the_job_is_queued(&emulator, &pipeline, &execution, stage, case).await;
        if worker != Worker::NeverPolled {
            let job = poll_for_job(&emulator, &action_type(shape, &provider), case).await;
            if worker == Worker::Acknowledged {
                let job_id = job["id"].as_str().unwrap_or_default().to_string();
                let nonce = job["nonce"].as_str().unwrap_or_default().to_string();
                emulator
                    .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
                    .await;
            }
        }
        assert!(
            action_statuses(&emulator, &pipeline, &execution, stage)
                .await
                .iter()
                .any(|status| status == "InProgress"),
            "case {case:?}: the action whose job the worker holds is in progress"
        );

        // The stop-and-wait is accepted: the run IS in progress when it arrives.
        let (status, code, message, body) =
            stop(&emulator, &pipeline, &execution, false, "first stop").await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (200, "", ""),
            "case {case:?}: a run in progress is stoppable, got {body}"
        );

        // The stop that follows it, with no intervening read, lands on a run the first one
        // already settled: there is no action execution in progress to stop, which is the
        // not-stoppable refusal rather than the duplicated-stop one.
        let (status, code, message, body) =
            stop(&emulator, &pipeline, &execution, false, "second stop").await;
        assert_eq!(
            (status, code.as_str()),
            (400, "PipelineExecutionNotStoppableException"),
            "case {case:?}: a run the stop already settled is not stoppable, got {body}"
        );
        assert_eq!(
            message,
            not_stoppable_message(&execution, &pipeline),
            "case {case:?}: the refusal carries AWS's statement"
        );

        // And the run really is `Stopped`, with the action whose job the worker held left
        // running nowhere.
        wait_for_status(&emulator, &pipeline, &execution, "Stopped", case).await;
        let reported = action_statuses(&emulator, &pipeline, &execution, stage).await;
        assert!(
            !reported.is_empty() && reported.iter().all(|status| status != "InProgress"),
            "case {case:?}: a stopped run has no action still running, got {reported:?}"
        );
        assert!(
            reported.iter().any(|status| status == "Abandoned"),
            "case {case:?}: the action {action} the stop could not complete is abandoned, \
             got {reported:?}"
        );

        // An abandoning stop of the settled run is refused the same way: whichever way it is
        // asked for, a run that is no longer in progress cannot be stopped and keeps what it
        // reached.
        let (status, code, _, body) =
            stop(&emulator, &pipeline, &execution, true, "third stop").await;
        assert_eq!(
            (status, code.as_str()),
            (400, "PipelineExecutionNotStoppableException"),
            "case {case:?}: abandoning a settled run is refused too, got {body}"
        );
        assert_eq!(
            status_of(&emulator, &pipeline, &execution).await,
            "Stopped",
            "case {case:?}: the refused stops changed nothing"
        );
    }
}
