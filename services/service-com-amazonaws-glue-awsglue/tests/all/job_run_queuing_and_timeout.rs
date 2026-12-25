// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what bounds a job RUN: the `Timeout` it is held to, the concurrency it
//! is queued behind, and the capacity it may ask for.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test:
//!
//! * "Jobs must have timeout values less than 7 days or 10080 minutes" and "any existing Glue
//!   jobs that had a timeout value greater than 7 days will be defaulted to 7 days. For
//!   instance if you have specified a timeout of 20 days for a batch job, it will be stopped on
//!   the 7th day" (`StartJobRun$Timeout`) — a start asking for a longer timeout is ACCEPTED and
//!   the run is held at the published ceiling;
//! * "This is the maximum time that a job run can consume resources before it is terminated and
//!   enters `TIMEOUT` status" (`JobRun$Timeout`) — the bound is on the RUN, so a run still in
//!   flight when the instant its start made due passes is terminated then, whatever is or is
//!   not still running its script;
//! * "A value of true means job run queuing is enabled for the job run"
//!   (`StartJobRun$JobRunQueuingEnabled`) — a start that would exceed the job's
//!   `ExecutionProperty$MaxConcurrentRuns` is QUEUED when queuing is enabled for the run and
//!   refused with `ConcurrentRunsExceededException` only when it is not;
//! * auto scaling sizes a run's executors while it runs, which the `Standard` worker type has
//!   no mechanism for, so a start asking for both is refused.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the timeout
//! asked for, which member states the worker type, which map the argument comes from, and
//! whether queuing is enabled on the job or on the run.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, ENABLE_AUTO_SCALING_ARGUMENT, JOB_RUN_QUEUED_STATE_DETAIL,
    JOB_RUN_STATE_STARTING, JOB_RUN_STATE_TIMEOUT, JOB_RUN_STATE_WAITING, MAX_TIMEOUT_MINUTES,
    STANDARD_WORKER_TYPE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator_on, error_code, error_message, ok, REGION};

/// The IAM role every job of these suites runs as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/GlueJobRole";

/// The script every command of these suites points at. Nothing stages it: these suites are
/// about what the START does with a request, and a run whose script cannot be read comes to
/// rest all the same.
const SCRIPT_LOCATION: &str = "s3://etl-scripts/etl.py";

/// An emulator and the engine behind it, so a suite can move a due instant the clock has not
/// reached yet instead of waiting for it.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    (emulator_on(engine.clone()), engine)
}

/// A `CreateJob` body for `name` with `extra` applied over the three required members.
fn create_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Role": ROLE_ARN,
        "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    body
}

/// Start a run of `job` with `extra` on the start, answering the `JobRunId`.
async fn start_run(router: &MultiServiceRouter, job: &str, extra: Value) -> String {
    let mut body = json!({ "JobName": job });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    let answer = ok(router, "StartJobRun", &body).await;
    answer
        .get("JobRunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("StartJobRun must answer a JobRunId, got {answer}"))
        .to_string()
}

/// The `JobRun` `GetJobRun` reports for `run_id`.
async fn get_run(router: &MultiServiceRouter, job: &str, run_id: &str) -> Value {
    let body = ok(
        router,
        "GetJobRun",
        &json!({ "JobName": job, "RunId": run_id }),
    )
    .await;
    body.get("JobRun")
        .cloned()
        .unwrap_or_else(|| panic!("GetJobRun must report a JobRun, got {body}"))
}

/// Hold every state transition the runs of `job` are owed far out, so a suite reads a run while
/// it is still in flight however fast the host is.
fn hold_transitions_open(engine: &Arc<engine::InMemoryEngine>, job: &str) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let far_out = SystemTime::now() + Duration::from_secs(60 * 60);
    if let Some(entry) = store.job_mut(REGION, job) {
        for run in &mut entry.runs {
            if run.settles_at.is_some() {
                run.settles_at = Some(far_out);
            }
            if run.rests_at.is_some() {
                run.rests_at = Some(far_out);
            }
            run.awaiting_script = false;
        }
    }
}

/// Make the instant the runs of `job` are owed their `TIMEOUT` at PAST, so a suite reads what
/// the clock would have reached without waiting the run's whole timeout out.
fn make_timeouts_due(engine: &Arc<engine::InMemoryEngine>, job: &str) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(60);
    if let Some(entry) = store.job_mut(REGION, job) {
        for run in &mut entry.runs {
            run.times_out_at = Some(past);
        }
    }
}

/// A `Timeout` above the ceiling the service publishes is ACCEPTED and the run is held at that
/// ceiling; one inside it is held at what the start asked for.
///
/// The rows are the bounds the member publishes and values either side of them: the shortest it
/// admits, one in between, the ceiling itself, one past it and one far past it.
#[tokio::test]
async fn a_timeout_past_the_published_ceiling_is_held_at_the_ceiling() {
    let (router, engine) = emulator_with_engine();
    let job = "held-timeouts";
    ok(
        &router,
        "CreateJob",
        &create_body(job, json!({ "ExecutionProperty": { "MaxConcurrentRuns": 50 } })),
    )
    .await;

    // (the timeout the start asks for, the timeout the run is bounded by)
    let rows: [(i32, i32); 5] = [
        (1, 1),
        (60, 60),
        (MAX_TIMEOUT_MINUTES, MAX_TIMEOUT_MINUTES),
        (MAX_TIMEOUT_MINUTES + 1, MAX_TIMEOUT_MINUTES),
        (MAX_TIMEOUT_MINUTES * 3, MAX_TIMEOUT_MINUTES),
    ];
    for (asked, held) in rows {
        let run_id = start_run(&router, job, json!({ "Timeout": asked })).await;
        hold_transitions_open(&engine, job);
        let run = get_run(&router, job, &run_id).await;
        assert_eq!(
            run.get("Timeout").and_then(Value::as_i64),
            Some(i64::from(held)),
            "case a timeout of {asked}: the run must be bounded by {held} minutes, got {run}"
        );
    }
}

/// A run still in flight when the instant its own `Timeout` made due passes is TERMINATED then,
/// carrying the reason the run reports for it — and a run whose timeout is still ahead of it
/// stays in flight.
#[tokio::test]
async fn a_run_in_flight_past_its_timeout_is_terminated_in_the_timeout_state() {
    let (router, engine) = emulator_with_engine();
    let job = "timed-out";
    ok(
        &router,
        "CreateJob",
        &create_body(job, json!({ "ExecutionProperty": { "MaxConcurrentRuns": 50 } })),
    )
    .await;

    // The rows differ along the timeout the run is bounded by, which is also what the reason it
    // reports names: the shortest the model admits, an hour, and the published ceiling.
    for timeout in [1, 60, MAX_TIMEOUT_MINUTES] {
        let run_id = start_run(&router, job, json!({ "Timeout": timeout })).await;
        // Every transition held far out, so the run is in flight whatever the host did with its
        // script: what is under test is the bound on the RUN.
        hold_transitions_open(&engine, job);
        let in_flight = get_run(&router, job, &run_id).await;
        assert_eq!(
            in_flight.get("JobRunState").and_then(Value::as_str),
            Some(JOB_RUN_STATE_STARTING),
            "case a timeout of {timeout}: a run whose timeout is still ahead of it stays in \
             flight, got {in_flight}"
        );

        make_timeouts_due(&engine, job);
        let terminated = get_run(&router, job, &run_id).await;
        assert_eq!(
            terminated.get("JobRunState").and_then(Value::as_str),
            Some(JOB_RUN_STATE_TIMEOUT),
            "case a timeout of {timeout}: a run still in flight past its timeout is \
             terminated, got {terminated}"
        );
        assert_eq!(
            terminated.get("ErrorMessage").and_then(Value::as_str),
            Some(
                format!("Job run exceeded its timeout of {timeout} minutes and was terminated.")
                    .as_str()
            ),
            "case a timeout of {timeout}: the terminated run reports the bound it reached, got \
             {terminated}"
        );
        assert!(
            terminated.get("CompletedOn").is_some(),
            "case a timeout of {timeout}: a terminated run has finished, got {terminated}"
        );
        // A second read reports the same run: the terminal state is not moved again.
        let again = get_run(&router, job, &run_id).await;
        assert_eq!(
            terminated, again,
            "case a timeout of {timeout}: two reads of a terminated run agree, got \
             {terminated} and {again}"
        );
    }
}

/// A start that would exceed the job's concurrency is QUEUED when job run queuing is enabled
/// for the run, and refused with the modelled error only when it is not — and a queued run
/// reports why it is waiting.
///
/// The rows differ along WHERE the flag is stated: on the job definition, on the start, and on
/// the start overriding the definition either way ("if this field does not match the value set
/// in the job run, then the value from the job run field will be used").
#[tokio::test]
async fn a_start_past_the_concurrency_is_queued_only_where_queuing_is_enabled() {
    // (case, what the job definition states, what the start states, whether the run is queued)
    let rows: Vec<(&str, Value, Value, bool)> = vec![
        (
            "neither the job nor the start enables queuing",
            json!({}),
            json!({}),
            false,
        ),
        (
            "the job definition enables queuing",
            json!({ "JobRunQueuingEnabled": true }),
            json!({}),
            true,
        ),
        (
            "the start enables queuing",
            json!({}),
            json!({ "JobRunQueuingEnabled": true }),
            true,
        ),
        (
            "the start turns the job's queuing off",
            json!({ "JobRunQueuingEnabled": true }),
            json!({ "JobRunQueuingEnabled": false }),
            false,
        ),
        (
            "the start turns the job's queuing on",
            json!({ "JobRunQueuingEnabled": false }),
            json!({ "JobRunQueuingEnabled": true }),
            true,
        ),
    ];

    for (index, (case, definition, start, queued)) in rows.iter().enumerate() {
        let (router, engine) = emulator_with_engine();
        let job = format!("queued-{index}");
        // One concurrent run, so the SECOND start is the one the ceiling is reached on.
        let mut members = json!({ "ExecutionProperty": { "MaxConcurrentRuns": 1 } });
        if let Some(stated) = definition.as_object() {
            for (member, value) in stated {
                members[member] = value.clone();
            }
        }
        ok(&router, "CreateJob", &create_body(&job, members)).await;

        let first = start_run(&router, &job, start.clone()).await;
        // The first run is held in flight, so the second start really meets the ceiling.
        hold_transitions_open(&engine, &job);

        let mut body = json!({ "JobName": job });
        if let Some(stated) = start.as_object() {
            for (member, value) in stated {
                body[member] = value.clone();
            }
        }
        let (status, answer) = call(&router, "StartJobRun", &body).await;
        if !*queued {
            assert_eq!(
                status, 400,
                "case {case:?}: a start past the ceiling with no queuing is refused, got \
                 {status} with {answer}"
            );
            assert!(
                error_code(&answer).ends_with("ConcurrentRunsExceededException"),
                "case {case:?}: expected ConcurrentRunsExceededException, got {answer}"
            );
            assert!(
                !error_message(&answer).is_empty(),
                "case {case:?}: the refusal must say what is wrong, got {answer}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: a start past the ceiling with queuing enabled is queued, got \
             {status} with {answer}"
        );
        let second = answer
            .get("JobRunId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the queued start answers a run id"))
            .to_string();
        assert_ne!(
            first, second,
            "case {case:?}: the queued run is a run of its own"
        );

        hold_transitions_open(&engine, &job);
        let waiting = get_run(&router, &job, &second).await;
        assert_eq!(
            waiting.get("JobRunState").and_then(Value::as_str),
            Some(JOB_RUN_STATE_WAITING),
            "case {case:?}: a queued run waits for a slot, got {waiting}"
        );
        assert_eq!(
            waiting.get("StateDetail").and_then(Value::as_str),
            Some(JOB_RUN_QUEUED_STATE_DETAIL),
            "case {case:?}: a queued run reports why it is waiting, got {waiting}"
        );

        // Once the run occupying the slot has come to rest, the queued one BEGINS: the slot
        // freed the instant that run finished, so a later read reports what the clock reached.
        {
            let state = engine.state::<ComAmazonawsGlueAwsglueState>();
            let mut store = state.lock();
            let entry = store
                .job_mut(REGION, &job)
                .unwrap_or_else(|| panic!("case {case:?}: the store holds the job"));
            let past = SystemTime::now() - Duration::from_secs(1);
            for run in &mut entry.runs {
                if run.id == first {
                    run.settles_at = Some(past);
                    run.settles_to = "SUCCEEDED".to_string();
                    run.rests_at = None;
                    run.rests_in = None;
                }
            }        }
        let begun = get_run(&router, &job, &second).await;
        assert_eq!(
            begun.get("JobRunState").and_then(Value::as_str),
            Some(JOB_RUN_STATE_STARTING),
            "case {case:?}: the queued run begins once the slot it waited for freed, got {begun}"
        );
        assert_eq!(
            begun.get("StateDetail"),
            None,
            "case {case:?}: a run that has begun is waiting for nothing, got {begun}"
        );
    }
}

/// A start whose run would use AUTO SCALING on the `Standard` worker type is refused, and the
/// same start on a worker type that supports it is served.
///
/// The rows differ along which member states the worker type (the start's own, the job
/// definition's), which map the argument comes from (the job's defaults, the start's own
/// arguments, the arguments the job does not let a run override) and what the argument's value
/// says.
#[tokio::test]
async fn auto_scaling_is_refused_on_the_worker_type_that_does_not_support_it() {
    // (case, the members the job definition states, the members the start states, refused)
    let scaling_on = json!({ ENABLE_AUTO_SCALING_ARGUMENT: "true" });
    let rows: Vec<(&str, Value, Value, bool)> = vec![
        (
            "the start names the worker type and the job the argument",
            json!({ "DefaultArguments": scaling_on.clone() }),
            json!({ "WorkerType": STANDARD_WORKER_TYPE, "NumberOfWorkers": 2 }),
            true,
        ),
        (
            "the job names the worker type and the start the argument",
            json!({ "WorkerType": STANDARD_WORKER_TYPE, "NumberOfWorkers": 2 }),
            json!({ "Arguments": scaling_on.clone() }),
            true,
        ),
        (
            "the job names both, the argument among the ones a run cannot override",
            json!({
                "WorkerType": STANDARD_WORKER_TYPE,
                "NumberOfWorkers": 2,
                "NonOverridableArguments": scaling_on.clone(),
            }),
            json!({}),
            true,
        ),
        (
            "the start turns the job's auto scaling off",
            json!({
                "WorkerType": STANDARD_WORKER_TYPE,
                "NumberOfWorkers": 2,
                "DefaultArguments": scaling_on.clone(),
            }),
            json!({ "Arguments": { ENABLE_AUTO_SCALING_ARGUMENT: "false" } }),
            false,
        ),
        (
            "auto scaling on a worker type that supports it",
            json!({ "WorkerType": "G.1X", "NumberOfWorkers": 2 }),
            json!({ "Arguments": scaling_on.clone() }),
            false,
        ),
        (
            "the Standard worker type with no auto scaling asked for",
            json!({ "WorkerType": STANDARD_WORKER_TYPE, "NumberOfWorkers": 2 }),
            json!({}),
            false,
        ),
        (
            "a value that is no yes at all",
            json!({
                "WorkerType": STANDARD_WORKER_TYPE,
                "NumberOfWorkers": 2,
                "DefaultArguments": { ENABLE_AUTO_SCALING_ARGUMENT: "yes" },
            }),
            json!({}),
            false,
        ),
    ];

    for (index, (case, definition, start, refused)) in rows.iter().enumerate() {
        let (router, _engine) = emulator_with_engine();
        let job = format!("scaled-{index}");
        ok(&router, "CreateJob", &create_body(&job, definition.clone())).await;

        let mut body = json!({ "JobName": job });
        if let Some(members) = start.as_object() {
            for (member, value) in members {
                body[member] = value.clone();
            }
        }
        let (status, answer) = call(&router, "StartJobRun", &body).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the start to be refused, got {status} with {answer}"
            );
            assert!(
                error_code(&answer).ends_with("InvalidInputException"),
                "case {case:?}: expected InvalidInputException, got {answer}"
            );
            assert!(
                error_message(&answer).contains(STANDARD_WORKER_TYPE),
                "case {case:?}: the refusal names the worker type the run would use, got \
                 {answer}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start to be served, got {status} with {answer}"
        );
    }
}
