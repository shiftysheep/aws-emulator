// SPDX-License-Identifier: CC0-1.0

//! What a start made while another run is already in flight does to that run — end to end
//! over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: **a run is waiting at a stage boundary for as long as it has not
//! ENTERED the stage beyond it, and the stage a run is ADMITTED into is entered at the
//! instant the pipeline admits it**. `PipelineExecution$status` documents `Superseded` as
//! "while this pipeline execution was waiting for the next stage to be completed, a newer
//! pipeline execution advanced and continued through the pipeline instead", and a stage runs
//! ONE run at a time — so a start that follows another run waits BEHIND it, that run keeps
//! the stage its own start put it in and runs it, and only where the runs catch up with one
//! another outside a stage does the newest of them take the turn and leave every older one
//! there `Superseded`. The run the pipeline's creation started therefore records the source
//! stage it really ran even though a start made in the very next call goes on through the
//! pipeline instead of it, and no run it overtook ever enters the stage they were held out
//! of.
//!
//! That is the shape a client produces with `DisableStageTransition`: it creates a pipeline,
//! starts a run of it, lets every run in flight finish the stage before the held boundary,
//! and then re-enables the transition to admit the run that kept the turn — whose custom
//! action's job a worker drives, with `PutJobSuccessResult`, to the terminal `Succeeded`,
//! where a stop is refused HTTP 400 `PipelineExecutionNotStoppableException` with the
//! `pipelineExecutionId` and the `pipelineName` the request gave, and the run keeps that
//! status.
//!
//! The rows span what the rule generalises over: how soon the start follows the run before it
//! (in the next call, or once that run has its source stage behind it) and how many runs are
//! started behind it. The pipeline, the custom action type and the waits are
//! `tests/all/worker_driven_runs_and_stops.rs`'s.

use serde_json::json;

use crate::execution_engine::{creation_run, status_of, Emulator};
use crate::worker_driven_runs_and_stops::{
    action_statuses, create_pipeline, not_stoppable_message, poll_for_job, stage_succeeded, start,
    stop, transition, wait_for_status, wait_until_every_run_has_run_its_source_stage,
    wait_until_the_build_action_is_in_progress, BUILD_STAGE,
};

/// When the start that follows the pipeline's creation run is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartedAt {
    /// In the next call, while the run the creation started is inside the stage that start
    /// admitted it into and has run nothing yet.
    Once,
    /// Once the run before it has its source stage behind it and is waiting at the held
    /// boundary.
    AfterTheSourceStage,
}

/// RULE: a start made behind a run already in flight waits for it — that run keeps the stage
/// it was admitted into and runs it — and of the runs that then catch up at the boundary held
/// closed, the newest takes the turn while every older one there is superseded, each having
/// recorded the stages it ran. Releasing the hold admits the run that kept the turn, whose
/// job a worker drives to `Succeeded`, and a stop addressed at it afterwards is refused with
/// AWS's statement and changes nothing.
#[tokio::test]
async fn a_start_waits_behind_a_run_and_overtakes_it_at_the_boundary_it_has_not_crossed() {
    // (case, when each start is made, how many starts are made behind the creation's run)
    let rows: Vec<(&str, StartedAt, usize)> = vec![
        (
            "one start made in the call after the pipeline's creation",
            StartedAt::Once,
            1,
        ),
        (
            "one start made once the run before it has run its source stage",
            StartedAt::AfterTheSourceStage,
            1,
        ),
        (
            "two starts made in the calls after the pipeline's creation",
            StartedAt::Once,
            2,
        ),
    ];

    for (row, (case, started_at, starts)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("behind-{row}");
        let provider = format!("BehindBuilder{row}");
        create_pipeline(&emulator, &pipeline, &provider).await;
        // Held before any run can reach it, so the turn at that boundary is decided by the
        // rule rather than by how fast the host runs.
        transition(&emulator, &pipeline, false).await;

        let mut runs = vec![creation_run(&emulator, &pipeline).await];
        for _ in 0..starts {
            if started_at == StartedAt::AfterTheSourceStage {
                wait_until_every_run_has_run_its_source_stage(&emulator, &pipeline, &runs, case)
                    .await;
            }
            runs.push(start(&emulator, &pipeline).await);
        }

        // The run the creation started and the NEWEST run behind it are the ones the
        // pipeline admits, and each of them runs the stage it was admitted into: a start made
        // in the very next call waits behind the run already inside that stage instead of
        // taking it from it.
        let driver = runs
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: the pipeline has runs"))
            .clone();
        let admitted = [runs[0].clone(), driver.clone()];
        wait_until_every_run_has_run_its_source_stage(&emulator, &pipeline, &admitted, case).await;

        // A start the pipeline never admitted — one a newer start caught at the entry
        // boundary — gives up its turn there, and so does the run that was overtaken at the
        // held boundary: every run but the newest is superseded, and none of them entered the
        // stage they were held out of. Waiting for that HERE, before the hold is released, is
        // what keeps the turn from being decided by how fast the host runs.
        for overtaken in runs.iter().filter(|run| **run != driver) {
            wait_for_status(&emulator, &pipeline, overtaken, "Superseded", case).await;
            let reported = action_statuses(&emulator, &pipeline, overtaken, BUILD_STAGE).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: the run {overtaken} never entered the stage it was held out \
                 of, got {reported:?}"
            );
        }
        // And the run the creation started, which the start behind it did not displace, keeps
        // the stage it ran.
        assert!(
            stage_succeeded(&emulator, &pipeline, &runs[0], "Source").await,
            "case {case:?}: the overtaken run keeps the stage it ran, got {:?}",
            action_statuses(&emulator, &pipeline, &runs[0], "Source").await
        );

        // Releasing the boundary admits the run that kept the turn, so it is that run that
        // enters the custom action's stage and that run's job a worker is handed.
        transition(&emulator, &pipeline, true).await;
        wait_until_the_build_action_is_in_progress(&emulator, &pipeline, &driver, case).await;
        let job = poll_for_job(&emulator, &provider, case).await;
        assert_eq!(
            job["data"]["pipelineContext"]["pipelineExecutionId"],
            json!(driver),
            "case {case:?}: the job belongs to the run that kept the turn, got {job}"
        );
        let job_id = job["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a job carries an id: {job}"))
            .to_string();
        let nonce = job["nonce"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a dispatched job carries a nonce: {job}"))
            .to_string();
        emulator
            .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
            .await;
        emulator
            .ok("PutJobSuccessResult", &json!({"jobId": job_id}))
            .await;

        // The worker's success retires the action, the stage and the run.
        wait_for_status(&emulator, &pipeline, &driver, "Succeeded", case).await;
        assert!(
            stage_succeeded(&emulator, &pipeline, &driver, BUILD_STAGE).await,
            "case {case:?}: the worker's result is the build stage's outcome, got {:?}",
            action_statuses(&emulator, &pipeline, &driver, BUILD_STAGE).await
        );

        // And a stop addressed at a run that is no longer in progress cannot be served,
        // whichever way it was asked for, while the run keeps the status it reached.
        for abandon in [true, false] {
            let (status, code, message, body) =
                stop(&emulator, &pipeline, &driver, abandon, "rejected").await;
            assert_eq!(
                (status, code.as_str()),
                (400, "PipelineExecutionNotStoppableException"),
                "case {case:?}: abandon={abandon}: a settled run is not stoppable, got {body}"
            );
            assert_eq!(
                message,
                not_stoppable_message(&driver, &pipeline),
                "case {case:?}: abandon={abandon}: the refusal carries AWS's statement"
            );
            assert_eq!(
                status_of(&emulator, &pipeline, &driver).await,
                "Succeeded",
                "case {case:?}: abandon={abandon}: the refused stop changed nothing"
            );
        }
    }
}
