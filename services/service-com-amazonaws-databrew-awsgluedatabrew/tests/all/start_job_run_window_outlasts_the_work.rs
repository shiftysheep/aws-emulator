// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a run reports the state its own WORK settled FROM THE INSTANT that
//! work answered, and never inside the window the run is in flight for. `StartJobRun` admits
//! a run and answers its id (model: `smithy_query(query="operation",
//! operation="StartJobRun")` — the output carries `RunId` and nothing of the run's outcome,
//! and `smithy_query(query="shape", shape="JobRunState")` carries the non-terminal `STARTING`
//! and `RUNNING` a started run is reported in); the run's own work falls due at the END of
//! that window, so until it has answered the run is in flight, every `StartJobRun` on that
//! job is refused HTTP 409 `ConflictException` with the fixed sentence "Job is already
//! running." while minting and recording nothing, and from the instant it answers the run
//! reports what it settled — with the `CompletedOn` of that instant — and the identical start
//! is admitted under an id of its own.
//!
//! The rows differ along what the rule generalises over: WHEN the run's work answered
//! relative to its start — not at all yet, inside the window, exactly at its end, and well
//! past it — beside the kind of job (`CreateProfileJob` and `CreateRecipeJob`).
//!
//! When a run's work answers is what a row varies, so each row SEEDS a run of the job in the
//! very store the handlers serve from — through the same `record_run` and `finish` the
//! handler and the task performing a run use — rather than racing a host into performing one
//! at a chosen instant. What a run that really performs its work LEAVES BEHIND is
//! `crate::job_run_effects_match_its_reported_state`'s. Nothing here sleeps or asserts on
//! elapsed time.

use std::time::{Duration, SystemTime};

use serde_json::json;

use crate::databrew_harness::{
    listed_run_ids, start_job_run, Emulator, Reply, CALLER_PRINCIPAL, IN_FLIGHT_RUN_STATES,
    ROLE_ARN, TERMINAL_RUN_STATES,
};

/// The bucket each row's dataset and output live in.
const BUCKET: &str = "brew-answered-work";

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It has no variable part: it names neither the job nor the run in flight.
const ALREADY_RUNNING: &str = "Job is already running.";

/// The status and error code `ConflictException` is modelled with (`StartJobRun`'s
/// `ConflictException`, `@httpError(409)`).
const CONFLICT_STATUS: u16 = 409;
const CONFLICT_CODE: &str = "ConflictException";

/// The span a started run is in flight for, as this emulator's state machine counts it: a
/// run's work falls due at its end, so a run whose work answered before it is still in
/// flight. Mirrors `crate::state`'s own `RUN_COMPLETION_DUE_AFTER`, which is private.
const IN_FLIGHT_WINDOW: Duration = Duration::from_secs(3);

/// One row: how long after its start the run's work answered, and the kind of job it belongs
/// to. `None` is a run whose work has not answered at all yet.
struct Row {
    case: &'static str,
    /// The span between the start that admitted the run and the instant its work answered.
    answered_after: Option<Duration>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a recipe job whose work has not answered yet",
            answered_after: None,
            profile: false,
        },
        Row {
            case: "a profile job whose work answered inside the window",
            answered_after: Some(IN_FLIGHT_WINDOW / 2),
            profile: true,
        },
        Row {
            case: "a recipe job whose work answered exactly at the window's end",
            answered_after: Some(IN_FLIGHT_WINDOW),
            profile: false,
        },
        Row {
            case: "a profile job whose work answered well past the window",
            answered_after: Some(IN_FLIGHT_WINDOW * 10),
            profile: true,
        },
    ]
}

async fn create_dataset(emulator: &Emulator, name: &str, key: &str) -> Reply {
    emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": name,
                "Format": "CSV",
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": key}},
            })),
        )
        .await
}

async fn create_job(emulator: &Emulator, row: &Row, job: &str, dataset: &str) -> Reply {
    let location = json!({"Bucket": BUCKET, "Key": format!("{job}/")});
    let (uri, body) = if row.profile {
        (
            "/profileJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "OutputLocation": location,
            }),
        )
    } else {
        (
            "/recipeJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": location}],
            }),
        )
    };
    emulator.call("POST", uri, Some(body)).await
}

/// Seed one run of `job` in the very store the handlers serve from, admitted NOW and — where
/// the row says its work answered — with that work answering `answered_after` the start, as
/// the task performing a run records it ([`JobRunRecord::finish`]), and answer its id.
///
/// The record goes in through the same `record_run` `StartJobRun` records one through and
/// the outcome through the same `finish` the task performing the run uses, so every read
/// resolves it exactly as it resolves a run this suite could only have raced the host into.
fn given_run_whose_work_answered(
    emulator: &Emulator,
    job: &str,
    admitted: SystemTime,
    answered_after: Option<Duration>,
) -> String {
    use service_com_amazonaws_databrew_awsgluedatabrew::state::{JobRunRecord, RunOutcome};

    let state = emulator
        .engine()
        .state::<service_com_amazonaws_databrew_awsgluedatabrew::ComAmazonawsDatabrewAwsgluedatabrewState>();
    let mut store = state.lock();
    let run_id = store.mint_run_id();
    store.record_run(JobRunRecord {
        run_id: run_id.clone(),
        job_name: job.to_string(),
        dataset_name: None,
        // The non-terminal state a run is admitted in.
        state: "STARTING".to_string(),
        // Settled below, by the work this run's record is about.
        settled_work: None,
        // The work itself is not this suite's: a row says WHEN it answered, so the record
        // carries none to be performed.
        owed_work: None,
        attempt: 0,
        execution_time: 0,
        started_on: admitted,
        started_by: CALLER_PRINCIPAL.to_string(),
        completed_on: None,
        error_message: None,
        outputs: Vec::new(),
        data_catalog_outputs: Vec::new(),
        database_outputs: Vec::new(),
        recipe_reference: None,
        log_subscription: None,
        log_group_name: None,
        timeout: 0,
        stop_requested_on: None,
        job_sample: None,
        profile_configuration: None,
        validation_configurations: Vec::new(),
    });
    if let Some(answered_after) = answered_after {
        let run = store
            .job_runs
            .get_mut(&(job.to_string(), run_id.clone()))
            .expect("the seeded run must be the one the store holds");
        run.finish(RunOutcome::succeeded(), admitted + answered_after);
    }
    run_id
}

#[tokio::test]
async fn a_run_reports_what_its_work_settled_from_the_instant_it_answered() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        emulator
            .given_object(BUCKET, &key, "name,size\nhalyard,2\nboom,7\n")
            .await;
        let dataset = format!("answered-ds-{nth}");
        let job = format!("answered-job-{nth}");
        assert_eq!(
            create_dataset(&emulator, &dataset, &key).await.status,
            200,
            "case {case:?}: the dataset this row reads must be created"
        );
        let created = create_job(&emulator, row, &job, &dataset).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the job must be created, got {} {:?}",
            created.status, created.body
        );

        // The run is seeded as admitted far enough in the past that its window has passed,
        // so what the read below reports is decided by WHEN its work answered and by nothing
        // else.
        let admitted = SystemTime::now() - IN_FLIGHT_WINDOW * 20;
        let run_id = given_run_whose_work_answered(&emulator, &job, admitted, row.answered_after);
        let run_uri = format!("/jobs/{job}/jobRun/{run_id}");
        let read = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the seeded run must resolve, got {} {:?}",
            read.status, read.body
        );

        let Some(answered_after) = row.answered_after else {
            // Work that has not answered: the run is in flight, has completed nothing, and
            // the job is busy — a start inside that window is refused, in the fixed words,
            // and records nothing.
            assert!(
                IN_FLIGHT_RUN_STATES.contains(&read.text("State").as_str()),
                "case {case:?}: expected the run in one of {IN_FLIGHT_RUN_STATES:?}, got {:?}",
                read.body
            );
            assert!(
                read.is_absent("CompletedOn"),
                "case {case:?}: a run still in flight has not completed, got {:?}",
                read.member("CompletedOn")
            );
            let refused = start_job_run(&emulator, &job).await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_type.as_deref(),
                    refused.error_message()
                ),
                (
                    CONFLICT_STATUS,
                    Some(CONFLICT_CODE),
                    ALREADY_RUNNING.to_string()
                ),
                "case {case:?}: expected {CONFLICT_CODE} {CONFLICT_STATUS} {ALREADY_RUNNING:?}, \
                 got {} {:?} {:?}",
                refused.status,
                refused.error_type,
                refused.body
            );
            assert!(
                refused.is_absent("RunId"),
                "case {case:?}: a refused start mints no run id, got {:?}",
                refused.member("RunId")
            );
            assert_eq!(
                listed_run_ids(&emulator, &job).await,
                vec![run_id.clone()],
                "case {case:?}: a refused start must record no run"
            );
            continue;
        };

        // Work that ANSWERED: the run reports the state that work settled, and reports it as
        // completed at the later of the instant the work answered and the end of the window
        // the run was in flight for — never earlier than either.
        let reported_end = (admitted + answered_after).max(admitted + IN_FLIGHT_WINDOW);
        let state = read.text("State");
        assert!(
            TERMINAL_RUN_STATES.contains(&state.as_str()),
            "case {case:?}: expected the state the run's work settled, got {state:?} {:?}",
            read.body
        );
        assert_eq!(
            (state.as_str(), read.member("ErrorMessage")),
            ("SUCCEEDED", json!(null)),
            "case {case:?}: expected the outcome the work recorded, got {:?}",
            read.body
        );
        let completed = read.member("CompletedOn").as_f64().unwrap_or_default();
        let expected = reported_end
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs_f64();
        assert!(
            (completed - expected).abs() < 1.0,
            "case {case:?}: expected the run completed at {expected} (the instant its work \
             answered), got {completed}"
        );

        // ...and the identical start is admitted again, under an id of its own, which the
        // listing then carries beside the first.
        let again = start_job_run(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the run has ended must be served, got {} {:?}",
            again.status, again.body
        );
        let second_id = again.text("RunId");
        assert_ne!(
            second_id, run_id,
            "case {case:?}: the admitted start mints an id of its own, got {run_id:?} twice"
        );
        let mut both = vec![run_id.clone(), second_id.clone()];
        both.sort();
        assert_eq!(
            listed_run_ids(&emulator, &job).await,
            both,
            "case {case:?}: the admitted start must record its run beside the first"
        );
    }
}
