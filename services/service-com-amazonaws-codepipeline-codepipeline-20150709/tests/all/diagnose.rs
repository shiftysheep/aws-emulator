// SPDX-License-Identifier: CC0-1.0

//! How an execution ENTERS a stage, and what a start that follows another one does to the
//! run already at that stage's boundary — end to end over the wire the service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: `PipelineExecution$status` documents `Superseded` as "while this
//! pipeline execution was waiting for the next stage to be completed, a newer pipeline
//! execution advanced and continued through the pipeline instead", and a run is waiting at
//! a boundary for as long as it has not ENTERED the stage beyond it — a stage runs one run
//! at a time, so a run that is not inside a stage holds it against nobody. So of the runs
//! that have caught up at one boundary, the newest is the one that goes on and every older
//! one there is superseded, whatever closed that boundary. A run that is INSIDE a stage,
//! the stage its own start admitted it into included, is never superseded; only `QUEUED` and
//! `PARALLEL` supersede nothing at all (`PipelineDeclaration$executionMode`).
//! `tests/all/execution_entry_turn_taking.rs` covers the superseding half at the pipeline's
//! first boundary.
//!
//! The rows span exactly what the rule generalises over: the three `ExecutionMode` values —
//! against the two runs every one of these pipelines has, the one its creation started
//! (`TriggerType` `CreatePipeline`) and the one the test starts right after it.
//!
//! The harness comes from `tests/all/execution_engine.rs`, so these pipelines run their
//! real actions through the emulated S3 service and every assertion goes through the
//! router.

use serde_json::json;

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, status_of,
    wait_for_terminal, Emulator,
};
use crate::worker_driven_runs_and_stops::wait_for_status;

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "entry-source";

/// The source object's key.
const SOURCE_KEY: &str = "source.zip";

/// The bucket the deploy action delivers into.
const DEPLOY_BUCKET: &str = "entry-deploy";

/// The artifact the source action produces.
const ARTIFACT: &str = "SourceArtifact";

/// The bytes the source object carries.
const PAYLOAD: &[u8] = b"the entry bytes";

/// The stage whose inbound transition every row holds closed, so both runs of the pipeline
/// catch up at ONE boundary rather than at whichever one the host's speed decides.
const HELD_STAGE: &str = "Deploy";

/// RULE: of the runs that have caught up at a boundary closed to them, the newest is the one
/// that continues through the pipeline and every older one there is superseded — so the run
/// the creation started, held at the closed boundary with its source stage behind it, gives
/// up its turn to the run started after it, which runs the pipeline to the end once the
/// boundary is released; only in `QUEUED` and `PARALLEL` mode does the earlier run keep its
/// turn and both reach `Succeeded`.
#[tokio::test]
async fn a_following_start_takes_a_boundary_the_run_before_it_has_not_crossed() {
    // (case, the executionMode declared, the status the run the CREATION started reaches,
    //  the status the following start reaches)
    let rows: Vec<(&str, Option<&str>, &str, &str)> = vec![
        (
            // "The default mode is SUPERSEDED" (`PipelineDeclaration$executionMode`), so
            // a declaration stating none is the same row as the one that states it.
            "the default mode",
            None,
            "Superseded",
            "Succeeded",
        ),
        ("SUPERSEDED", Some("SUPERSEDED"), "Superseded", "Succeeded"),
        ("QUEUED", Some("QUEUED"), "Succeeded", "Succeeded"),
        ("PARALLEL", Some("PARALLEL"), "Succeeded", "Succeeded"),
    ];

    for (row, (case, mode, created_run_status, started_run_status)) in
        rows.into_iter().enumerate()
    {
        let emulator = Emulator::new();
        let pipeline = format!("entry-{row}");
        emulator.bucket(&artifact_bucket(&pipeline)).await;
        emulator.bucket(SOURCE_BUCKET).await;
        emulator.bucket(DEPLOY_BUCKET).await;
        emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
        let delivered = format!("{pipeline}.zip");
        emulator
            .ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    json!([
                        source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                        deploy_stage(HELD_STAGE, ARTIFACT, DEPLOY_BUCKET, &delivered, false),
                    ]),
                    mode,
                ),
            )
            .await;
        emulator
            .ok(
                "DisableStageTransition",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": HELD_STAGE,
                    "transitionType": "Inbound",
                    "reason": "holding the boundary the two runs meet at",
                }),
            )
            .await;
        // Creating a pipeline runs it once; this start follows it, runs the source stage
        // behind it and catches up with it at the closed boundary.
        let created = creation_run(&emulator, &pipeline).await;
        let started = emulator
            .ok("StartPipelineExecution", &json!({"name": pipeline}))
            .await["pipelineExecutionId"]
            .as_str()
            .expect("the start reports an execution id")
            .to_string();
        // The run that gives up its turn does so at the CLOSED boundary, so the row waits
        // for that to be observable before releasing it: the overtaking is a step the clock
        // owes, not a span of time, and releasing the boundary before it has happened would
        // leave the turn to how fast the host runs. A mode that supersedes nothing has
        // nothing to wait for — both runs are held there and both go on.
        if created_run_status == "Superseded" {
            wait_for_status(&emulator, &pipeline, &created, created_run_status, case).await;
        }
        emulator
            .ok(
                "EnableStageTransition",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": HELD_STAGE,
                    "transitionType": "Inbound",
                }),
            )
            .await;

        let answer = wait_for_terminal(&emulator, &pipeline, &started).await;
        assert_eq!(
            answer["pipelineExecution"]["status"],
            json!(started_run_status),
            "case {case:?}: expected the started run to reach {started_run_status}, got \
             {answer}"
        );
        let answer = wait_for_terminal(&emulator, &pipeline, &created).await;
        assert_eq!(
            answer["pipelineExecution"]["status"],
            json!(created_run_status),
            "case {case:?}: expected the run the creation started to reach \
             {created_run_status}, got {answer}"
        );
        // Whatever took the stage ran it to the end: the artifact is delivered.
        let (status, bytes) = emulator.get_object(DEPLOY_BUCKET, &delivered).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the run that took the stage delivers, got {status}"
        );
        assert_eq!(
            bytes, PAYLOAD,
            "case {case:?}: the delivered bytes must be the source bytes"
        );
    }
}

/// RULE, at the other end of the same span: a run that has CROSSED into a stage, and one
/// that has already finished, are not superseded either — a start that arrives after it
/// runs on its own, so both reach `Succeeded`.
#[tokio::test]
async fn a_run_that_has_entered_the_stage_is_not_superseded() {
    let emulator = Emulator::new();
    let pipeline = "entry-entered";
    emulator.bucket(&artifact_bucket(pipeline)).await;
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(DEPLOY_BUCKET).await;
    emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                    deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, "entered.zip", false),
                ]),
                Some("SUPERSEDED"),
            ),
        )
        .await;
    // The run the creation started is let past the boundary and carried to its own
    // terminal status BEFORE anything else starts, so no start ever catches it waiting.
    let created = creation_run(&emulator, pipeline).await;
    wait_for_terminal(&emulator, pipeline, &created).await;
    assert_eq!(
        status_of(&emulator, pipeline, &created).await,
        "Succeeded",
        "the run the creation started runs when nothing catches it at the boundary"
    );

    let started = emulator
        .ok("StartPipelineExecution", &json!({"name": pipeline}))
        .await["pipelineExecutionId"]
        .as_str()
        .expect("the start reports an execution id")
        .to_string();
    let answer = wait_for_terminal(&emulator, pipeline, &started).await;
    assert_eq!(
        answer["pipelineExecution"]["status"],
        json!("Succeeded"),
        "a start that follows a finished run runs on its own, got {answer}"
    );
    assert_eq!(
        status_of(&emulator, pipeline, &created).await,
        "Succeeded",
        "the earlier run keeps the status it reached"
    );
}
