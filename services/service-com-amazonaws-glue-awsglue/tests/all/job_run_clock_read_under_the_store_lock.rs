// SPDX-License-Identifier: CC0-1.0

//! The instant a job-run operation reasons with is the instant at which it holds the store.
//!
//! RULE: every operation that materialises what the CLOCK already owed a job run reads the
//! clock where it reads the store — while the store guard is held, after every wait the call
//! makes — and uses that ONE instant both for what it settles and for what it writes.
//! Acquiring that guard blocks for an unbounded time (every call of this service takes the
//! same one, and a job-run call also performs the script executions the service owes before it
//! reads), so an instant sampled before the acquisition describes a store the call has not
//! reached yet: a run whose `RUNNING`, terminal or `TIMEOUT` instant fell due while the call
//! waited would be reported in the state it had BEFORE that instant — a client polling such a
//! run sees it frozen in `STARTING` or `RUNNING` for as long as the store stays busy — and a
//! stop submitted by such a call would be accepted for a run the clock had already finished,
//! putting a finished run back into `STOPPING`.
//!
//! The states are the modelled `JobRunState` enum
//! (`smithy_query(query="shape",shape="JobRunState",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")`):
//! `STARTING`, `RUNNING` and the terminal members a run comes to rest in, with `TIMEOUT` the one
//! "the maximum time that a job run can consume resources before it is terminated and enters
//! TIMEOUT status" leaves a run in (`JobRun$Timeout`).
//!
//! Each test holds the store lock from another thread across the window the due instant falls
//! in, so the call under test is forced to wait through it; the holder keeps the lock strictly
//! longer than that window, so what each case observes is the same on an idle host and on a
//! loaded one, and nothing here asserts on elapsed time. The first table spans every job-run
//! READ against every transition the clock owes a run; the second drives the STOP, whose
//! decision is read off the state the run is in.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness.

use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::JOB_RUN_CANNOT_BE_STOPPED;
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, JOB_RUN_STATE_RUNNING, JOB_RUN_STATE_SUCCEEDED,
    JOB_RUN_STATE_TIMEOUT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::{create_and_start, emulator_with_engine, get_run};
use crate::wire::{ok, REGION};

/// How far out the due instant under test is armed: the window the store lock is then held
/// across, so a call that samples the clock before taking the guard reads an instant before
/// that instant and a call that samples while holding the guard reads one after it.
const MARGIN: Duration = Duration::from_millis(150);

/// How long the lock is held from the other thread. Strictly longer than [`MARGIN`], so the
/// instant the holder releases the lock is always past the armed due instant whatever the
/// machine's speed — which is why these cases need no slack of their own.
const HOLD: Duration = Duration::from_millis(600);

/// An instant far enough out that nothing else the run is owed falls due during a case.
fn far_out() -> SystemTime {
    SystemTime::now() + Duration::from_secs(3600)
}

/// What the clock owes the run a case drives, which is also what the call under test has to
/// report once it reaches the store.
#[derive(Debug, Clone, Copy)]
enum Owed {
    /// The state a run whose script is running is in, owed one span after the start.
    Running,
    /// The state the run comes to REST in, owed after it has been running.
    Rest,
    /// The state its own `Timeout` leaves it in: "the maximum time that a job run can consume
    /// resources before it is terminated and enters `TIMEOUT` status" (`JobRun$Timeout`).
    Timeout,
}

impl Owed {
    /// The `JobRunState` the run must be reported in once the call reaches the store.
    fn state(self) -> &'static str {
        match self {
            Owed::Running => JOB_RUN_STATE_RUNNING,
            Owed::Rest => JOB_RUN_STATE_SUCCEEDED,
            Owed::Timeout => JOB_RUN_STATE_TIMEOUT,
        }
    }
}

/// The job-run READ a case drives.
#[derive(Debug, Clone, Copy)]
enum Read {
    /// The read of ONE run.
    GetJobRun,
    /// The read of a job's whole run history.
    GetJobRuns,
}

/// Arm `run_id` of `job` so that `owed` falls due [`MARGIN`] from now and nothing else does.
///
/// The run no longer owes its script an execution: what each case is about is the CLOCK's own
/// transition, so nothing of the execution path takes part in it. The ONE execution the start
/// already handed off cannot decide a case either: whatever it had recorded is cleared here,
/// and a state it records after this point is owed a span of its own and so falls due well
/// past the window below.
fn arm(
    engine: &Arc<engine::InMemoryEngine>,
    job: &str,
    run_id: &str,
    owed: Owed,
    case: &str,
) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let entry = store
        .job_mut(REGION, job)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the job {job:?}"));
    let run = entry
        .run_mut(run_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the run {run_id:?}"));
    let due = SystemTime::now() + MARGIN;
    run.awaiting_script = false;
    run.rests_at = None;
    run.rests_in = None;
    run.rests_error = None;
    match owed {
        Owed::Running => {
            run.settles_at = Some(due);
            run.settles_to = JOB_RUN_STATE_RUNNING.to_string();
            run.settles_error = None;
            run.times_out_at = Some(far_out());
        }
        Owed::Rest => {
            run.state = JOB_RUN_STATE_RUNNING.to_string();
            run.settles_at = Some(due);
            run.settles_to = JOB_RUN_STATE_SUCCEEDED.to_string();
            run.settles_error = None;
            run.times_out_at = Some(far_out());
        }
        Owed::Timeout => {
            run.state = JOB_RUN_STATE_RUNNING.to_string();
            run.settles_at = None;
            run.times_out_at = Some(due);
        }
    }
}

/// The store lock, held from another thread until it has been held for [`HOLD`].
struct LockHold {
    handle: JoinHandle<()>,
}

impl LockHold {
    /// Wait for the holder to let go.
    fn released(self, case: &str) {
        self.handle
            .join()
            .unwrap_or_else(|_| panic!("case {case:?}: the lock-holding thread panicked"));
    }
}

/// Take the store lock from another thread and keep it for [`HOLD`].
///
/// Returns once the lock is really held, so the call issued next waits for it rather than
/// racing it.
fn hold_store_lock(engine: &Arc<engine::InMemoryEngine>, case: &str) -> LockHold {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let (acquired, held) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let guard = state.lock();
        acquired
            .send(())
            .expect("report that the store lock is held");
        std::thread::sleep(HOLD);
        drop(guard);
    });
    held.recv()
        .unwrap_or_else(|_| panic!("case {case:?}: the store lock was never taken"));
    LockHold { handle }
}

/// The `JobRunState` `read` reports for `run_id` of `job`, driven over the wire.
async fn reported_state(
    router: &MultiServiceRouter,
    read: Read,
    job: &str,
    run_id: &str,
    case: &str,
) -> String {
    let run = match read {
        Read::GetJobRun => get_run(router, job, run_id).await,
        Read::GetJobRuns => {
            let page = ok(router, "GetJobRuns", &json!({ "JobName": job })).await;
            page.get("JobRuns")
                .and_then(Value::as_array)
                .and_then(|runs| {
                    runs.iter()
                        .find(|run| run.get("Id").and_then(Value::as_str) == Some(run_id))
                        .cloned()
                })
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the history must list the run {run_id:?}, got {page}")
                })
        }
    };
    run.get("JobRunState")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a reported run carries its state, got {run}"))
        .to_string()
}

/// Create a job and start one run of it, which a case then arms the clock-owed transition it
/// is about on.
async fn started_run(router: &MultiServiceRouter, job: &str) -> String {
    create_and_start(
        router,
        job,
        json!({ "ExecutionProperty": { "MaxConcurrentRuns": 5 } }),
    )
    .await
}

/// A READ that waited for the store reports the state the clock had reached by the time it
/// read the store, for every job-run read and every transition the clock owes a run.
#[tokio::test]
async fn a_read_that_waited_for_the_store_reports_what_the_clock_had_reached() {
    let reads = [
        ("the read of one run", Read::GetJobRun),
        ("the read of the run history", Read::GetJobRuns),
    ];
    let owed_rows = [
        ("the state a running run is in", Owed::Running),
        ("the state the run comes to rest in", Owed::Rest),
        ("the state its own Timeout leaves it in", Owed::Timeout),
    ];

    for (read_case, read) in reads {
        for (owed_case, owed) in owed_rows {
            let case = format!("{read_case} with {owed_case} owed");
            let (router, engine) = emulator_with_engine();
            let job = "clock-under-lock";
            let run_id = started_run(&router, job).await;
            arm(&engine, job, &run_id, owed, &case);

            // The call is made while the store is held by another thread, so it reaches the
            // records only after the armed instant has passed.
            let hold = hold_store_lock(&engine, &case);
            let reported = reported_state(&router, read, job, &run_id, &case).await;
            hold.released(&case);

            assert_eq!(
                reported,
                owed.state(),
                "case {case:?}: a read that waited for the store must report the state the \
                 clock had reached when it read the store, expected {}, got {reported:?}",
                owed.state()
            );
        }
    }
}

/// A STOP that waited for the store finds a run the clock had already finished FINISHED: the
/// submission is refused for it, and the run keeps the terminal state it reached.
///
/// The rows are the two ways the clock brings a run to rest on its own: the state its
/// execution came to, and the state its own `Timeout` leaves it in.
#[tokio::test]
async fn a_stop_that_waited_for_the_store_takes_no_run_the_clock_had_finished() {
    let rows = [
        ("the run's own rest", Owed::Rest),
        ("the run's own Timeout", Owed::Timeout),
    ];

    for (index, (owed_case, owed)) in rows.into_iter().enumerate() {
        let case = format!("a stop submitted while the store was held across {owed_case}");
        let (router, engine) = emulator_with_engine();
        let job = format!("stop-under-lock-{index}");
        let run_id = started_run(&router, &job).await;
        arm(&engine, &job, &run_id, owed, &case);

        let hold = hold_store_lock(&engine, &case);
        let answer = ok(
            &router,
            "BatchStopJobRun",
            &json!({ "JobName": job, "JobRunIds": [run_id] }),
        )
        .await;
        hold.released(&case);

        let submissions = answer
            .get("SuccessfulSubmissions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            submissions.is_empty(),
            "case {case:?}: a run the clock had already finished takes no stop, got {answer}"
        );
        let errors = answer
            .get("Errors")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: the run is reported as one that cannot be stopped, got {answer}"
        );
        assert_eq!(
            errors[0]
                .get("ErrorDetail")
                .and_then(|detail| detail.get("ErrorMessage"))
                .and_then(Value::as_str),
            Some(JOB_RUN_CANNOT_BE_STOPPED),
            "case {case:?}: expected the state-conflict sentence, got {answer}"
        );
        let run = get_run(&router, &job, &run_id).await;
        assert_eq!(
            run.get("JobRunState").and_then(Value::as_str),
            Some(owed.state()),
            "case {case:?}: the run keeps the terminal state the clock gave it, got {run}"
        );
    }
}
