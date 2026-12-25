// SPDX-License-Identifier: CC0-1.0

//! What a start made while the run before it has not yet ENTERED a stage does to that run
//! — end to end over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: **a run is waiting at a stage boundary for as long as it has not
//! entered the stage beyond it**, whatever keeps it there — another run's turn, a disabled
//! crossing, or only the span the crossing itself takes. `PipelineExecution$status`
//! documents `Superseded` as "while this pipeline execution was waiting for the next stage
//! to be completed, a newer pipeline execution advanced and continued through the pipeline
//! instead", and a stage runs ONE run at a time, so a run that is not inside a stage holds
//! it against nobody: a start made before it crosses takes the stage from it and the run it
//! caught there is superseded. A run that has CROSSED into its stage keeps it, and the run
//! started behind that one waits at the next boundary instead.
//!
//! The rows span what the rule generalises over: whether the start catches the run before
//! it at a boundary or inside the stage, and what closes the boundary they meet at (a
//! disabled inbound transition, against nothing at all). Which run gets the turn at the
//! custom action's stage follows from that, and the run that gets it is the one whose job a
//! worker is handed: its `PutJobSuccessResult` carries that run to the terminal `Succeeded`,
//! where a stop is refused HTTP 400 `PipelineExecutionNotStoppableException` and changes
//! nothing. The pipeline, the custom action type and the waits are
//! `tests/all/worker_driven_runs_and_stops.rs`'s, whose rows always let the run before a
//! start finish its source stage first.

use serde_json::json;

use crate::execution_engine::{creation_run, status_of, Emulator};
use crate::worker_driven_runs_and_stops::{
    action_statuses, create_pipeline, not_stoppable_message, poll_for_job, stage_succeeded, start,
    stop, transition, wait_for_status, wait_until_every_run_has_run_its_source_stage,
    wait_until_the_build_action_is_in_progress, BUILD_STAGE,
};

/// Where the start made next catches the run the pipeline's creation started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Caught {
    /// At a boundary: the earlier run has entered no stage at all, so the start takes the
    /// pipeline's first stage from it and it is superseded having run nothing.
    AtABoundary,
    /// Inside the custom action's stage, which it has crossed into and holds until a
    /// worker answers its job — so it keeps that stage and the start waits behind it.
    InsideTheStage,
}

/// RULE: a start made while the run before it is still at a boundary it has not crossed
/// takes that stage from it — the earlier run reaching `Superseded` having run nothing —
/// while a start made after that run has CROSSED into its stage waits behind it and the
/// earlier run keeps the turn. The run that gets the turn is the one the worker drives to
/// `Succeeded`, and a stop addressed at it afterwards is refused with AWS's statement and
/// leaves its status alone.
#[tokio::test]
async fn a_start_takes_the_stage_of_a_run_that_has_not_crossed_into_it() {
    // (case, where the start catches the earlier run, whether the custom action's stage is
    //  held closed while the runs catch up, the status the run that did not get the turn
    //  holds)
    let rows: Vec<(&str, Caught, bool, &str)> = vec![
        (
            "the start catches it at the boundary, the build stage held closed",
            Caught::AtABoundary,
            true,
            "Superseded",
        ),
        (
            "the start catches it at the boundary, nothing closing it",
            Caught::AtABoundary,
            false,
            "Superseded",
        ),
        (
            "the start arrives once it is inside the custom action's stage",
            Caught::InsideTheStage,
            false,
            "InProgress",
        ),
    ];

    for (row, (case, caught, hold, other_status)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("crossing-{row}");
        let provider = format!("CrossingBuilder{row}");
        create_pipeline(&emulator, &pipeline, &provider).await;
        if hold {
            // Held before any run can reach it, so what this row asserts never depends on
            // how fast the host runs.
            transition(&emulator, &pipeline, false).await;
        }

        let created = creation_run(&emulator, &pipeline).await;
        if caught == Caught::InsideTheStage {
            // The run the creation started is let INTO the custom action's stage first,
            // where it waits for a worker: the start below then arrives behind a run that
            // holds a stage rather than one at a boundary. Both waits are for the
            // CONDITION with a generous deadline, as every wait in this suite is.
            wait_until_every_run_has_run_its_source_stage(
                &emulator,
                &pipeline,
                std::slice::from_ref(&created),
                case,
            )
            .await;
            wait_until_the_build_action_is_in_progress(&emulator, &pipeline, &created, case).await;
        }
        let started = start(&emulator, &pipeline).await;

        // Which run gets the turn at the custom action's stage follows from where the
        // start caught the other one.
        let (driver, overtaken) = match caught {
            Caught::AtABoundary => (started.clone(), created.clone()),
            Caught::InsideTheStage => (created.clone(), started.clone()),
        };
        wait_for_status(&emulator, &pipeline, &overtaken, other_status, case).await;

        // What the run that did not get the turn RAN: one caught at the pipeline's first
        // boundary never entered a stage at all \u2014 it is terminal, so it never will \u2014 while
        // one that waits at a boundary further in has its own source stage behind it.
        match caught {
            Caught::AtABoundary => assert!(
                !stage_succeeded(&emulator, &pipeline, &overtaken, "Source").await,
                "case {case:?}: the superseded run never entered a stage, got {:?}",
                action_statuses(&emulator, &pipeline, &overtaken, "Source").await
            ),
            Caught::InsideTheStage => {
                wait_until_every_run_has_run_its_source_stage(
                    &emulator,
                    &pipeline,
                    std::slice::from_ref(&overtaken),
                    case,
                )
                .await;
            }
        }
        // And the run that DID get the turn ran the source stage it fed the custom action
        // from, whichever of the two it is.
        wait_until_every_run_has_run_its_source_stage(
            &emulator,
            &pipeline,
            std::slice::from_ref(&driver),
            case,
        )
        .await;

        // Releasing a held boundary lets the run that kept the turn in, so the job a worker
        // is handed belongs to it either way.
        if hold {
            transition(&emulator, &pipeline, true).await;
        }
        let job = poll_for_job(&emulator, &provider, case).await;
        assert_eq!(
            job["data"]["pipelineContext"]["pipelineExecutionId"],
            json!(driver),
            "case {case:?}: the job belongs to the run that got the turn, got {job}"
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
