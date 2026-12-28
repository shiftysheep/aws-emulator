// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENTED TEARDOWN WITH DUPLICATE COPIES OF EACH LEG IN FLIGHT TOGETHER: what a client
//! whose parallel workers, retrying SDK or two concurrent destroys issue at the same instant.
//!
//! RULE: a job run counts as cancelled for `StopApplication`'s documented precondition ("All
//! scheduled and running jobs must be completed or cancelled before stopping an application")
//! from the instant its `CancelJobRun` is ACCEPTED — the `JobRunState` enum lists the in-flight
//! `CANCELLING` ahead of the terminal `CANCELLED` — and both legs are `@idempotent`
//! (`smithy_query(query="operation",operation="CancelJobRun,StopApplication")`), so copies of
//! ONE leg are each answered the way that leg is answered once, whether the client issued them
//! one after another or all at the same instant: every copy of a cancel answers 200 with the
//! run's own `applicationId` / `jobRunId` and leaves ONE cancellation on the run, every copy of
//! the stop answers 200 with its empty output shape, the application reaches the terminal
//! `STOPPED` the ACCEPTED STOP owes it, no leg mints work of its own, and the application is
//! deletable from there.
//!
//! That is the dimension the suites beside this one do not span: `teardown_retried_legs.rs`
//! issues each duplicate leg AFTER the first was answered, and
//! `concurrent_submission_teardown.rs`, `teardown_under_concurrent_reads.rs` and
//! `stop_application_after_cancel.rs` issue every leg of the teardown exactly once — so nothing
//! pins that duplicate copies of one leg RACING each other are answered as that leg is, rather
//! than one copy refusing the run its sibling has just cancelled, restarting the grace the
//! caller asked for, or leaving the application short of `STOPPED`.
//!
//! The rows differ along what the rule generalises over: how many runs the teardown cancels
//! (one, a few, the handful a concurrent client submits), how many copies of each leg are in
//! flight together (two, three), how long the caller asked the cancellation to take — a
//! shutdown grace far longer than the whole suite, so a row admitted there is admitted on the
//! ACCEPTED cancel and not on a terminal state that happened to fall due — and who started the
//! application (`StartApplication`, or the submissions themselves through
//! `autoStartConfiguration`).
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`),
//! each burst of copies really is in flight together (one task per call on a multi-threaded
//! runtime), and every wait is on a CONDITION, polled for until it holds or a generous deadline
//! passes: nothing here waits a span out and nothing asserts on elapsed time.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::json;

use super::application_lifecycle::{
    create_application, delete_application, emulator, get_application, matches_resource_id,
    start_application,
};
use super::concurrent_submission_teardown::{
    auto_starting_create, cancel_together, job_run_state, listed_job_run_ids, poll_until_state,
    stop_fleet_together, submission, submit_together,
};

/// The query string every cancel of a row that asks for one carries: the longest shutdown grace
/// the service admits, so the cancelled runs are still `CANCELLING` for the whole case and a
/// stop that is admitted is admitted on the ACCEPTED cancel.
const LONGEST_GRACE: &str = "?shutdownGracePeriodInSeconds=1800";

/// The `JobRunState` values a run whose cancellation has been ACCEPTED stands in: the in-flight
/// value and the terminal one it is owed. Source: the `JobRunState` enum
/// (`smithy_query(query="shape",shape="JobRunState")`), written out here rather than imported
/// from `src/`, so a wrong set there cannot make this suite pass.
const CANCELLED_JOB_RUN_STATES: &[&str] = &["CANCELLING", "CANCELLED"];

/// The `stateDetails` an application the service stopped ITSELF — for sitting idle past the idle
/// timeout its `autoStopConfiguration` names — reports. Written out here rather than read from
/// `crate::state`, so this suite tells the two routes to `STOPPED` apart whatever `src/` says:
/// the `STOPPED` these teardowns converge on must be the accepted stop's.
const AUTO_STOPPED_STATE_DETAILS: &str =
    "Application stopped automatically after being idle past its configured idle timeout.";

/// One row: how many runs the teardown cancels, how many copies of each leg go in flight
/// together, the query every cancel carries, and who starts the application.
struct Row {
    case: &'static str,
    runs: usize,
    /// How many copies of EACH leg are issued at the same instant.
    copies: usize,
    grace: &'static str,
    /// Whether the application is left at `CREATED` for the submits to start it.
    started_by_the_submits: bool,
}

/// The rows, spanning how much work the teardown tears down, how many copies of each leg race
/// each other, the wait the caller asks each cancellation to take, and who started the
/// application.
const ROWS: &[Row] = &[
    Row {
        case: "one run, both legs issued twice at the same instant",
        runs: 1,
        copies: 2,
        grace: "",
        started_by_the_submits: false,
    },
    Row {
        case: "three runs, every leg issued three times at the same instant, each cancel asking \
               for the longest shutdown grace the service admits",
        runs: 3,
        copies: 3,
        grace: LONGEST_GRACE,
        started_by_the_submits: false,
    },
    Row {
        case: "six runs started by the submissions themselves, every leg issued twice at the \
               same instant",
        runs: 6,
        copies: 2,
        grace: LONGEST_GRACE,
        started_by_the_submits: true,
    },
];

/// The whole table: duplicate copies of each teardown leg, in flight together, are each
/// answered as that leg is answered once, and the teardown still resolves to a `STOPPED`,
/// deletable application holding exactly the runs its client submitted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duplicate_copies_of_each_teardown_leg_in_flight_together_are_each_answered() {
    for row in ROWS {
        let case = row.case;
        let router = Arc::new(emulator());

        let created =
            create_application(&router, auto_starting_create("tok-duplicate", false)).await;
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
        if !row.started_by_the_submits {
            let started = start_application(&router, &application_id).await;
            assert_eq!(
                started.status, 200,
                "case {case:?}: StartApplication expected 200, got {} with {:?}",
                started.status, started.body
            );
            poll_until_state(&router, case, &application_id, "STARTED").await;
        }

        // The work the teardown tears down: one job run per submission, each with its own
        // `clientToken`.
        let bodies = (0..row.runs)
            .map(|ordinal| submission(&format!("duplicate-{ordinal}"), ordinal))
            .collect();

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
                "case {case:?}: StartJobRun {ordinal} must mint a distinct job run id, got \
                 {id:?} again among {job_run_ids:?}"
            );
            job_run_ids.push(id);
        }
        let submitted: BTreeSet<String> = job_run_ids.iter().cloned().collect();

        // Every copy of every cancel goes in flight together, interleaved so the copies of ONE
        // run's cancellation really race each other rather than following one another.
        let mut cancels: Vec<String> = Vec::with_capacity(row.runs * row.copies);
        for _ in 0..row.copies {
            cancels.extend(job_run_ids.iter().cloned());
        }
        let cancelled = cancel_together(&router, &application_id, &cancels, row.grace).await;
        for (index, answer) in cancelled.iter().enumerate() {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: the CancelJobRun copy {index} expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.at("/applicationId"),
                json!(application_id),
                "case {case:?}: the CancelJobRun copy {index} must answer the required \
                 applicationId, got {:?}",
                answer.at("/applicationId")
            );
            assert_eq!(
                answer.at("/jobRunId"),
                json!(cancels[index]),
                "case {case:?}: the CancelJobRun copy {index} must answer the required jobRunId, \
                 got {:?}",
                answer.at("/jobRunId")
            );
        }

        // One cancellation is what the copies together left on each run: a run whose caller
        // asked for a grace longer than this suite is still CANCELLING, so no copy forced the
        // terminal state and no copy moved the run back out of its cancellation.
        for (ordinal, job_run_id) in job_run_ids.iter().enumerate() {
            let state = job_run_state(&router, &application_id, job_run_id).await;
            assert!(
                CANCELLED_JOB_RUN_STATES.contains(&state.as_str()),
                "case {case:?}: job run {ordinal} must be cancelled by the copies of its cancel, \
                 got {state:?}"
            );
            if row.grace == LONGEST_GRACE {
                assert_eq!(
                    state, "CANCELLING",
                    "case {case:?}: job run {ordinal} keeps the grace period its caller asked \
                     for, got {state:?}"
                );
            }
        }

        // Every copy of the stop, in flight together, is the admitted 200 with the empty output
        // shape the operation models.
        // `stop_fleet_together` asks every application it is given to stop at once, so a list
        // naming ONE application `copies` times is that many copies of its stop in flight
        // together.
        let copies = vec![application_id.clone(); row.copies];
        let stops = stop_fleet_together(&router, &copies).await;
        for (index, answer) in stops.iter().enumerate() {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: the StopApplication copy {index} must be admitted once every \
                 cancel was accepted, got {} with {:?}",
                answer.status, answer.body
            );
            assert!(
                answer.body.is_null()
                    || answer
                        .body
                        .as_object()
                        .is_some_and(serde_json::Map::is_empty),
                "case {case:?}: the StopApplication copy {index} answers the empty output shape, \
                 got {:?}",
                answer.body
            );
        }

        // The accepted stop carries the application to STOPPED on its own, and it is THAT stop
        // the application reports reaching it by rather than an idle auto-stop.
        poll_until_state(&router, case, &application_id, "STOPPED").await;
        let details = get_application(&router, &application_id)
            .await
            .at("/application/stateDetails")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_ne!(
            details, AUTO_STOPPED_STATE_DETAILS,
            "case {case:?}: the application must report reaching STOPPED by the stop its client \
             asked for, got {details:?}"
        );

        // No copy of any leg minted work of its own: the application still holds exactly the
        // runs its client submitted, and every run it cancelled still carries the ONE
        // cancellation the copies left on it — a grace longer than this suite is still running,
        // so no copy restarted it and the stop was admitted on the ACCEPTED cancel.
        let listed = listed_job_run_ids(&router, case, &application_id).await;
        assert_eq!(
            listed, submitted,
            "case {case:?}: ListJobRuns must report exactly the submitted runs, expected \
             {submitted:?}, got {listed:?}"
        );
        if row.grace == LONGEST_GRACE {
            for (ordinal, job_run_id) in job_run_ids.iter().enumerate() {
                let state = job_run_state(&router, &application_id, job_run_id).await;
                assert_eq!(
                    state, "CANCELLING",
                    "case {case:?}: job run {ordinal} must still be cancelling once the \
                     application has stopped, got {state:?}"
                );
            }
        }

        // ... and the stopped application is deletable.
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
