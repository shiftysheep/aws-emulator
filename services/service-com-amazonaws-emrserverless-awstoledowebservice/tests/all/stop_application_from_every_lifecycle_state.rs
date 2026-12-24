// SPDX-License-Identifier: CC0-1.0

//! `StopApplication` judged over the APPLICATION's own lifecycle state: the second half of
//! the documented teardown.
//!
//! RULE: once no job run of the application holds work open — a run has finished, or its
//! `CancelJobRun` has been ACCEPTED ("All scheduled and running jobs must be completed or
//! cancelled before stopping an application") — a stop is admitted from WHATEVER lifecycle
//! state the caller presents the application in, carries it to the terminal `STOPPED` on its
//! own within a span a polling client observes, and leaves it deletable; and a stop repeated
//! while the first is still in flight, or after it has settled, is the `@idempotent` 200 that
//! changes nothing. Nothing about the state the application is coming FROM is a precondition:
//! `StopApplication` models only `InternalServerException`, `ResourceNotFoundException` and
//! `ValidationException`, and documents exactly one precondition, which is about its jobs.
//!
//! That matters for the teardown this service exists to serve: a client that submits work to
//! an application it never started itself — the submits start it through
//! `autoStartConfiguration`, whose `enabled` defaults to true — issues its cancels and its
//! stop while the application is still on its way up, so a stop refused on the state the
//! application happens to be standing in leaves it non-terminal past any deadline and leaks a
//! billable application.
//!
//! The rows differ along what the rule generalises over: the lifecycle state the stop is
//! issued in (never started, a start still in flight, fully started, started by the
//! submissions themselves), how many job runs the application holds whose cancellation has
//! been accepted (none, one, six), and who started the application. Every cancel asks for the
//! longest shutdown grace the service admits, so a row with runs is admitted on the ACCEPTED
//! cancel and never on a terminal state that happened to fall due — which the row checks by
//! reading the runs back as `CANCELLING` after the application has already stopped.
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

/// The query string every cancel of a row with runs carries: the longest shutdown grace the
/// service admits, so the cancelled runs are still `CANCELLING` for the whole case and a stop
/// that is admitted is admitted on the ACCEPTED cancel.
const LONGEST_GRACE: &str = "?shutdownGracePeriodInSeconds=1800";

/// What the row does about `StartApplication` before it tears the application down.
#[derive(Clone, Copy, Debug)]
enum Start {
    /// Nothing: the application is torn down from the state the create left it in, or from
    /// whatever the row's own submissions started it into.
    Nothing,
    /// A start is issued and NOT waited for, so the stop reaches an application whose start the
    /// clock has not finished.
    StillInFlight,
    /// A start is issued and waited for, so the stop reaches a running application.
    Settled,
}

/// One row: the lifecycle state the stop is issued in, how many runs the application holds,
/// and the states the application may legitimately report in the instant before the stop.
struct Row {
    case: &'static str,
    start: Start,
    runs: usize,
    /// Every state the application may report just before the stop. More than one where the
    /// row's state is one the clock is about to move on, so the row turns on the stop being
    /// admitted and converging rather than on how fast this host ran.
    before_the_stop: &'static [&'static str],
}

/// The rows, spanning who started the application, whether that start had finished, and how
/// much cancelled work the application holds. The states named are values of the model's
/// `ApplicationState` enum (source: `smithy_query(query="shape",shape="ApplicationState")` —
/// `CREATING`, `CREATED`, `STARTING`, `STARTED`, `STOPPING`, `STOPPED`, `TERMINATED`).
const ROWS: &[Row] = &[
    Row {
        case: "an application created and never started, holding no job runs",
        start: Start::Nothing,
        runs: 0,
        before_the_stop: &["CREATED"],
    },
    Row {
        case: "an application whose start is still in flight",
        start: Start::StillInFlight,
        runs: 0,
        before_the_stop: &["STARTING", "STARTED"],
    },
    Row {
        case: "a started application holding one run whose cancel was accepted",
        start: Start::Settled,
        runs: 1,
        before_the_stop: &["STARTED"],
    },
    Row {
        case: "an application started by its own six submissions, every cancel accepted",
        start: Start::Nothing,
        runs: 6,
        before_the_stop: &["CREATED", "STARTING", "STARTED"],
    },
];

/// Poll `GetApplication` until the application reports `want`.
async fn poll_until_state(router: &MultiServiceRouter, case: &str, application_id: &str, want: &str) {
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
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application must reach {want:?}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state the application reports now.
async fn application_state(router: &MultiServiceRouter, case: &str, application_id: &str) -> String {
    let answer = get_application(router, application_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetApplication expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .at("/application/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The state one job run reports now.
async fn job_run_state(router: &MultiServiceRouter, application_id: &str, job_run_id: &str) -> String {
    get_job_run(router, application_id, job_run_id)
        .await
        .at("/jobRun/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Assert one accepted stop: the 200 the operation models and the EMPTY output shape it
/// documents.
fn assert_accepted_stop(case: &str, what: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {what} expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.body.is_null()
            || answer
                .body
                .as_object()
                .is_some_and(serde_json::Map::is_empty),
        "case {case:?}: {what} answers StopApplication's empty output shape, got {:?}",
        answer.body
    );
}

/// The whole table: the teardown resolves from every lifecycle state a client can present the
/// application in, and a repeated stop is the idempotent no-op.
#[tokio::test]
async fn an_accepted_stop_reaches_stopped_from_every_lifecycle_state() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();

        let created = create_application(&router, minimal_create("tok-stop-state")).await;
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

        match row.start {
            Start::Nothing => {}
            Start::StillInFlight => {
                let started = start_application(&router, &application_id).await;
                assert_eq!(
                    started.status, 200,
                    "case {case:?}: StartApplication expected 200, got {} with {:?}",
                    started.status, started.body
                );
            }
            Start::Settled => {
                let started = start_application(&router, &application_id).await;
                assert_eq!(
                    started.status, 200,
                    "case {case:?}: StartApplication expected 200, got {} with {:?}",
                    started.status, started.body
                );
                poll_until_state(&router, case, &application_id, "STARTED").await;
            }
        }

        // The work the teardown cancels. A row that issues no start of its own leaves these
        // submissions to start the application, which `autoStartConfiguration` is what admits.
        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.runs);
        for ordinal in 0..row.runs {
            let submitted = start_job_run(
                &router,
                &application_id,
                minimal_job_run(&format!("job-stop-state-{ordinal}")),
            )
            .await;
            assert_eq!(
                submitted.status, 200,
                "case {case:?}: StartJobRun {ordinal} expected 200, got {} with {:?}",
                submitted.status, submitted.body
            );
            let id = submitted
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !job_run_ids.contains(&id),
                "case {case:?}: StartJobRun {ordinal} must mint a distinct job run id, got {id:?} \
                 again among {job_run_ids:?}"
            );
            job_run_ids.push(id);
        }

        // Every run's cancellation is ACCEPTED, and each run reads back as cancelling: the
        // terminal state the clock still owes it is this service's own bookkeeping.
        for (ordinal, job_run_id) in job_run_ids.iter().enumerate() {
            let cancelled =
                cancel_job_run(&router, &application_id, job_run_id, LONGEST_GRACE).await;
            assert_eq!(
                cancelled.status, 200,
                "case {case:?}: CancelJobRun {ordinal} expected 200, got {} with {:?}",
                cancelled.status, cancelled.body
            );
            let state = job_run_state(&router, &application_id, job_run_id).await;
            assert_eq!(
                state, "CANCELLING",
                "case {case:?}: job run {ordinal} keeps the grace period its caller asked for, \
                 got {state:?}"
            );
        }

        let before = application_state(&router, case, &application_id).await;
        assert!(
            row.before_the_stop.contains(&before.as_str()),
            "case {case:?}: the stop must reach the application in one of {:?}, got {before:?}",
            row.before_the_stop
        );

        let stopped = stop_application(&router, &application_id).await;
        assert_accepted_stop(case, "StopApplication", &stopped);

        // A client that retries the stop while it is still in flight is answered the same way
        // and restarts nothing.
        let retried = stop_application(&router, &application_id).await;
        assert_accepted_stop(case, "a StopApplication retried in flight", &retried);

        // The accepted stop carries the application to the terminal state on its own.
        poll_until_state(&router, case, &application_id, "STOPPED").await;

        let after_rest = stop_application(&router, &application_id).await;
        assert_accepted_stop(case, "a StopApplication on a stopped application", &after_rest);
        let settled = application_state(&router, case, &application_id).await;
        assert_eq!(
            settled, "STOPPED",
            "case {case:?}: a repeated stop must leave the application stopped, got {settled:?}"
        );

        // ... and the runs are STILL cancelling, so the stop was admitted on the accepted
        // cancel rather than on a terminal state that fell due.
        for (ordinal, job_run_id) in job_run_ids.iter().enumerate() {
            let state = job_run_state(&router, &application_id, job_run_id).await;
            assert_eq!(
                state, "CANCELLING",
                "case {case:?}: job run {ordinal} must still be cancelling after the stop, got \
                 {state:?}"
            );
        }

        let deleted = delete_application(&router, &application_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        let gone = get_application(&router, &application_id).await;
        assert_eq!(
            gone.at("/application/state"),
            json!("TERMINATED"),
            "case {case:?}: the deleted application must report the terminal state, got {:?}",
            gone.at("/application/state")
        );
    }
}
