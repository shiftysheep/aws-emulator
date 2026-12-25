// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENTED TEARDOWN RETRIED: every leg of it issued a SECOND time, as a client whose
//! first answer went missing issues it.
//!
//! RULE: a job run counts as cancelled for `StopApplication`'s documented precondition ("All
//! scheduled and running jobs must be completed or cancelled before stopping an application")
//! from the instant its `CancelJobRun` is ACCEPTED — the `JobRunState` enum names the
//! in-flight `CANCELLING` ahead of the terminal `CANCELLED` — and both legs are `@idempotent`
//! (`smithy_query(query="operation",operation="CancelJobRun,StopApplication")`), so a leg
//! issued again after it was accepted is answered exactly as it was the first time: the
//! retried cancel answers 200 with the same required `applicationId` / `jobRunId` and leaves
//! the run cancelled, the retried stop answers 200 with its empty output shape, and the
//! application still converges on the terminal `STOPPED` the ACCEPTED STOP owes it and is
//! deletable from there.
//!
//! That is the dimension the suites beside this one do not span: they drive each leg ONCE
//! (`stop_application_after_cancel.rs`, `concurrent_submission_teardown.rs`,
//! `teardown_cancelled_runs_come_to_rest.rs`, `teardown_under_concurrent_reads.rs`), so
//! nothing pins that a RETRIED teardown — what an SDK retry, a re-run destroy or a CI job that
//! must not leak a billable application performs — is answered the same way and still resolves,
//! rather than the second cancel resetting the cancellation or the second stop being refused
//! for the very runs the first one was admitted on.
//!
//! The rows differ along what the rule generalises over: how many runs the teardown cancels
//! (one, a few, the handful a concurrent client submits), WHEN the retried legs are issued
//! (straight after the accepted ones, once every cancelled run has come to rest, once the
//! application has already reached `STOPPED`), and how long the caller asked the cancellation
//! to take — a shutdown grace far longer than the whole suite, so a row admitted on a retry is
//! admitted on the ACCEPTED cancel and not on a terminal state that happened to fall due.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`),
//! and every wait is on a CONDITION, polled for until it holds or a generous deadline passes:
//! nothing here waits a span out and nothing asserts on elapsed time.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator, get_application, get_job_run,
    minimal_create, minimal_job_run, start_application, start_job_run, stop_application, Answer,
};

/// How long a case polls for a state before it gives up. Generous: every state polled for here
/// is owed within one clock-owed transition span, so this budget is only ever spent on a host
/// that has stopped making progress.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a case looks again while it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `stateDetails` an application the service stopped ITSELF — for sitting idle past the
/// idle timeout its `autoStopConfiguration` names — reports. Written out here rather than read
/// from `crate::state`, so this suite tells the two routes to `STOPPED` apart whatever `src/`
/// says: the `STOPPED` a retried teardown converges on must be the accepted stop's.
const AUTO_STOPPED_STATE_DETAILS: &str =
    "Application stopped automatically after being idle past its configured idle timeout.";

/// The `JobRunState` values a run whose cancellation has been ACCEPTED stands in: the in-flight
/// value and the terminal one it is owed. Source: the `JobRunState` enum
/// (`smithy_query(query="shape",shape="JobRunState")`), written out here rather than imported
/// from `src/`, so a wrong set there cannot make this suite pass.
const CANCELLED_JOB_RUN_STATES: &[&str] = &["CANCELLING", "CANCELLED"];

/// When a row issues the retried legs of its teardown.
#[derive(Clone, Copy, Debug)]
enum Retry {
    /// Straight after the accepted ones, while the cancelled runs are still owed their
    /// terminal state and the application is still owed its `STOPPED`.
    Immediately,
    /// Once every cancelled run has come to rest in `CANCELLED`.
    OnceEveryRunHasComeToRest,
    /// Once the application has already reached the terminal `STOPPED`.
    OnceTheApplicationHasStopped,
}

/// One row: how many runs the teardown cancels, the query every cancel of the row carries, and
/// when the retried legs are issued.
struct Row {
    case: &'static str,
    runs: usize,
    grace: &'static str,
    retry: Retry,
}

/// The rows, spanning the number of runs the teardown cancels, when the retry lands and the
/// wait the caller asked each cancellation to take.
const ROWS: &[Row] = &[
    Row {
        case: "one run, every leg retried straight away",
        runs: 1,
        grace: "",
        retry: Retry::Immediately,
    },
    Row {
        case: "three runs, retried once every cancelled run has come to rest",
        runs: 3,
        grace: "",
        retry: Retry::OnceEveryRunHasComeToRest,
    },
    Row {
        case: "six runs, the handful a concurrent client submits, retried once the application \
               has stopped",
        runs: 6,
        grace: "",
        retry: Retry::OnceTheApplicationHasStopped,
    },
    Row {
        case: "two runs cancelled with the longest shutdown grace the service admits, retried \
               straight away",
        runs: 2,
        grace: "?shutdownGracePeriodInSeconds=1800",
        retry: Retry::Immediately,
    },
];

/// Poll `GetApplication` until the application reports `want`, and answer that read.
async fn poll_application_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    want: &str,
) -> Answer {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = get_application(router, application_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetApplication expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let state = answer
            .at("/application/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application must reach {want:?}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `GetJobRun` until the run reports `want`.
async fn poll_job_run_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    job_run_id: &str,
    want: &str,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = get_job_run(router, application_id, job_run_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetJobRun expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let state = answer
            .at("/jobRun/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run {job_run_id} must come to rest in {want:?}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What an ACCEPTED `CancelJobRun` must answer, whether it is the teardown's own leg or the
/// retry of it: 200 with both `@required` output members naming the run the caller asked about.
fn assert_cancel_accepted(
    case: &str,
    leg: &str,
    answer: &Answer,
    application_id: &str,
    job_run_id: &str,
) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {leg} CancelJobRun of {job_run_id} expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.at("/applicationId"),
        json!(application_id),
        "case {case:?}: {leg} CancelJobRun must name the application it cancelled a run of, got \
         {:?}",
        answer.at("/applicationId")
    );
    assert_eq!(
        answer.at("/jobRunId"),
        json!(job_run_id),
        "case {case:?}: {leg} CancelJobRun must name the run it cancelled, got {:?}",
        answer.at("/jobRunId")
    );
}

/// What an ADMITTED `StopApplication` must answer: 200 and the EMPTY output shape the model
/// declares for it.
fn assert_stop_admitted(case: &str, leg: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {leg} StopApplication must be admitted once every cancel was accepted, \
         got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.body.is_null()
            || answer
                .body
                .as_object()
                .is_some_and(serde_json::Map::is_empty),
        "case {case:?}: {leg} StopApplication's output shape is empty, got {:?}",
        answer.body
    );
}

/// An application brought up to `STARTED`, polling for each state rather than waiting a span
/// out.
async fn started_application(router: &MultiServiceRouter, case: &str) -> String {
    let created = create_application(router, minimal_create("tok-teardown-retry")).await;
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
    poll_application_state(router, case, &application_id, "CREATED").await;
    let started = start_application(router, &application_id).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: StartApplication expected 200, got {} with {:?}",
        started.status, started.body
    );
    poll_application_state(router, case, &application_id, "STARTED").await;
    application_id
}

/// The whole table: every leg of the documented teardown answers a retry exactly as it
/// answered the first call, and the teardown still resolves.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_leg_of_the_teardown_answers_its_retry_as_it_answered_the_first_call() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let application_id = started_application(&router, case).await;

        // The work the teardown tears down, each submission under its own client token.
        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.runs);
        for index in 0..row.runs {
            let submitted = start_job_run(
                &router,
                &application_id,
                minimal_job_run(&format!("retry-run-{index}")),
            )
            .await;
            assert_eq!(
                submitted.status, 200,
                "case {case:?}: StartJobRun {index} expected 200, got {} with {:?}",
                submitted.status, submitted.body
            );
            let id = submitted
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !job_run_ids.contains(&id),
                "case {case:?}: StartJobRun {index} must mint a distinct job run id, got {id:?} \
                 again among {job_run_ids:?}"
            );
            job_run_ids.push(id);
        }

        // The teardown itself: cancel every run, then stop the application straight away —
        // while those runs are still owed their terminal state.
        let mut accepted_cancels: Vec<serde_json::Value> = Vec::with_capacity(job_run_ids.len());
        for job_run_id in &job_run_ids {
            let cancelled = cancel_job_run(&router, &application_id, job_run_id, row.grace).await;
            assert_cancel_accepted(case, "the teardown's", &cancelled, &application_id, job_run_id);
            accepted_cancels.push(cancelled.body.clone());
        }
        let stopped = stop_application(&router, &application_id).await;
        assert_stop_admitted(case, "the teardown's", &stopped);

        // The point the client's retry lands on.
        match row.retry {
            Retry::Immediately => {}
            Retry::OnceEveryRunHasComeToRest => {
                for job_run_id in &job_run_ids {
                    poll_job_run_state(&router, case, &application_id, job_run_id, "CANCELLED")
                        .await;
                }
            }
            Retry::OnceTheApplicationHasStopped => {
                poll_application_state(&router, case, &application_id, "STOPPED").await;
            }
        }

        // The retry: the same legs again. Each cancel is answered exactly as the accepted one
        // was, and leaves the run cancelled rather than restarting its cancellation.
        for (job_run_id, accepted) in job_run_ids.iter().zip(&accepted_cancels) {
            let again = cancel_job_run(&router, &application_id, job_run_id, row.grace).await;
            assert_cancel_accepted(case, "the retried", &again, &application_id, job_run_id);
            assert_eq!(
                &again.body, accepted,
                "case {case:?}: the retried CancelJobRun of {job_run_id} must answer what the \
                 accepted one answered ({accepted:?}), got {:?}",
                again.body
            );
            let read = get_job_run(&router, &application_id, job_run_id).await;
            let state = read
                .at("/jobRun/state")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                CANCELLED_JOB_RUN_STATES.contains(&state.as_str()),
                "case {case:?}: the run {job_run_id} must stay cancelled across the retried \
                 cancel, got {state:?}"
            );
        }
        // ... and the retried stop is admitted on exactly the runs the first one was admitted
        // on, rather than refused for the runs whose cancel this service accepted.
        let again = stop_application(&router, &application_id).await;
        assert_stop_admitted(case, "the retried", &again);

        // The teardown resolves all the same: the application reaches the terminal `STOPPED`
        // the ACCEPTED STOP owes it — not the idle auto-stop's — and is deletable from there.
        let at_rest = poll_application_state(&router, case, &application_id, "STOPPED").await;
        let details = at_rest
            .at("/application/stateDetails")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_ne!(
            details, AUTO_STOPPED_STATE_DETAILS,
            "case {case:?}: the STOPPED the retried teardown converged on must be the accepted \
             stop's, got {details:?}"
        );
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
