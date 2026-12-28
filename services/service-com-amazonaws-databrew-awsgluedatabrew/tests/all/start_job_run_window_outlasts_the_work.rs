// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a DataBrew job runs at most ONE run at a time, and `StartJobRun`
//! answers the id of a run that is still being performed (model:
//! `smithy_query(query="operation", operation="StartJobRun")` — the output carries `RunId`
//! and nothing of the run's outcome, and `smithy_query(query="shape", shape="JobRunState")`
//! carries the non-terminal `STARTING` and `RUNNING` a started run is reported in). So the
//! window a run is in flight for is counted from the instant its own WORK answered, not from
//! the start that asked for it: HOWEVER LONG performing the run took, the run is still
//! non-terminal when the id reaches the client that started it, every `StartJobRun` on that
//! job inside the window is refused HTTP 409 `ConflictException` with the fixed sentence
//! "Job is already running." while minting and recording nothing, and once the window has
//! passed the run reports the terminal state its own work settled and the identical start is
//! admitted under an id of its own.
//!
//! The rows differ along what the rule generalises over: HOW LONG the run's work took before
//! it answered — no time at all, inside the window, several windows, and nearly as long as a
//! run may be performed for at all — beside the kind of job (`CreateProfileJob` and
//! `CreateRecipeJob`). A run whose work is slower than the window is the case the window
//! must still outlast; a run whose work answered at once is the one the sibling suites drive
//! over the wire (`crate::start_job_run_refused_inside_the_window_of_its_own_run`,
//! `crate::job_run_in_flight_window`).
//!
//! The work's own duration is what a case varies, so each row SEEDS a run of the job in the
//! very store the handlers serve from — admitted that long ago and answered now, exactly as
//! the task performing it records it — rather than racing a host into performing one slowly.
//! Nothing here sleeps or asserts on elapsed time: the one wait is a poll for the CONDITION
//! (`crate::databrew_harness::poll_until_terminal`).

use std::time::{Duration, SystemTime};

use serde_json::json;

use crate::databrew_harness::{
    listed_run_ids, poll_until_terminal, start_job_run, Emulator, Reply, CALLER_PRINCIPAL,
    IN_FLIGHT_RUN_STATES, ROLE_ARN,
};

/// The bucket each row's dataset and output live in.
const BUCKET: &str = "brew-slow-work";

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It has no variable part: it names neither the job nor the run in flight.
const ALREADY_RUNNING: &str = "Job is already running.";

/// The status and error code `ConflictException` is modelled with (`StartJobRun`'s
/// `ConflictException`, `@httpError(409)`).
const CONFLICT_STATUS: u16 = 409;
const CONFLICT_CODE: &str = "ConflictException";

/// One row: how long the run's work took before it answered, and the kind of job it belongs
/// to.
struct Row {
    case: &'static str,
    /// The span between the start that admitted the run and the instant its work answered.
    work: Duration,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a recipe job whose work answered in no time at all",
            work: Duration::ZERO,
            profile: false,
        },
        Row {
            case: "a profile job whose work answered a second in",
            work: Duration::from_secs(1),
            profile: true,
        },
        Row {
            case: "a recipe job whose work took several windows",
            work: Duration::from_secs(30),
            profile: false,
        },
        Row {
            case: "a profile job whose work took nearly as long as a run may run",
            work: Duration::from_secs(119),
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

/// Seed one run of `job` in the very store the handlers serve from, admitted `work` ago and
/// with its work answering NOW — the record the task performing a run that took `work`
/// leaves behind the instant it finishes ([`JobRunRecord::finish`]) — and answer its id.
///
/// This is what `StartJobRun` records and what performing the run then settles against it,
/// through the same `record_run` and `finish` the handler and its task use, so every read
/// resolves it exactly as it resolves a run this suite could only have raced the host into.
fn given_run_whose_work_just_answered(emulator: &Emulator, job: &str, work: Duration) -> String {
    use service_com_amazonaws_databrew_awsgluedatabrew::state::{JobRunRecord, RunOutcome};

    let answered = SystemTime::now();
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
        attempt: 0,
        execution_time: 0,
        started_on: answered - work,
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
    let run = store
        .job_runs
        .get_mut(&(job.to_string(), run_id.clone()))
        .expect("the seeded run must be the one the store holds");
    run.finish(RunOutcome::succeeded(), answered);
    run_id
}

#[tokio::test]
async fn the_window_outlasts_the_work_however_long_that_work_took() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        emulator
            .given_object(BUCKET, &key, "name,size\nhalyard,2\nboom,7\n")
            .await;
        let dataset = format!("slow-ds-{nth}");
        let job = format!("slow-job-{nth}");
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

        // The run this job's start admitted, whose work has just answered: the instant
        // `StartJobRun` serves its id.
        let run_id = given_run_whose_work_just_answered(&emulator, &job, row.work);
        let run_uri = format!("/jobs/{job}/jobRun/{run_id}");
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&in_flight.text("State").as_str()),
            "case {case:?}: expected the run in one of {IN_FLIGHT_RUN_STATES:?} when its work \
             answered, got {:?}",
            in_flight.body
        );
        assert!(
            in_flight.is_absent("CompletedOn"),
            "case {case:?}: a run still in flight has not completed, got {:?}",
            in_flight.member("CompletedOn")
        );

        // ...so the start a client makes straight after its own is refused, in the same
        // words, and records nothing: the job keeps exactly the one run.
        let refused = start_job_run(&emulator, &job).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (CONFLICT_STATUS, Some(CONFLICT_CODE)),
            "case {case:?}: expected {CONFLICT_CODE} {CONFLICT_STATUS}, got {} {:?} {:?}",
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            ALREADY_RUNNING,
            "case {case:?}: expected {ALREADY_RUNNING:?}, got {:?}",
            refused.error_message()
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

        // Once the window has passed the run reports the state its own WORK settled — never
        // the diagnosis of a run nothing performed — and reports when it completed.
        let settled = poll_until_terminal(&emulator, &run_uri).await;
        assert_eq!(
            (settled.text("State"), settled.member("ErrorMessage")),
            ("SUCCEEDED".to_string(), json!(null)),
            "case {case:?}: expected the state the run's work settled, got {:?}",
            settled.body
        );
        assert!(
            !settled.is_absent("CompletedOn"),
            "case {case:?}: a run that has ended reports when it completed, got {:?}",
            settled.body
        );

        // ...and the identical start is admitted again, under an id of its own, which the
        // listing then carries beside the first.
        let again = start_job_run(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the window has passed must be served, got {} {:?}",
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
