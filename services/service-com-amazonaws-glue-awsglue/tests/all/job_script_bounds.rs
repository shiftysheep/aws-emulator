// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT STOPS a Glue job run's script, and so for what the run reports.
//!
//! The rule under test: the state a job run comes to rest in is decided by what its script's
//! execution DID — the work it performed and the waits it asked for — and never by how fast
//! the host that ran it happened to be. So a script that runs to its end is reported on what
//! it came to however much work it did, a script that WAITS past the span its run is given —
//! the job's own `Timeout`, which is what bounds a run that is still consuming resources — is
//! the one reported in the state `Job$Timeout` documents for a run terminated for taking too
//! long, carrying the bound that terminated it, and a script that computes without end is
//! answered by the step budget this emulator gives a script, which is a count of its own work.
//!
//! The jobs below state the SHORTEST `Timeout` the model admits (`Timeout`'s `@range(min: 1)`),
//! so the span one run of their scripts is given is that minute and the rows either side of it
//! are a minute apart rather than an emulator ceiling apart.
//!
//! Every case goes over the wire through the shared [`crate::wire`] harness, with the script
//! staged through Amazon S3's own `PutObject` and the run read back through `GetJobRun`, so
//! what is asserted is HTTP behaviour over state the data plane really holds. Nothing here
//! sleeps or reads this host's clock, and nothing asserts on how long anything took: the due
//! instant a run's terminal state falls at is moved through the store
//! ([`crate::job_runs::set_due_instant`]) and each run is polled for the CONDITION that it has
//! come to rest. The waits the SCRIPTS below ask for are spans of their own run's time and
//! really pass, because a job run is observed while it is in flight — so a row whose script
//! asks to wait past the span its run is given takes that span, and the row's verdict is still
//! the script's own doing rather than this host's speed. Each row that spends the whole span
//! therefore has a test of its own, so no one test here spends several of them.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    job_run_script_bound_reached, job_run_timed_out, JOB_RUN_STATE_FAILED,
    JOB_RUN_STATE_SUCCEEDED, JOB_RUN_STATE_TIMEOUT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_script_execution::{
    create_bucket, emulator_with_s3, run_to_rest, stage_script, ROLE_ARN, SCRIPTS,
};
use crate::wire::ok;

/// A script that exits at once, having done nothing at all: the control, which must succeed
/// whatever the host is doing.
const EXITS_AT_ONCE: &str = r#"
rows = []
"#;

/// A script that asks to wait far past the span one run of a script is given, which is what a
/// job script that never finishes does.
const WAITS_PAST_THE_SPAN: &str = r#"
import time

time.sleep(600)
print("this script was not stopped")
"#;

/// The `Timeout` every job of these suites states, in minutes: the shortest the model admits
/// (`Timeout`'s `@range(min: 1)`), so the span one run of its script is given is one minute.
const JOB_TIMEOUT_MINUTES: i32 = 1;

/// That span in seconds, which is what the rows below are written either side of.
const RUN_SPAN_SECONDS: u64 = 60;

/// A script whose MANY SMALL waits add up past that span, so what stops it is the total of
/// the waits it asked for rather than any one of them.
///
/// How many it asks for is read off the span itself rather than written out, so the script
/// stays one that asks for more of it than there is however that span is set.
fn waits_in_small_spans() -> String {
    let waits = RUN_SPAN_SECONDS + 1;
    format!(
        "import time\n\nfor asked in range({waits}):\n    time.sleep(1)\nprint(\"this script \
         was not stopped\")\n"
    )
}

/// A script that waits a span well inside the one its run is given and then exits cleanly.
const WAITS_INSIDE_THE_SPAN: &str = r#"
import time

time.sleep(1)
rows = [row * row for row in range(16)]
assert sum(rows) == 1240, rows
"#;

/// A script that computes without end, which is answered by the step budget rather than by
/// any clock.
const COMPUTES_WITHOUT_END: &str = r#"
total = 0
while True:
    total += 1
"#;

/// A script that computes a great DEAL — hundreds of thousands of traced events — and then
/// exits cleanly, so a script that is far slower than a trivial one is still reported on what
/// it came to.
const COMPUTES_A_GREAT_DEAL: &str = r#"
total = 0
for row in range(200000):
    total += row
assert total == 19999900000, total
"#;

/// What a row expects of the run's `ErrorMessage`: the whole message, or none at all.
#[derive(Debug)]
enum Reason {
    /// The run carries none, which is what a run that failed at nothing reports.
    None,
    /// The whole message, exactly.
    Exact(String),
}

/// Create the job for one case, pointing at `location`, and answer nothing: the span its
/// script's run is given is the job's own `Timeout`, which is inside this emulator's own
/// ceiling on one script's run ([`service_com_amazonaws_glue_awsglue::state::JOB_SCRIPT_RUN_CEILING`]),
/// so what stops a script here is the bound `JobRun$Timeout` documents.
async fn create_job(router: &MultiServiceRouter, name: &str, location: &str) {
    ok(
        router,
        "CreateJob",
        &json!({
            "Name": name,
            "Role": ROLE_ARN,
            "Command": {
                "Name": "pythonshell",
                "PythonVersion": "3.9",
                "ScriptLocation": location,
            },
            "MaxCapacity": 0.0625,
            "Timeout": JOB_TIMEOUT_MINUTES,
        }),
    )
    .await;
}

/// Stage `script` as the job `name`, run it, and answer the run once it has come to rest.
async fn run_script_to_rest(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    name: &str,
    script: &str,
) -> Value {
    let location = stage_script(router, &format!("{SCRIPTS}{name}.py"), script).await;
    create_job(router, name, &location).await;
    run_to_rest(router, engine, name, &json!({})).await
}

/// Assert that `run` came to rest in `state` carrying `reason`.
fn assert_came_to_rest(case: &str, run: &Value, state: &str, reason: &Reason) {
    assert_eq!(
        run.get("JobRunState").and_then(Value::as_str),
        Some(state),
        "case {case:?}: expected the run to come to rest in {state}, got {run}"
    );
    let actual = run.get("ErrorMessage").and_then(Value::as_str);
    match reason {
        Reason::None => assert!(
            actual.is_none(),
            "case {case:?}: a run that failed at nothing carries no ErrorMessage, got {run}"
        ),
        Reason::Exact(expected) => assert_eq!(
            actual,
            Some(expected.as_str()),
            "case {case:?}: expected the reason {expected:?}, got {run}"
        ),
    }
    assert!(
        run.get("CompletedOn").and_then(Value::as_f64).is_some(),
        "case {case:?}: a run that has come to rest reports when it finished, got {run}"
    );
}

/// One row per class of what a script does with the span and the budget its run is given.
#[tokio::test]
async fn what_stops_a_script_is_its_own_work_and_its_own_waits() {
    // (case, the script, the state the run must come to rest in, its ErrorMessage)
    let rows: [(&str, &str, &str, Reason); 4] = [
        (
            "a script that exits at once",
            EXITS_AT_ONCE,
            JOB_RUN_STATE_SUCCEEDED,
            Reason::None,
        ),
        (
            "a script that computes a great deal and then exits cleanly",
            COMPUTES_A_GREAT_DEAL,
            JOB_RUN_STATE_SUCCEEDED,
            Reason::None,
        ),
        (
            "a script that waits a span well inside the one its run is given",
            WAITS_INSIDE_THE_SPAN,
            JOB_RUN_STATE_SUCCEEDED,
            Reason::None,
        ),
        (
            "a script that computes without end",
            COMPUTES_WITHOUT_END,
            JOB_RUN_STATE_FAILED,
            Reason::Exact(job_run_script_bound_reached(
                "the step budget this emulator gives a job script",
            )),
        ),
    ];

    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;

    for (index, (case, script, state, reason)) in rows.into_iter().enumerate() {
        let name = format!("script-bounds-{index}");
        let run = run_script_to_rest(&router, &engine, &name, script).await;
        assert_came_to_rest(case, &run, state, &reason);
    }
}

/// A script that asks to wait FAR past the span its run is given is terminated in the state
/// `Job$Timeout` documents, carrying the bound that terminated it: the job's own `Timeout`.
///
/// One row of its own, because the row spends that whole span.
#[tokio::test]
async fn a_script_that_waits_far_past_the_span_its_run_is_given_is_timed_out() {
    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;

    let run = run_script_to_rest(&router, &engine, "script-waits-past", WAITS_PAST_THE_SPAN).await;
    assert_came_to_rest(
        "a script that asks to wait far past the span its run is given",
        &run,
        JOB_RUN_STATE_TIMEOUT,
        &Reason::Exact(job_run_timed_out(JOB_TIMEOUT_MINUTES)),
    );
}

/// The same, for a script whose MANY SMALL waits add up past that span: what stops it is the
/// total of the waits it asked for rather than any one of them.
#[tokio::test]
async fn a_scripts_many_small_waits_add_up_past_the_span_its_run_is_given() {
    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;

    let run = run_script_to_rest(
        &router,
        &engine,
        "script-waits-small",
        &waits_in_small_spans(),
    )
    .await;
    assert_came_to_rest(
        "a script whose many small waits add up past the span its run is given",
        &run,
        JOB_RUN_STATE_TIMEOUT,
        &Reason::Exact(job_run_timed_out(JOB_TIMEOUT_MINUTES)),
    );
}

/// The span one run of a script is given is spent by the waits that script asks for, so the
/// SAME script comes to rest in one state or the other according to how much of it it asks
/// for — the rows INSIDE the span, read off the span itself rather than written out. The row
/// past it is the test above, which spends the whole span.
#[tokio::test]
async fn a_script_that_waits_inside_the_span_its_run_is_given_runs_to_its_end() {
    // (case, the seconds the script asks to wait for)
    let rows: [(&str, u64); 3] = [
        ("no wait at all", 0),
        ("a wait of a tenth of the span", RUN_SPAN_SECONDS / 10),
        ("a wait of half the span", RUN_SPAN_SECONDS / 2),
    ];

    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;

    for (index, (case, asked)) in rows.into_iter().enumerate() {
        let name = format!("script-waits-{index}");
        let script = format!("import time\n\ntime.sleep({asked})\nrows = [1]\n");
        let run = run_script_to_rest(&router, &engine, &name, &script).await;
        assert_eq!(
            run.get("JobRunState").and_then(Value::as_str),
            Some(JOB_RUN_STATE_SUCCEEDED),
            "case {case:?}: a script asking to wait {asked} second(s) of the \
             {RUN_SPAN_SECONDS}-second span its run is given runs to its end, got {run}"
        );
    }
}
