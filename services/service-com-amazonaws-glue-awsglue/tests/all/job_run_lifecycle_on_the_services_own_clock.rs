// SPDX-License-Identifier: CC0-1.0

//! What a started job run does ON THE SERVICE'S OWN CLOCK, with nothing of its lifecycle moved
//! through the store.
//!
//! RULE: a run that is admitted leaves `STARTING`, passes through `RUNNING` while its script is
//! executed and comes to rest in a terminal `JobRunState`, and the `Timeout` the START stated
//! — "the `JobRun` timeout in minutes", a per-run override of the job's own
//! (`smithy_query(query="operation",operation="StartJobRun",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")`)
//! — is the DEADLINE that drives it: a run still consuming resources when that span has passed
//! is terminated in `TIMEOUT` ("the maximum time that a job run can consume resources before it
//! is terminated and enters TIMEOUT status", `JobRun$Timeout`), reports the override rather than
//! the job's own value, and reports a completion at least that span after it started.
//!
//! The other suites over the run lifecycle move the due instants of a run THROUGH THE STORE so
//! they cost nothing; this one leaves every instant where the service put it, so what it pins is
//! that the lifecycle really advances on the clock without a client doing anything but polling —
//! the whole of what a client that starts a job and waits for it depends on. Both runs are read
//! back by POLLING for the condition (a terminal state) against a generous deadline, so nothing
//! here is bounded by a sub-second timeout and nothing asserts on how fast the host ran; the one
//! span it does assert on is the run's own `Timeout`, which is the bound under test.
//!
//! The rows are the two runs the rule distinguishes, of ONE job: the control run, started with
//! no override, whose script finishes and which therefore comes to rest having succeeded while
//! carrying the job's own `Timeout`; and the held run, started with the shortest override the
//! model admits (`Timeout`'s `@range(min: 1)`) against a script that holds far longer, which is
//! terminated by that override.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    JOB_RUN_STATE_SUCCEEDED, JOB_RUN_STATE_TIMEOUT, TERMINAL_JOB_RUN_STATES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::{get_run, start_run};
use crate::job_script_execution::{create_bucket, emulator_with_s3, stage_script, ROLE_ARN, SCRIPTS};
use crate::wire::ok;

/// The job's own `Timeout`, in minutes: ten times the override the held run states, so which of
/// the two bounds terminated that run is unambiguous.
const JOB_TIMEOUT_MINUTES: i64 = 10;

/// The override the held run states, in minutes: the shortest the model admits for `Timeout`
/// (`@range(min: 1)`), which is also the shortest span this rule can be observed over.
const RUN_TIMEOUT_MINUTES: i64 = 1;

/// How long the held run's script asks to be held for: far past the span its run is given, so
/// the run is still consuming resources when its own `Timeout` runs out.
const HELD_FOR_SECONDS: &str = "600";

/// How long a run is polled for a terminal state before the case fails instead of hanging.
///
/// Generous beside the span the held run's own `Timeout` gives it (one minute): what the poll
/// waits for is a CONDITION — the run has come to rest — and a window far longer than the bound
/// under test is what separates a run that has not finished YET from one that never finishes, on
/// a host of any speed. Both runs are started before either is polled, so the two waits overlap
/// and the case costs one of these windows rather than two.
const AT_REST_DEADLINE: Duration = Duration::from_secs(100);

/// How long one turn of that poll waits before reading again: the gap between two reads of a
/// client that polls, not a span anything is expected to finish inside.
const LOOK: Duration = Duration::from_millis(250);

/// The script both runs execute: it holds for the span its `--hold_s` argument names and then
/// writes the object its other arguments name, so an object that is present is a script that ran
/// to its end and one that is absent is a script that was terminated before it got there.
const HOLDS_THEN_WRITES: &str = r#"
import sys
import time

import boto3

named = dict(zip(sys.argv[1::2], sys.argv[2::2]))
time.sleep(float(named.get("--hold_s", "0")))
boto3.client("s3").put_object(
    Bucket=named["--bucket"], Key=named["--key"], Body=b"ran to its end"
)
"#;

/// Read the run back until it has come to rest, leaving every due instant where the service put
/// it, and answer the `JobRun` it then reports.
async fn run_at_rest_on_the_clock(
    router: &MultiServiceRouter,
    job: &str,
    run_id: &str,
    case: &str,
) -> Value {
    let deadline = SystemTime::now() + AT_REST_DEADLINE;
    loop {
        let run = get_run(router, job, run_id).await;
        let state = run
            .get("JobRunState")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if TERMINAL_JOB_RUN_STATES.contains(&state) {
            return run;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the run {run_id:?} of {job:?} must come to rest on the service's own \
             clock, and it reports {run}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The number `run` reports for `member`, which every instant of a finished run carries.
fn reported(case: &str, run: &Value, member: &str) -> f64 {
    run.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: a finished run reports {member}, got {run}"))
}

#[tokio::test]
async fn a_started_run_ends_and_its_own_timeout_override_is_what_ends_it() {
    let (router, _engine) = emulator_with_s3();
    create_bucket(&router).await;
    let location = stage_script(
        &router,
        &format!("{SCRIPTS}holds-then-writes.py"),
        HOLDS_THEN_WRITES,
    )
    .await;
    let job = "timeout-override-on-the-clock";
    ok(
        &router,
        "CreateJob",
        &json!({
            "Name": job,
            "Role": ROLE_ARN,
            "Command": {
                "Name": "pythonshell",
                "PythonVersion": "3",
                "ScriptLocation": location,
            },
            "MaxCapacity": 0.0625,
            "Timeout": JOB_TIMEOUT_MINUTES,
            // Both runs of this job are in flight at some point, so neither is queued behind
            // the other.
            "ExecutionProperty": { "MaxConcurrentRuns": 5 },
        }),
    )
    .await;

    // The control run: no override, and a script that holds for nothing. Both runs are started
    // before either is read back, so their lifecycles overlap.
    let control_case = "a run started with no Timeout override, whose script finishes";
    let control = start_run(
        &router,
        &json!({
            "JobName": job,
            "Arguments": {
                "--hold_s": "0",
                "--bucket": crate::job_script_execution::BUCKET,
                "--key": "tokens/control.txt",
            },
        }),
    )
    .await;

    // The held run: the shortest override the model admits, against a script that holds far
    // past it. Started after the control run, so the history lists it first.
    let held_case = "a run started with a one-minute Timeout override, whose script holds";
    let held = start_run(
        &router,
        &json!({
            "JobName": job,
            "Timeout": RUN_TIMEOUT_MINUTES,
            "Arguments": {
                "--hold_s": HELD_FOR_SECONDS,
                "--bucket": crate::job_script_execution::BUCKET,
                "--key": "tokens/held.txt",
            },
        }),
    )
    .await;

    let control_run = run_at_rest_on_the_clock(&router, job, &control, control_case).await;
    assert_eq!(
        control_run.get("JobRunState").and_then(Value::as_str),
        Some(JOB_RUN_STATE_SUCCEEDED),
        "case {control_case:?}: a run whose script ran to its end comes to rest having \
         succeeded, got {control_run}"
    );
    assert_eq!(
        control_run.get("Timeout").and_then(Value::as_i64),
        Some(JOB_TIMEOUT_MINUTES),
        "case {control_case:?}: a run started with no override carries the job's own Timeout, \
         got {control_run}"
    );
    assert!(
        control_run.get("ErrorMessage").is_none(),
        "case {control_case:?}: a run that failed at nothing carries no ErrorMessage, got \
         {control_run}"
    );

    // The held run is read back next; its own `Timeout` is the bound that ends it.
    let held_run = run_at_rest_on_the_clock(&router, job, &held, held_case).await;
    assert_eq!(
        held_run.get("JobRunState").and_then(Value::as_str),
        Some(JOB_RUN_STATE_TIMEOUT),
        "case {held_case:?}: a run still consuming resources when its own Timeout ran out is \
         terminated in {JOB_RUN_STATE_TIMEOUT}, got {held_run}"
    );
    assert_eq!(
        held_run.get("Timeout").and_then(Value::as_i64),
        Some(RUN_TIMEOUT_MINUTES),
        "case {held_case:?}: the run is bounded by the override its start stated and not by the \
         job's own Timeout, got {held_run}"
    );
    // The bound is a span of the RUN's own time, so the completion it reports is at least that
    // span after the instant it started.
    let started_on = reported(held_case, &held_run, "StartedOn");
    let completed_on = reported(held_case, &held_run, "CompletedOn");
    let span = completed_on - started_on;
    let least = (RUN_TIMEOUT_MINUTES * 60) as f64;
    assert!(
        span >= least,
        "case {held_case:?}: a run terminated by a {RUN_TIMEOUT_MINUTES}-minute Timeout reports \
         a completion at least {least} seconds after it started, got {span} in {held_run}"
    );
    // And the history agrees with the single-run read: both report the state the clock reached.
    let page = ok(&router, "GetJobRuns", &json!({ "JobName": job })).await;
    let listed = page
        .get("JobRuns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let listed_state = listed
        .iter()
        .find(|run| run.get("Id").and_then(Value::as_str) == Some(held.as_str()))
        .and_then(|run| run.get("JobRunState"))
        .and_then(Value::as_str);
    assert_eq!(
        listed_state,
        Some(JOB_RUN_STATE_TIMEOUT),
        "case {held_case:?}: the run history reports the same state the run read does, got {page}"
    );
    // "GetJobRuns returns the job runs in chronological order, with the newest jobs returned
    // first": the held run was started after the control run, so it is listed ahead of it.
    assert_eq!(
        listed
            .first()
            .and_then(|run| run.get("Id"))
            .and_then(Value::as_str),
        Some(held.as_str()),
        "case {held_case:?}: the newest run is listed first, got {page}"
    );
}
