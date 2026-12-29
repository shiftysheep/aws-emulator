// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a job run's outcome is its own WORK's doing — the run is admitted,
//! its work is performed on a task of its own once the run's end falls due, and the run
//! reaches the terminal `JobRunState` that work settled, with the `CompletedOn` and the
//! `Outputs` that go with it. No call DECIDES what the run came to, and nothing is ever
//! reported for work that did not run.
//!
//! `StartJobRun` admits the run and records the work it is to be performed with; that work
//! falls due at the end of the span the run is in flight for and is then performed on a task
//! of its own, which reads the dataset, applies the recipe or computes the profile, writes
//! what it produced and records what it came to against the run. This suite asserts that in
//! the very store the handlers serve from (`engine.state::<...>()`): right after the start it
//! holds NO outcome and the run has written nothing, and once the run's end has fallen due it
//! holds exactly the outcome that work settled — never a state a clock guessed — with the
//! artifact of a run that succeeded in Amazon S3 and nothing at all for work that could not
//! be done.
//!
//! Then the artifact itself: one `DescribeJobRun` reports exactly one `Outputs` entry naming
//! the object the run wrote — in the job's bucket, a `.json` document under the job's own
//! output prefix — and `GetObject` of that key serves the profile document, whose statistics
//! describe the rows that were read (`jobName`, `jobRunId`, `sampleSize`,
//! `duplicateRowsCount` and, per column, `type`/`missingValuesCount`/`distinctValuesCount`/
//! `uniqueValuesCount` and the numeric `min`/`max`/`sum`).
//!
//! The rows differ along what the rule generalises over: the kind of job
//! (`CreateProfileJob` and `CreateRecipeJob`), the outcome the work reaches (`SUCCEEDED`
//! over a readable dataset, `FAILED` over an input nothing staged, `TIMEOUT` where the job's
//! own period cuts the work off), the shape and size of the dataset, and the form of the
//! output prefix.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine — what `core/router` assembles. Nothing here waits for a span: every wait is a
//! poll for the CONDITION — the object written, the run no longer in flight.

use serde_json::{json, Value};

use crate::databrew_harness::{
    poll_until_terminal, Emulator, Reply, ROLE_ARN, TERMINAL_RUN_STATES,
};

/// The bucket every row stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-settles";

/// One row: the job started, and what its run's work must have settled.
struct Row {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object at all, so
    /// the run's read of its input is what fails.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The `Timeout` the job is created with, in minutes; 0 asks for none.
    timeout: i64,
    /// The terminal state the run's work settles in.
    expected: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a profile run over a dataset with empty cells",
            object: Some("sku,qty,colour\na,2,red\nb,,blue\nc,3,\nd,3,red\n"),
            profile: true,
            prefix: "profiles/",
            expected: "SUCCEEDED",
            timeout: 0,
        },
        Row {
            case: "a profile run over a one-column dataset, writing under a nested prefix",
            object: Some("size\n1\n"),
            profile: true,
            prefix: "nested/under/here/",
            expected: "SUCCEEDED",
            timeout: 0,
        },
        Row {
            case: "a profile run whose input object was never staged",
            object: None,
            profile: true,
            prefix: "profiles/",
            expected: "FAILED",
            timeout: 0,
        },
        Row {
            case: "a profile run its job's own period cut off",
            object: Some("size\n1\n2\n"),
            profile: true,
            prefix: "profiles/",
            expected: "TIMEOUT",
            timeout: 1,
        },
        Row {
            case: "a recipe run writing its output into the bucket itself",
            object: Some("name,size\nhalyard,2\nboom,7\ngaff,11\n"),
            profile: false,
            prefix: "",
            expected: "SUCCEEDED",
            timeout: 0,
        },
        Row {
            case: "a recipe run whose input object was never staged",
            object: None,
            profile: false,
            prefix: "out/",
            expected: "FAILED",
            timeout: 0,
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
    let mut location = json!({"Bucket": BUCKET});
    if !row.prefix.is_empty() {
        location["Key"] = json!(row.prefix);
    }
    let (uri, mut body) = if row.profile {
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
    if row.timeout != 0 {
        body["Timeout"] = json!(row.timeout);
    }
    emulator.call("POST", uri, Some(body)).await
}

/// What the STORE holds for one run: the state, whether it has completed, how long it
/// consumed, what it reports as its outputs and the reason it failed — read out of the very
/// store the handlers serve from, so nothing about it was materialised by a read of the API.
struct StoredRun {
    state: String,
    completed: bool,
    execution_time: i32,
    outputs: usize,
    error_message: Option<String>,
    /// The terminal state the run's own WORK settled, held against the run the moment that
    /// work finished and reported by the run once its end falls due.
    settled_outcome: Option<String>,
}

fn stored_run(emulator: &Emulator, job: &str, run_id: &str) -> Option<StoredRun> {
    let state = emulator
        .engine()
        .state::<service_com_amazonaws_databrew_awsgluedatabrew::ComAmazonawsDatabrewAwsgluedatabrewState>();
    let store = state.lock();
    let run = store.job_runs.get(&(job.to_string(), run_id.to_string()))?;
    Some(StoredRun {
        state: run.state.clone(),
        completed: run.completed_on.is_some(),
        execution_time: run.execution_time,
        outputs: run.outputs.len(),
        error_message: run.error_message.clone(),
        settled_outcome: run
            .settled_work
            .as_ref()
            .map(|settled| settled.outcome.state.clone()),
    })
}

/// The keys Amazon S3 holds under `prefix`, other than the dataset's own object `input`,
/// read until `wanted` of them are there or a deadline far larger than any run's own work
/// passes.
///
/// The CONDITION is what is waited for — the object a run's work writes is there once that
/// work has written it — so nothing here asserts on elapsed time and no case depends on how
/// fast the host runs. What puts the object there is the run's own task, performing the work
/// the run owed.
async fn poll_until_written(
    emulator: &Emulator,
    prefix: &str,
    input: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let written: Vec<String> = emulator
            .keys_under(BUCKET, prefix)
            .await
            .into_iter()
            .filter(|key| key != input)
            .collect();
        if written.len() >= wanted {
            return written;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the run's work must write {wanted} object(s) under {prefix:?}, last saw {written:?}"
        );
        tokio::task::yield_now().await;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[tokio::test]
async fn a_runs_own_work_settles_what_it_came_to() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        if let Some(object) = row.object {
            emulator.given_object(BUCKET, &key, object).await;
        }
        let dataset = format!("settles-ds-{nth}");
        let job = format!("settles-job-{nth}");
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

        let started = emulator
            .call("POST", &format!("/jobs/{job}/startJobRun"), None)
            .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartJobRun must be served, got {} {:?}",
            started.status, started.body
        );
        let run_id = started.text("RunId");

        // The store itself — no `DescribeJobRun`, no `ListJobRuns` — holds a run that is IN
        // FLIGHT and has settled NOTHING: its work falls due at the end of the span the run
        // is in flight for, so no outcome is recorded for it yet and nothing has completed.
        let admitted = stored_run(&emulator, &job, &run_id)
            .unwrap_or_else(|| panic!("case {case:?}: the started run must be recorded"));
        assert_eq!(
            admitted.settled_outcome, None,
            "case {case:?}: no outcome is recorded for work that has not run, got {:?} in state \
             {:?}",
            admitted.settled_outcome, admitted.state
        );
        assert!(
            !admitted.completed,
            "case {case:?}: a run still in flight has not completed, got state {:?}",
            admitted.state
        );

        // What the run LEFT BEHIND, under the job's own output prefix: the artifact of work
        // that finished, and nothing at all for work that did not. The dataset's own object
        // lives in the same bucket, so it is not one of the objects the run wrote.
        let expected_objects = usize::from(row.expected == "SUCCEEDED");

        // Read until the run reports the state its own work settled: the read materialises
        // what the clock already owed the run — the work due at the end of its window — and
        // the outcome that work recorded is what the store then holds.
        let described = poll_until_terminal(&emulator, &format!("/jobs/{job}/jobRun/{run_id}")).await;
        if expected_objects > 0 {
            let written = poll_until_written(&emulator, row.prefix, &key, expected_objects).await;
            assert_eq!(
                written.len(),
                expected_objects,
                "case {case:?}: expected {expected_objects} object(s) under {:?}, got {written:?}",
                row.prefix
            );
        }
        let stored = stored_run(&emulator, &job, &run_id)
            .unwrap_or_else(|| panic!("case {case:?}: the started run must be recorded"));
        assert_eq!(
            stored.settled_outcome.as_deref(),
            Some(row.expected),
            "case {case:?}: expected the store to hold the outcome the run's work settled, \
             got {:?} in state {:?}",
            stored.settled_outcome,
            stored.state
        );
        assert_eq!(
            stored.state, row.expected,
            "case {case:?}: expected the state the run's work settled, {:?}, got {:?}",
            row.expected, stored.state
        );
        assert!(
            TERMINAL_RUN_STATES.contains(&stored.state.as_str()),
            "case {case:?}: expected a state the run no longer moves out of, got {:?}",
            stored.state
        );
        assert!(
            stored.completed,
            "case {case:?}: a run that has finished records when it completed, got state {:?}",
            stored.state
        );
        assert!(
            stored.execution_time >= 0,
            "case {case:?}: expected the seconds the run consumed, got {:?}",
            stored.execution_time
        );
        match row.expected {
            "FAILED" => assert!(
                stored
                    .error_message
                    .as_ref()
                    .is_some_and(|reason| !reason.is_empty()),
                "case {case:?}: a FAILED run records why, got {:?}",
                stored.error_message
            ),
            _ => assert_eq!(
                stored.error_message, None,
                "case {case:?}: expected no ErrorMessage, got {:?}",
                stored.error_message
            ),
        }

        let keys: Vec<String> = emulator
            .keys_under(BUCKET, row.prefix)
            .await
            .into_iter()
            .filter(|written| *written != key)
            .collect();
        assert_eq!(
            keys.len(),
            expected_objects,
            "case {case:?}: expected {expected_objects} object(s) under {:?}, got {keys:?}",
            row.prefix
        );

        // And what a client READS is that same run, reporting the state the store holds and
        // the output the run wrote.
        assert_eq!(
            described.text("State"),
            stored.state,
            "case {case:?}: DescribeJobRun must report the state the store holds, got {:?}",
            described.body
        );
        assert_eq!(
            described.text("RunId"),
            run_id,
            "case {case:?}: the read must echo the id the start minted, got {:?}",
            described.body["RunId"]
        );
        assert_eq!(
            described.text("JobName"),
            job,
            "case {case:?}: the run names the job it ran, got {:?}",
            described.body["JobName"]
        );
        assert_eq!(
            described.text("DatasetName"),
            dataset,
            "case {case:?}: the run names the dataset it read, got {:?}",
            described.body["DatasetName"]
        );
        assert_eq!(
            described
                .member("Outputs")
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            stored.outputs,
            "case {case:?}: the read must report the outputs the store holds, got {:?}",
            described.member("Outputs")
        );

        if !row.profile || row.expected != "SUCCEEDED" {
            continue;
        }
        // A profile run reports the ONE document it wrote: the job's bucket, a `.json` key
        // under the job's own prefix, and the object really is there.
        let outputs = described.member("Outputs");
        let outputs = outputs
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a finished run reports its output"));
        assert_eq!(
            outputs.len(),
            1,
            "case {case:?}: a profile run writes one document, so the run reports one, got \
             {outputs:?}"
        );
        assert_eq!(
            outputs[0]["Location"]["Bucket"],
            json!(BUCKET),
            "case {case:?}: the output names the job's bucket, got {:?}",
            outputs[0]["Location"]
        );
        let written = outputs[0]["Location"]["Key"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            written.starts_with(row.prefix) && written.ends_with(".json"),
            "case {case:?}: expected a .json document under {:?}, got {written:?}",
            row.prefix
        );
        assert_eq!(
            keys,
            vec![written.clone()],
            "case {case:?}: the reported output must be the object the run wrote"
        );

        let document = emulator
            .object_text(BUCKET, &written)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: {written} must be readable"));
        let document: Value = serde_json::from_str(&document).unwrap_or_else(|error| {
            panic!("case {case:?}: {written} must be the profile document ({error}): {document}")
        });
        assert_eq!(
            document["jobName"],
            json!(job),
            "case {case:?}: the document names the job that wrote it, got {:?}",
            document["jobName"]
        );
        assert_eq!(
            document["jobRunId"],
            json!(run_id),
            "case {case:?}: the document names the run that wrote it, got {:?}",
            document["jobRunId"]
        );
        // The statistics describe the rows the run read: as many rows as the object holds
        // under its header, and one entry per column, each carrying the per-column
        // statistics the document reports.
        let expected_rows = row
            .object
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter(|line| !line.is_empty())
            .count();
        assert_eq!(
            document["sampleSize"],
            json!(expected_rows),
            "case {case:?}: expected the {expected_rows} rows the run read, got {:?}",
            document["sampleSize"]
        );
        assert!(
            document["duplicateRowsCount"].is_number(),
            "case {case:?}: the document reports how many rows repeat, got {:?}",
            document["duplicateRowsCount"]
        );
        let columns = document["columns"].as_array().unwrap_or_else(|| {
            panic!(
                "case {case:?}: the document reports one entry per column, got {:?}",
                document["columns"]
            )
        });
        let expected_columns = row
            .object
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or_default()
            .split(',')
            .count();
        assert_eq!(
            columns.len(),
            expected_columns,
            "case {case:?}: expected {expected_columns} column profile(s), got {columns:?}"
        );
        for column in columns {
            for member in [
                "name",
                "type",
                "missingValuesCount",
                "distinctValuesCount",
                "uniqueValuesCount",
            ] {
                assert!(
                    column.get(member).is_some(),
                    "case {case:?}: every column profile reports {member}, got {column:?}"
                );
            }
            // The numeric aggregates belong to a numeric column, and only to one: a column
            // holding text has no min, max or sum to report.
            let numeric = column["type"] != json!("string");
            for member in ["min", "max", "sum"] {
                assert_eq!(
                    column.get(member).is_some(),
                    numeric,
                    "case {case:?}: {member} belongs to a numeric column only, got {column:?}"
                );
            }
        }
    }
}
