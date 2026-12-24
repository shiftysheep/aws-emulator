// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENTED TEARDOWN, with the submissions it tears down IN FLIGHT AT ONCE.
//!
//! RULE: however many job runs a client submits CONCURRENTLY to one application, each
//! submission carrying its own `clientToken` is answered with a job run of its own, every one
//! of them is reported by `ListJobRuns`, and the documented teardown then resolves — once
//! every run's `CancelJobRun` has been ACCEPTED, `StopApplication` is admitted ("All
//! scheduled and running jobs must be completed or cancelled before stopping an
//! application"), the application reaches the terminal `STOPPED` on the clock the accepted
//! stop started, and `DeleteApplication` is accepted on it.
//!
//! The rows differ along what the rule generalises over: HOW MANY submissions are in flight
//! at once (one, a pair, six, and more than the number of owed executions one call takes on),
//! whether the application was already `STARTED` or is started BY the concurrent submits
//! through `autoStartConfiguration`, how long the caller asked the cancellations to take — a
//! shutdown grace far longer than the whole suite, so a row that is admitted is admitted on the
//! ACCEPTED cancel and not on a terminal state that happened to fall due — and whether the
//! application's idle auto-stop is configured OFF, which is what tells the two routes to
//! `STOPPED` apart: every row reads the stopped application back and requires that the state its
//! client polled for is the ACCEPTED STOP's and not an idle auto-stop's.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`),
//! each burst of calls really is in flight together (one task per call on a multi-threaded
//! runtime), and every wait is on a CONDITION, polled for until it holds or a generous
//! deadline passes: nothing here waits a span out and nothing asserts on elapsed time.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator, get_application,
    list_job_runs, matches_resource_id, start_application, start_job_run, stop_application, Answer,
    EXECUTION_ROLE,
};

/// How long a case polls for a state before it gives up. Generous: every state polled for
/// here is owed within one clock-owed transition span, so this budget is only ever spent on a
/// host that has stopped making progress.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a case looks again while it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `stateDetails` an application the service stopped ITSELF — for sitting idle past the idle
/// timeout its `autoStopConfiguration` names — reports. Written out here rather than read from
/// `crate::state`, so this suite tells the two routes to `STOPPED` apart whatever `src/` says:
/// the `STOPPED` the teardown converges on must be the accepted stop's.
const AUTO_STOPPED_STATE_DETAILS: &str =
    "Application stopped automatically after being idle past its configured idle timeout.";

/// One row: how many submissions are in flight together, whether the application is started
/// by them, and the query string every cancel of the row carries.
struct Row {
    case: &'static str,
    runs: usize,
    /// Whether the application is left at `CREATED` for the submits to start it.
    started_by_the_submits: bool,
    grace: &'static str,
    /// Whether the application is created with its idle auto-stop configured OFF, so the only
    /// route to `STOPPED` the row leaves open is the stop the teardown asks for.
    auto_stop_disabled: bool,
}

/// The rows, spanning the number of concurrent submissions, who starts the application, and
/// the wait the caller asks each cancellation to take.
const ROWS: &[Row] = &[
    Row {
        case: "one submission on an application already started",
        runs: 1,
        started_by_the_submits: false,
        grace: "",
        auto_stop_disabled: false,
    },
    Row {
        case: "two submissions in flight at once",
        runs: 2,
        started_by_the_submits: false,
        grace: "",
        auto_stop_disabled: false,
    },
    Row {
        case: "six submissions in flight at once, started by the submits themselves",
        runs: 6,
        started_by_the_submits: true,
        grace: "",
        auto_stop_disabled: false,
    },
    Row {
        // More submissions at once than the number of owed executions any one call takes on,
        // so the runs cannot all have been handed off by the calls that submitted them.
        case: "nine submissions in flight at once, cancelled with the longest shutdown grace \
               the service admits",
        runs: 9,
        started_by_the_submits: true,
        grace: "?shutdownGracePeriodInSeconds=1800",
        auto_stop_disabled: false,
    },
    Row {
        // Nothing but the accepted stop can take this application to `STOPPED`: its idle
        // auto-stop is configured off and every run is cancelled with a grace that outlasts the
        // case, so a row that converges here converges on the stop the client asked for.
        case: "three submissions on an application whose idle auto-stop is configured off",
        runs: 3,
        started_by_the_submits: true,
        grace: "?shutdownGracePeriodInSeconds=1800",
        auto_stop_disabled: true,
    },
];

/// A `CreateApplication` body whose `autoStartConfiguration` is enabled, which is what lets a
/// submit start the application it reaches, and whose `autoStopConfiguration` the row decides.
fn auto_starting_create(token: &str, row: &Row) -> serde_json::Value {
    let mut body = json!({
        "clientToken": token,
        "releaseLabel": "emr-7.0.0",
        "type": "SPARK",
        "autoStartConfiguration": { "enabled": true },
    });
    if row.auto_stop_disabled {
        body["autoStopConfiguration"] = json!({ "enabled": false });
    }
    body
}

/// A `StartJobRun` body whose entry point names an object no bucket of this emulator holds:
/// the work is submitted for real and the object store answers about it, which is the
/// submission the teardown under test cancels.
fn submission(token: &str, ordinal: usize) -> serde_json::Value {
    json!({
        "clientToken": token,
        "executionRoleArn": EXECUTION_ROLE,
        "jobDriver": {
            "sparkSubmit": { "entryPoint": format!("s3://no-such-bucket/racer-{ordinal}.py") }
        },
    })
}

/// Poll `GetApplication` until the application reports `want`.
pub(crate) async fn poll_until_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    want: &str,
) {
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

/// Every job run id `ListJobRuns` reports for an application, following the cursor it issues.
pub(crate) async fn listed_job_run_ids(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut query = String::new();
    loop {
        let answer = list_job_runs(router, application_id, &query).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: ListJobRuns expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let page = answer.at("/jobRuns");
        let summaries = page.as_array().cloned().unwrap_or_default();
        for summary in &summaries {
            let id = summary["id"].as_str().unwrap_or_default().to_string();
            assert!(
                ids.insert(id.clone()),
                "case {case:?}: ListJobRuns reported the job run {id:?} twice"
            );
        }
        match answer.at("/nextToken").as_str() {
            Some(token) if !token.is_empty() => query = format!("?nextToken={token}"),
            _ => return ids,
        }
    }
}

/// Submit one job run per body AT ONCE, and answer what each submission was answered, in the
/// order the bodies were given. Shared with the suites beside this one, so one hand-off of a
/// burst of submissions serves them all.
pub(crate) async fn submit_together(
    router: &Arc<MultiServiceRouter>,
    application_id: &str,
    bodies: Vec<serde_json::Value>,
) -> Vec<Answer> {
    let count = bodies.len();
    let tasks: Vec<_> = bodies
        .into_iter()
        .map(|body| {
            let router = Arc::clone(router);
            let application_id = application_id.to_string();
            tokio::spawn(async move { start_job_run(&router, &application_id, body).await })
        })
        .collect();
    let mut answers = Vec::with_capacity(count);
    for task in tasks {
        answers.push(task.await.expect("the submission ran to completion"));
    }
    answers
}

/// Cancel every run AT ONCE, each cancel carrying `grace` as its query string, and answer what
/// each cancellation was answered, in the same order as `job_run_ids`. Shared with the suites
/// beside this one.
pub(crate) async fn cancel_together(
    router: &Arc<MultiServiceRouter>,
    application_id: &str,
    job_run_ids: &[String],
    grace: &'static str,
) -> Vec<Answer> {
    let tasks: Vec<_> = job_run_ids
        .iter()
        .map(|job_run_id| {
            let router = Arc::clone(router);
            let application_id = application_id.to_string();
            let job_run_id = job_run_id.clone();
            tokio::spawn(async move {
                cancel_job_run(&router, &application_id, &job_run_id, grace).await
            })
        })
        .collect();
    let mut answers = Vec::with_capacity(job_run_ids.len());
    for task in tasks {
        answers.push(task.await.expect("the cancellation ran to completion"));
    }
    answers
}

/// The whole table: concurrent submissions each get their own job run, `ListJobRuns` reports
/// all of them, and the documented teardown then resolves to a `STOPPED`, deletable
/// application.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_submissions_are_each_their_own_run_and_the_teardown_resolves() {
    for row in ROWS {
        let case = row.case;
        let router = Arc::new(emulator());

        let created = create_application(&router, auto_starting_create("tok-racer", row)).await;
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

        // Every submission in flight at once answers with a job run of its own.
        let bodies = (0..row.runs)
            .map(|ordinal| submission(&format!("racer-{ordinal}"), ordinal))
            .collect();
        let answers = submit_together(&router, &application_id, bodies).await;
        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.runs);
        for (ordinal, answer) in answers.iter().enumerate() {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: StartJobRun {ordinal} expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.at("/applicationId"),
                json!(application_id),
                "case {case:?}: StartJobRun {ordinal} must answer for the application it \
                 reached, got {:?}",
                answer.at("/applicationId")
            );
            let id = answer
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                matches_resource_id(&id),
                "case {case:?}: StartJobRun {ordinal} must mint a JobRunId matching \
                 ^[0-9a-z]+$ of length 1..64, got {id:?}"
            );
            assert!(
                !job_run_ids.contains(&id),
                "case {case:?}: StartJobRun {ordinal} must mint a distinct job run id, got \
                 {id:?} again among {job_run_ids:?}"
            );
            job_run_ids.push(id);
        }
        assert_eq!(
            job_run_ids.len(),
            row.runs,
            "case {case:?}: expected {} distinct job run ids, got {job_run_ids:?}",
            row.runs
        );

        // ... and ListJobRuns reports every one of them.
        let submitted: BTreeSet<String> = job_run_ids.iter().cloned().collect();
        let listed = listed_job_run_ids(&router, case, &application_id).await;
        assert_eq!(
            listed, submitted,
            "case {case:?}: ListJobRuns must report every submitted run, expected \
             {submitted:?}, got {listed:?}"
        );

        // The documented teardown: cancel every run, then stop the application.
        let cancelled = cancel_together(&router, &application_id, &job_run_ids, row.grace).await;
        for (ordinal, answer) in cancelled.iter().enumerate() {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: CancelJobRun {ordinal} expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.at("/applicationId"),
                json!(application_id),
                "case {case:?}: CancelJobRun {ordinal} must answer the required applicationId, \
                 got {:?}",
                answer.at("/applicationId")
            );
            assert_eq!(
                answer.at("/jobRunId"),
                json!(job_run_ids[ordinal]),
                "case {case:?}: CancelJobRun {ordinal} must answer the required jobRunId, got \
                 {:?}",
                answer.at("/jobRunId")
            );
        }

        let stopped = stop_application(&router, &application_id).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: StopApplication must be admitted once every cancel was accepted, \
             got {} with {:?}",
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

        // The accepted stop carries the application to STOPPED on its own — and it is THAT stop
        // the application reports reaching it by, not an idle auto-stop (which the row with no
        // auto-stop at all could not have taken anyway).
        poll_until_state(&router, case, &application_id, "STOPPED").await;
        let details = get_application(&router, &application_id)
            .await
            .at("/application/stateDetails")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_ne!(
            details, AUTO_STOPPED_STATE_DETAILS,
            "case {case:?}: the application must report reaching STOPPED by the stop the client \
             asked for, got {details:?}"
        );

        // ... and the stopped application is then deletable.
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
