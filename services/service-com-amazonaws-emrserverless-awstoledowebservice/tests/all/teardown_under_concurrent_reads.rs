// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENTED TEARDOWN WITH OTHER CALLERS STILL READING: the concurrent-submit flow run
//! end to end while further callers poll the same application throughout.
//!
//! RULE: every call this service serves is answered from the state it holds, whatever work its
//! job runs still owe — so callers reading one application while its runs are submitted,
//! cancelled and its stop is accepted are each answered, and the documented teardown resolves
//! for the caller performing it: once every run's `CancelJobRun` has been ACCEPTED,
//! `StopApplication` is admitted ("All scheduled and running jobs must be completed or
//! cancelled before stopping an application"), the application reaches the terminal `STOPPED`
//! on the clock the accepted stop started, and `DeleteApplication` is accepted on it.
//!
//! The suites beside this one drive the teardown with ONE caller
//! (`concurrent_submission_teardown.rs`, `stop_application_after_cancel.rs`,
//! `teardown_after_completed_job_runs.rs`). What the rows here add is the dimension those do
//! not cover: OTHER callers reading the same application while the teardown runs, and work
//! that is really EXECUTING while it does. They differ along how many submissions are in
//! flight at once (more, in the last row, than the number of owed executions any one call takes
//! on), whether the submitted program is one the object store really holds and this emulator
//! really runs or one the store answers about itself, and how many callers are reading
//! concurrently.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`)
//! beside the object store a submitted program is read from, every burst really is in flight
//! together (one task per call on a multi-threaded runtime), and every wait is on a CONDITION,
//! polled for until it holds or a generous deadline passes: nothing here waits a span out and
//! nothing asserts on elapsed time.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    create_application, delete_application, emulator, get_application, get_job_run,
    given_spark_bucket, list_job_runs, matches_resource_id, put_object, stop_application,
    EXECUTION_ROLE, SPARK_BUCKET,
};
use super::concurrent_submission_teardown::{
    cancel_together, listed_job_run_ids, poll_until_state, submit_together,
};

/// How often a reader looks again. It is the interval of a POLL loop, not a timeout: a reader
/// stops when the teardown tells it to, never on a span.
const READ_INTERVAL: Duration = Duration::from_millis(10);

/// Every value the modelled `ApplicationState` enum admits, written out here rather than read
/// from `crate::state`, so a state no model admits cannot make this suite pass. Source:
/// `smithy_query(query="shape", shape="ApplicationState")`.
const APPLICATION_STATES: &[&str] = &[
    "CREATING",
    "CREATED",
    "STARTING",
    "STARTED",
    "STOPPING",
    "STOPPED",
    "TERMINATED",
];

/// The `JobRunState` values a run that has finished its own work rests in — the "completed"
/// half of the stop's precondition, beside the cancelled half. Source:
/// `smithy_query(query="shape", shape="JobRunState")`.
const COMPLETED_JOB_RUN_STATES: &[&str] = &["SUCCESS", "FAILED"];

/// A program that COMPUTES through the Spark runtime a submitted program runs on: the row that
/// submits it has work really executing while its teardown runs.
const PROGRAM: &str = r#"
from pyspark.sql import SparkSession

spark = SparkSession.builder.appName("concurrent-reads").getOrCreate()
total = spark.sparkContext.parallelize(range(1, 6), 2).map(lambda value: value * 2).sum()
if total != 30:
    raise AssertionError("the partitions did not add up: %s" % (total,))
spark.stop()
"#;

/// One row: how many submissions are in flight at once, whether their programs are really
/// executed, and how many callers read the application throughout.
struct Row {
    case: &'static str,
    runs: usize,
    /// Whether each run's program is stored in the object store, so this emulator runs it.
    programs_are_stored: bool,
    readers: usize,
}

/// The rows, spanning the number of concurrent submissions, what the submissions run, and how
/// many callers read while the teardown runs.
const ROWS: &[Row] = &[
    Row {
        case: "two submissions whose programs really execute, read by two other callers",
        runs: 2,
        programs_are_stored: true,
        readers: 2,
    },
    Row {
        // More submissions at once than the number of owed executions any one call takes on, so
        // the work cannot all have been handed off by the calls that submitted it.
        case: "nine submissions the object store holds no application for, read by three other \
               callers",
        runs: 9,
        programs_are_stored: false,
        readers: 3,
    },
];

/// What one reader saw: how many answers it was given, and every answer that was not the read
/// its caller asked for.
#[derive(Debug, Default)]
struct ReaderReport {
    answers: usize,
    failures: Vec<String>,
}

/// The key one run's program is stored under.
fn program_key(ordinal: usize) -> String {
    format!("concurrent-reads/{ordinal}/program.py")
}

/// A `StartJobRun` body for one submission of `row`.
fn submission(row: &Row, ordinal: usize) -> serde_json::Value {
    let entry_point = if row.programs_are_stored {
        format!("s3://{SPARK_BUCKET}/{}", program_key(ordinal))
    } else {
        // An object no bucket of this emulator holds: the submission is made for real and the
        // object store answers about it.
        format!("s3://no-such-bucket/reader-{ordinal}.py")
    };
    json!({
        "clientToken": format!("reader-race-{ordinal}"),
        "executionRoleArn": EXECUTION_ROLE,
        "jobDriver": { "sparkSubmit": { "entryPoint": entry_point } },
    })
}

/// Read the application and its job runs until `stop` is raised, checking every answer is the
/// read its caller asked for.
async fn read_until_stopped(
    router: Arc<MultiServiceRouter>,
    application_id: String,
    runs: usize,
    stop: Arc<AtomicBool>,
) -> ReaderReport {
    let mut report = ReaderReport::default();
    while !stop.load(Ordering::Relaxed) {
        let answer = get_application(&router, &application_id).await;
        report.answers += 1;
        if answer.status != 200 {
            report.failures.push(format!(
                "GetApplication answered {} with {:?}",
                answer.status, answer.body
            ));
        } else {
            let state = answer
                .at("/application/state")
                .as_str()
                .unwrap_or_default()
                .to_string();
            if !APPLICATION_STATES.contains(&state.as_str()) {
                report
                    .failures
                    .push(format!("GetApplication reported the state {state:?}"));
            }
        }

        let listing = list_job_runs(&router, &application_id, "").await;
        report.answers += 1;
        if listing.status != 200 {
            report.failures.push(format!(
                "ListJobRuns answered {} with {:?}",
                listing.status, listing.body
            ));
        } else {
            let reported = listing.at("/jobRuns");
            match reported.as_array() {
                Some(summaries) if summaries.len() <= runs => {
                    // Every summary a reader is handed is a run OF THIS APPLICATION, named by an
                    // id of the service's own id space: a listing that answers with anything
                    // else is a read nothing of the store backed.
                    for summary in summaries {
                        let id = summary["id"].as_str().unwrap_or_default();
                        if !matches_resource_id(id)
                            || summary["applicationId"].as_str() != Some(application_id.as_str())
                        {
                            report.failures.push(format!(
                                "ListJobRuns reported the summary {summary:?}"
                            ));
                        }
                    }
                }
                _ => report
                    .failures
                    .push(format!("ListJobRuns reported {reported:?}")),
            }
        }
        tokio::time::sleep(READ_INTERVAL).await;
    }
    report
}

/// The whole table: the teardown resolves to a `STOPPED`, deletable application while other
/// callers keep reading it, and every one of those readers is answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_teardown_resolves_while_other_callers_keep_reading() {
    for row in ROWS {
        let case = row.case;
        let router = Arc::new(emulator());
        given_spark_bucket(&router).await;
        if row.programs_are_stored {
            for ordinal in 0..row.runs {
                put_object(&router, &program_key(ordinal), Bytes::from(PROGRAM)).await;
            }
        }

        let created = create_application(
            &router,
            json!({
                "clientToken": "tok-reader-race",
                "releaseLabel": "emr-7.0.0",
                "type": "SPARK",
                "autoStartConfiguration": { "enabled": true },
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateApplication expected 200, got {} with {:?}",
            created.status, created.body
        );
        let application_id = created
            .at("/applicationId")
            .as_str()
            .unwrap_or_default()
            .to_string();
        poll_until_state(&router, case, &application_id, "CREATED").await;

        // The other callers start reading, and keep reading until the teardown has resolved.
        let stop = Arc::new(AtomicBool::new(false));
        let readers: Vec<_> = (0..row.readers)
            .map(|_| {
                tokio::spawn(read_until_stopped(
                    Arc::clone(&router),
                    application_id.clone(),
                    row.runs,
                    Arc::clone(&stop),
                ))
            })
            .collect();

        // Every submission in flight at once answers with a job run of its own. The runs are
        // cancelled below while they are still in flight: a submitted run passes through the
        // clock-owed stages before it can settle, so a cancel issued straight after the submit
        // reaches a run that is still cancellable.
        let bodies = (0..row.runs).map(|ordinal| submission(row, ordinal)).collect();
        let answers = submit_together(&router, &application_id, bodies).await;
        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.runs);
        for (ordinal, answer) in answers.iter().enumerate() {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: StartJobRun {ordinal} expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            let id = answer
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                matches_resource_id(&id),
                "case {case:?}: StartJobRun {ordinal} must mint a JobRunId matching ^[0-9a-z]+$ \
                 of length 1..64, got {id:?}"
            );
            assert!(
                !job_run_ids.contains(&id),
                "case {case:?}: StartJobRun {ordinal} must mint a distinct job run id, got {id:?} \
                 again among {job_run_ids:?}"
            );
            job_run_ids.push(id);
        }

        // ... and the listing reports every one of them, to the caller performing the teardown
        // as to the callers reading beside it.
        let submitted: BTreeSet<String> = job_run_ids.iter().cloned().collect();
        let listed = listed_job_run_ids(&router, case, &application_id).await;
        assert_eq!(
            listed, submitted,
            "case {case:?}: ListJobRuns must report every submitted run, expected {submitted:?}, \
             got {listed:?}"
        );

        // The documented teardown: every run is either cancelled or already finished. A cancel
        // is ACCEPTED for a run still in flight and REFUSED for one that has already completed
        // on its own — the row whose programs this emulator really runs can reach either — and
        // each answer is checked against the state the run reads back, because both satisfy the
        // stop's precondition ("completed or cancelled") and nothing else does.
        let cancelled = cancel_together(&router, &application_id, &job_run_ids, "").await;
        for (ordinal, answer) in cancelled.iter().enumerate() {
            let read = get_job_run(&router, &application_id, &job_run_ids[ordinal]).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetJobRun for run {ordinal} expected 200, got {} with {:?}",
                read.status, read.body
            );
            let state = read
                .at("/jobRun/state")
                .as_str()
                .unwrap_or_default()
                .to_string();
            match answer.status {
                200 => {
                    assert_eq!(
                        answer.at("/jobRunId"),
                        json!(job_run_ids[ordinal]),
                        "case {case:?}: CancelJobRun {ordinal} must answer the required jobRunId, \
                         got {:?}",
                        answer.at("/jobRunId")
                    );
                    assert!(
                        matches!(state.as_str(), "CANCELLING" | "CANCELLED"),
                        "case {case:?}: run {ordinal} must read back cancelling or cancelled once \
                         its cancel was accepted, got {state:?}"
                    );
                }
                400 => assert!(
                    COMPLETED_JOB_RUN_STATES.contains(&state.as_str()),
                    "case {case:?}: CancelJobRun {ordinal} is refused only for a run that has \
                     already completed, got {state:?} with {:?}",
                    answer.body
                ),
                status => panic!(
                    "case {case:?}: CancelJobRun {ordinal} expected 200 or 400, got {status} with \
                     {:?}",
                    answer.body
                ),
            }
        }

        // ... and the stop is then admitted and carries the application to STOPPED on its own.
        let stopped = stop_application(&router, &application_id).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: StopApplication must be admitted once every cancel was accepted, got \
             {} with {:?}",
            stopped.status, stopped.body
        );
        assert!(
            stopped.body.is_null()
                || stopped
                    .body
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty),
            "case {case:?}: StopApplication's output shape is empty, got {:?}",
            stopped.body
        );
        poll_until_state(&router, case, &application_id, "STOPPED").await;

        // Every caller that was reading all the while was answered, every time, and each of them
        // was answered at least one full pass of both reads while the teardown ran.
        stop.store(true, Ordering::Relaxed);
        for (ordinal, reader) in readers.into_iter().enumerate() {
            let report = reader.await.expect("the reader ran to completion");
            assert!(
                report.failures.is_empty(),
                "case {case:?}: reader {ordinal} must be answered its read every time, got {:?}",
                report.failures
            );
            assert!(
                report.answers >= 2,
                "case {case:?}: reader {ordinal} must have been answered while the teardown ran, \
                 got {} answers",
                report.answers
            );
        }

        let deleted = delete_application(&router, &application_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        let after = get_application(&router, &application_id).await;
        assert_eq!(
            after.at("/application/state"),
            json!("TERMINATED"),
            "case {case:?}: the deleted application must report the terminal state, got {:?}",
            after.at("/application/state")
        );
    }
}
