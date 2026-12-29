// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: the state a job run REPORTS and the work that run has actually DONE
//! never disagree. `StartJobRun` admits a run and answers its id (model:
//! `smithy_query(query="operation", operation="StartJobRun")` — the output carries `RunId`
//! and nothing of the run's outcome), and the run is IN FLIGHT for a span: while it is
//! reported in one of the non-terminal `JobRunState` values (`STARTING`, `RUNNING`) it has
//! written NOTHING — no object under the job's output location and no settled `Outputs` — and
//! the first call that finds it in the terminal state its own work settled is one whose
//! objects Amazon S3 already serves, named by the `Outputs` the run reports. A run whose work
//! could not be done reports `FAILED` with the reason and leaves nothing behind at all.
//!
//! The window the run is in flight for is the window in which the JOB is busy: a start that
//! arrives inside it is refused HTTP 409 `ConflictException` with the fixed sentence "Job is
//! already running." while minting and recording nothing, and once the run has ended the
//! identical start is admitted under an id of its own.
//!
//! The rule is the RUN's rather than one job type's or one outcome's, so the rows span both
//! kinds of job (`CreateProfileJob` and `CreateRecipeJob`), bare and nested output prefixes,
//! and both a run whose work succeeds and one whose input was never staged. A run a caller
//! STOPS inside the window is the other side of the same rule: it never does its work, so it
//! leaves nothing behind either.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside this service on
//! one engine — what `core/router` assembles. Nothing here waits for a span: the one wait is a
//! poll for the CONDITION (`crate::databrew_harness::poll_until_terminal`).

use serde_json::json;

use crate::databrew_harness::{
    listed_run_ids, poll_until_terminal, start_job_run, Emulator, Reply, IN_FLIGHT_RUN_STATES,
    ROLE_ARN,
};

/// The bucket every row stages its dataset in and writes its artifact to.
const BUCKET: &str = "brew-effects";

/// The fixed sentence a start is refused with while the job already has a run in flight. It
/// has no variable part: it names neither the job nor the run in flight.
const ALREADY_RUNNING: &str = "Job is already running.";

/// The status and error code `ConflictException` is modelled with (`StartJobRun`'s
/// `ConflictException`, `@httpError(409)`).
const CONFLICT_STATUS: u16 = 409;
const CONFLICT_CODE: &str = "ConflictException";

/// One row: the job a run is started on, what is staged behind it, and what the run's own
/// work therefore comes to.
struct Row {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object, so the run's
    /// work cannot be done at all.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The terminal state the run's work reaches.
    expected: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a profile job whose run writes its profile under a bare prefix",
            object: Some("sku,qty,colour\nk1,3,red\nk2,,blue\nk3,7,red\n"),
            profile: true,
            prefix: "profiles/",
            expected: "SUCCEEDED",
        },
        Row {
            case: "a profile job writing under a nested prefix",
            object: Some("name,size\nhalyard,2\n"),
            profile: true,
            prefix: "nested/under/here/",
            expected: "SUCCEEDED",
        },
        Row {
            case: "a recipe job whose run writes its output",
            object: Some("name,size\nhalyard,2\nboom,7\ngaff,11\n"),
            profile: false,
            prefix: "out/",
            expected: "SUCCEEDED",
        },
        Row {
            case: "a profile job whose input object was never staged",
            object: None,
            profile: true,
            prefix: "unwritten/",
            expected: "FAILED",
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
                "FormatOptions": {"Csv": {"Delimiter": ",", "HeaderRow": true}},
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": key}},
            })),
        )
        .await
}

async fn create_job(
    emulator: &Emulator,
    profile: bool,
    prefix: &str,
    job: &str,
    dataset: &str,
) -> Reply {
    let location = json!({"Bucket": BUCKET, "Key": prefix});
    let (uri, body) = if profile {
        (
            "/profileJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "LogSubscription": "DISABLE",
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

/// Stage one row's bucket, object, dataset and job, and answer the job's name.
async fn given_job(emulator: &Emulator, nth: usize, row: &Row) -> String {
    emulator.given_bucket(BUCKET).await;
    let key = format!("incoming/data-{nth}.csv");
    if let Some(object) = row.object {
        emulator.given_object(BUCKET, &key, object).await;
    }
    let dataset = format!("effects-ds-{nth}");
    let job = format!("effects-job-{nth}");
    assert_eq!(
        create_dataset(emulator, &dataset, &key).await.status,
        200,
        "case {:?}: the dataset must be created",
        row.case
    );
    let created = create_job(emulator, row.profile, row.prefix, &job, &dataset).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the job must be created, got {} {:?}",
        row.case, created.status, created.body
    );
    job
}

#[tokio::test]
async fn a_run_in_flight_has_written_nothing_and_a_settled_one_carries_what_it_wrote() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        let job = given_job(&emulator, nth, row).await;

        let started = start_job_run(&emulator, &job).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartJobRun must be served, got {} {:?}",
            started.status, started.body
        );
        let run_id = started.text("RunId");
        let run_uri = format!("/jobs/{job}/jobRun/{run_id}");

        // The FIRST read of the minted id: the run is in flight, has completed nothing, and
        // — the rule — has written nothing anywhere.
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&in_flight.text("State").as_str()),
            "case {case:?}: expected the run in one of {IN_FLIGHT_RUN_STATES:?}, got {:?}",
            in_flight.body
        );
        assert!(
            in_flight.is_absent("CompletedOn"),
            "case {case:?}: a run still in flight has not completed, got {:?}",
            in_flight.member("CompletedOn")
        );
        assert_eq!(
            emulator.keys_under(BUCKET, row.prefix).await,
            Vec::<String>::new(),
            "case {case:?}: a run reported {:?} has written nothing under {:?}",
            in_flight.text("State"),
            row.prefix
        );

        // The same window is the one the JOB is busy in: the start a client makes straight
        // after its own is refused, in the fixed words, and records nothing.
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
        assert_eq!(
            listed_run_ids(&emulator, &job).await,
            vec![run_id.clone()],
            "case {case:?}: a refused start must record no run"
        );

        // The read that finds the run settled: the state its own work reached, and the
        // objects that work wrote — present in Amazon S3 at that very read.
        let settled = poll_until_terminal(&emulator, &run_uri).await;
        assert_eq!(
            settled.text("State"),
            row.expected,
            "case {case:?}: expected {}, got {:?}",
            row.expected,
            settled.body
        );
        let written = emulator.keys_under(BUCKET, row.prefix).await;
        if row.expected == "SUCCEEDED" {
            assert!(
                !written.is_empty(),
                "case {case:?}: a SUCCEEDED run's objects must be in the bucket under {:?}, got \
                 {written:?}",
                row.prefix
            );
            // What the run REPORTS it wrote is what the bucket holds: every key the run's
            // `Outputs` name is one Amazon S3 serves.
            let reported: Vec<String> = settled
                .member("Outputs")
                .as_array()
                .map(|outputs| {
                    outputs
                        .iter()
                        .map(|output| {
                            output["Location"]["Key"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string()
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                !reported.is_empty(),
                "case {case:?}: a settled run reports where it wrote, got {:?}",
                settled.member("Outputs")
            );
            if row.profile {
                // A profile run writes ONE document, which is the one object under the
                // prefix, and reports exactly that key.
                assert_eq!(
                    (written.len(), reported.as_slice()),
                    (1, &written[..]),
                    "case {case:?}: the profile run reports the one object it wrote, got \
                     {reported:?} against {written:?}"
                );
                assert!(
                    written[0].starts_with(row.prefix) && written[0].ends_with(".json"),
                    "case {case:?}: expected a .json object under {:?}, got {written:?}",
                    row.prefix
                );
                let document = emulator
                    .object_text(BUCKET, &written[0])
                    .await
                    .unwrap_or_else(|| panic!("case {case:?}: no object at {:?}", written[0]));
                let profile: serde_json::Value = serde_json::from_str(&document).unwrap_or_else(
                    |_| panic!("case {case:?}: the profile must be JSON, got {document}"),
                );
                assert_eq!(
                    (profile["jobName"].clone(), profile["jobRunId"].clone()),
                    (json!(job.clone()), json!(run_id.clone())),
                    "case {case:?}: the document names the run that wrote it, got {profile}"
                );
            }
        } else {
            assert_eq!(
                written,
                Vec::<String>::new(),
                "case {case:?}: a run whose work could not be done leaves nothing behind, got \
                 {written:?}"
            );
            assert!(
                !settled.text("ErrorMessage").is_empty(),
                "case {case:?}: a FAILED run must report why, got {:?}",
                settled.body
            );
        }

        // ...and the identical start is admitted again, under an id of its own.
        let again = start_job_run(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the run has ended must be served, got {} {:?}",
            again.status, again.body
        );
        assert_ne!(
            again.text("RunId"),
            run_id,
            "case {case:?}: the admitted start mints an id of its own"
        );
    }
}

/// A run a caller STOPS while it is still in flight never does its work: it reaches the
/// terminal `STOPPED` and leaves nothing behind — there is no artifact of a run the service
/// was asked to stop before it did anything.
#[tokio::test]
async fn a_run_stopped_in_flight_leaves_nothing_behind() {
    for (nth, row) in rows()
        .iter()
        .filter(|row| row.expected == "SUCCEEDED")
        .enumerate()
    {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        let job = given_job(&emulator, 100 + nth, row).await;

        let run_id = start_job_run(&emulator, &job).await.text("RunId");
        let stopped = emulator
            .call("POST", &format!("/jobs/{job}/jobRun/{run_id}/stopJobRun"), None)
            .await;
        assert_eq!(
            (stopped.status, stopped.text("RunId")),
            (200, run_id.clone()),
            "case {case:?}: the stop must echo the run it addressed, got {} {:?}",
            stopped.status,
            stopped.body
        );

        let settled = poll_until_terminal(&emulator, &format!("/jobs/{job}/jobRun/{run_id}")).await;
        assert_eq!(
            settled.text("State"),
            "STOPPED",
            "case {case:?}: a stopped run reaches STOPPED, got {:?}",
            settled.body
        );
        assert_eq!(
            emulator.keys_under(BUCKET, row.prefix).await,
            Vec::<String>::new(),
            "case {case:?}: a run stopped before its work fell due writes nothing"
        );
    }
}
