// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a started job run reaching REST on the service's own clock, with no
//! further call of the client's.
//!
//! The rule under test: **a run `StartJobRun` mints is a run that the service itself carries
//! through its lifecycle — it leaves `STARTING`, its script is executed, and it comes to rest
//! in a terminal `JobRunState` with `CompletedOn` set, `LastModifiedOn` moved past `StartedOn`
//! and `ExecutionTime` spanning the run — and that progression is the SERVICE's work rather
//! than a reader's, so it happens for a client that makes no further Glue call at all.** A
//! client that waits for the run through EventBridge is exactly such a client: it is told the
//! run came to rest without asking Glue anything, and the one `GetJobRun` it then makes reports
//! the run at rest, with `GetJobRuns` reporting the same run in the same state.
//!
//! Which is what separates a run in flight from a parked one: `STARTING` is the brief
//! provisioning phase of a LIVE run ("the run then moves to RUNNING and reaches a terminal
//! state"), so a record still reading `STARTING` with `LastModifiedOn` equal to `StartedOn` and
//! `ExecutionTime` zero is either a run read inside that phase or a run nothing is advancing —
//! and this suite pins that it is always the first.
//!
//! The rows differ along what the rule generalises over: the command the job runs
//! (`pythonshell`, `glueetl`), how the run is sized (by `MaxCapacity`, by `WorkerType` and
//! `NumberOfWorkers`), which release the job is pinned to (a defaulted version, a pinned
//! `GlueVersion`, the automatic channel `auto`), what the start OVERRIDES of the definition
//! (nothing, the worker type and count), and what the definition asks for beside its script
//! (auto-scaling). The three recorded shapes — a `pythonshell` run sized by `MaxCapacity` whose
//! command states `PythonVersion` `3`, a `glueetl` run on a pinned `GlueVersion` under
//! `--enable-auto-scaling` started with a worker-type override, and a `glueetl` job on `auto` —
//! are rows of it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness. EventBridge, SQS
//! and Amazon S3 are mounted BESIDE Glue on the SAME engine, so the publication travels the
//! real in-process callback through the real bus to a real queue, the scripts are staged
//! through Amazon S3's own `PutObject`, and what each script writes is read back through
//! `GetObject` — so a run that is reported as having executed really did.
//!
//! Nothing here sleeps for a span or asserts on how long anything took: the first test leaves
//! every due instant WHERE THE SERVICE PUT IT and polls for the CONDITION it is about (an event
//! per run on the queue) against a generous deadline, and the second moves those instants
//! THROUGH THE STORE, so both reach the same verdict on a host of any speed.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::JOB_RUN_STATE_SUCCEEDED;
use smithy_server_runtime::MultiServiceRouter;

use crate::job_run_state_change_events::{
    drain, emulator_with_a_bus, given_queue, given_rule, grant_delivery,
};
use crate::job_runs::{already_past, far_future, run_at_rest, set_due_instant};
use crate::job_script_execution::{create_bucket, object_body, stage_script, BUCKET, SCRIPTS};
use crate::wire::ok;

/// The `source` and `detail-type` a job run's terminal state is published under, spelled out
/// here rather than imported so a wrong constant in the implementation cannot make this suite
/// pass.
const EVENT_SOURCE: &str = "aws.glue";
const JOB_STATE_CHANGE: &str = "Glue Job State Change";

/// The role every row's job names. No IAM is mounted here, so nothing can be shown against the
/// role and every run is performed; which role a run is performed as is pinned by the suite
/// that mounts IAM ([`crate::job_run_execution_role`]).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-job-lifecycle";

/// The script every row stages: it writes, at the key its own arguments name, the Python
/// release of the interpreter it is running on — so a row can tell a run whose script really
/// executed from one that was only reported as having run, and read what runtime executed it.
const REPORTS_ITS_RUNTIME: &str = r#"
import sys

import boto3

named = dict(zip(sys.argv[1::2], sys.argv[2::2]))
boto3.client("s3").put_object(
    Bucket=named["--bucket"],
    Key=named["--key"],
    Body=("%d.%d" % (sys.version_info.major, sys.version_info.minor)).encode("utf-8"),
)
"#;

/// How long the deliveries are waited for, and how often the queue is looked at.
///
/// The publication is the service's own clock pump's rather than any call's, so what is waited
/// for is the CONDITION — an event per run on the queue — against a deadline far longer than
/// the spans a run's lifecycle is owed, which is what separates a run that has not finished YET
/// from one that never finishes on a host of any speed.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);
const DELIVERY_POLL: Duration = Duration::from_millis(20);

/// One row: a job definition, what its start overrides of it, and what the run must report.
struct Row {
    /// The case name every assertion of the row reports.
    case: &'static str,
    /// The members the row's `CreateJob` body carries beside the shared ones.
    definition: Value,
    /// The members the row's `StartJobRun` body carries beside `JobName` and `Arguments`.
    start: Value,
    /// The members the started run must report, which are what the start settled on.
    reported: Value,
}

/// The rows: the shapes of submission whose runs must all reach rest on the service's own
/// clock.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a pythonshell run sized by MaxCapacity, its command stating PythonVersion 3",
            definition: json!({
                "Command": { "Name": "pythonshell", "PythonVersion": "3" },
                "MaxCapacity": 0.0625,
                "MaxRetries": 0,
                "Timeout": 10,
            }),
            start: json!({}),
            reported: json!({ "MaxCapacity": 0.0625, "Timeout": 10 }),
        },
        Row {
            case: "a glueetl run on a pinned GlueVersion under auto-scaling, started with \
                   another worker type",
            definition: json!({
                "Command": { "Name": "glueetl", "PythonVersion": "3" },
                "GlueVersion": "4.0",
                "WorkerType": "G.1X",
                "NumberOfWorkers": 2,
                "DefaultArguments": { "--enable-auto-scaling": "true" },
                "MaxRetries": 0,
                "Timeout": 10,
            }),
            start: json!({ "WorkerType": "G.2X", "NumberOfWorkers": 2 }),
            // The override is what the RUN was started with, so it is what the run reports.
            reported: json!({ "WorkerType": "G.2X", "NumberOfWorkers": 2, "GlueVersion": "4.0" }),
        },
        Row {
            case: "a glueetl run of a job on the automatic release channel",
            definition: json!({
                "Command": { "Name": "glueetl", "PythonVersion": "3" },
                "GlueVersion": "auto",
                "WorkerType": "G.1X",
                "NumberOfWorkers": 2,
                // A job on the automatic channel is admitted only with a retry budget of its
                // own, which this service refuses a create without; a run that succeeds buys
                // no attempt, so the job still holds exactly the run that was started.
                "MaxRetries": 1,
                "Timeout": 10,
            }),
            start: json!({}),
            reported: json!({ "WorkerType": "G.1X", "NumberOfWorkers": 2 }),
        },
        Row {
            case: "a glueetl run sized by workers, started with no override at all",
            definition: json!({
                "Command": { "Name": "glueetl", "PythonVersion": "3" },
                "GlueVersion": "5.0",
                "WorkerType": "G.2X",
                "NumberOfWorkers": 3,
                "MaxRetries": 0,
                "Timeout": 5,
            }),
            start: json!({}),
            reported: json!({ "WorkerType": "G.2X", "NumberOfWorkers": 3, "Timeout": 5 }),
        },
    ]
}

/// One started row: what it was started as, and what it writes.
struct Started {
    case: &'static str,
    job_name: String,
    run_id: String,
    /// The key the row's script writes the release it ran on under.
    report_key: String,
    /// What the run must report of the start that began it.
    reported: Value,
}

/// Create the row's job and start a run of it, answering what that run was.
async fn start(router: &MultiServiceRouter, index: usize, row: Row) -> Started {
    let job_name = format!("lifecycle_{index}");
    let report_key = format!("reports/{job_name}.txt");
    let location = stage_script(
        router,
        &format!("{SCRIPTS}{job_name}.py"),
        REPORTS_ITS_RUNTIME,
    )
    .await;

    let mut body = json!({ "Name": &job_name, "Role": ROLE_ARN });
    for (member, value) in row.definition.as_object().into_iter().flatten() {
        body[member] = value.clone();
    }
    // The script the row stages is the one its command runs.
    body["Command"]["ScriptLocation"] = json!(location);
    ok(router, "CreateJob", &body).await;

    let mut request = json!({
        "JobName": &job_name,
        "Arguments": { "--bucket": BUCKET, "--key": &report_key },
    });
    for (member, value) in row.start.as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    let started = ok(router, "StartJobRun", &request).await;
    let run_id = started["JobRunId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: StartJobRun must answer a JobRunId, got {started}",
                row.case
            )
        })
        .to_string();
    Started {
        case: row.case,
        job_name,
        run_id,
        report_key,
        reported: row.reported,
    }
}

/// Wait until every run of `started` has had its terminal state published, and answer the event
/// each run's id was published under.
///
/// THE ONLY THING POLLED IS THE QUEUE: not one Glue call is made while the runs run, so what
/// this waits for is the service carrying its own runs through their lifecycle rather than a
/// reader doing it for them.
async fn published_states(
    router: &MultiServiceRouter,
    queue_url: &str,
    started: &[Started],
) -> Vec<Value> {
    let mut delivered: Vec<Option<Value>> = started.iter().map(|_| None).collect();
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        for event in drain(router, queue_url).await {
            let run_id = event["detail"]["jobRunId"].as_str().unwrap_or_default();
            if let Some(position) = started.iter().position(|one| one.run_id == run_id) {
                delivered[position] = Some(event);
            }
        }
        if delivered.iter().all(Option::is_some) {
            return delivered.into_iter().flatten().collect();
        }
        let missing: Vec<&str> = started
            .iter()
            .zip(&delivered)
            .filter(|(_, event)| event.is_none())
            .map(|(one, _)| one.case)
            .collect();
        assert!(
            Instant::now() < deadline,
            "every started run must come to rest with no further Glue call, and nothing was \
             published for {missing:?}"
        );
        tokio::time::sleep(DELIVERY_POLL).await;
    }
}

/// The number `run` reports for `member`, which every instant and span of a finished run has.
fn reported_number(case: &str, run: &Value, member: &str) -> f64 {
    run.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: a finished run reports {member}, got {run}"))
}

/// Assert that the run `run` has really been carried through its lifecycle: it came to rest,
/// the record was touched after it was minted, and the seconds it reports consuming are the
/// span between the instants it reports.
fn assert_ran_its_course(case: &str, run: &Value) {
    assert_eq!(
        run["JobRunState"].as_str(),
        Some(JOB_RUN_STATE_SUCCEEDED),
        "case {case:?}: expected {JOB_RUN_STATE_SUCCEEDED}, got {run}"
    );
    assert!(
        run.get("ErrorMessage").is_none(),
        "case {case:?}: a run that succeeded carries no ErrorMessage, got {run}"
    );
    let started = reported_number(case, run, "StartedOn");
    let completed = reported_number(case, run, "CompletedOn");
    let modified = reported_number(case, run, "LastModifiedOn");
    assert!(
        completed >= started,
        "case {case:?}: a run cannot finish before it started, got {run}"
    );
    assert!(
        modified > started,
        "case {case:?}: a run that ran its course was touched after it was minted, so \
         LastModifiedOn {modified} must be past StartedOn {started}, got {run}"
    );
    // `JobRun$ExecutionTime` is "the amount of time (in seconds) that the job run consumed
    // resources", so it is the whole seconds between the instants the run reports. Those
    // instants reach the wire as fractional epoch seconds, so the whole-second count read off
    // them can fall either side of a second boundary by one.
    let reported = reported_number(case, run, "ExecutionTime");
    let elapsed = completed - started;
    assert!(
        (reported - elapsed).abs() <= 1.0,
        "case {case:?}: expected ExecutionTime to be the {elapsed} seconds between StartedOn \
         and CompletedOn, got {reported} in {run}"
    );
}

/// RULE: every started run leaves `STARTING`, executes its script and comes to rest — carried
/// there by the service itself, so a client that makes no Glue call at all while it runs is
/// told so, and the ONE read it then makes reports the run at rest.
#[tokio::test]
async fn a_started_run_reaches_rest_with_no_further_call() {
    let (router, _engine) = emulator_with_a_bus();
    create_bucket(&router).await;
    let (queue_url, queue_arn) = given_queue(&router, "glue-job-lifecycle").await;
    grant_delivery(&router, &queue_url, &queue_arn).await;
    given_rule(
        &router,
        "glue-job-lifecycle",
        json!({ "source": [EVENT_SOURCE], "detail-type": [JOB_STATE_CHANGE] }),
        &[queue_arn],
    )
    .await;

    let mut started = Vec::new();
    for (index, row) in rows().into_iter().enumerate() {
        started.push(start(&router, index, row).await);
    }

    // Not one Glue call is made between the starts above and the reads below: the runs are
    // waited for through the events the service publishes for them.
    let published = published_states(&router, &queue_url, &started).await;
    for (one, event) in started.iter().zip(&published) {
        assert_eq!(
            event["detail"]["state"].as_str(),
            Some(JOB_RUN_STATE_SUCCEEDED),
            "case {:?}: the published state of the run must be the terminal one, got {event}",
            one.case
        );
    }

    for one in &started {
        let case = one.case;
        // ONE read, made after the service had already carried the run to rest.
        let read = ok(
            &router,
            "GetJobRun",
            &json!({ "JobName": &one.job_name, "RunId": &one.run_id }),
        )
        .await;
        let run = &read["JobRun"];
        assert_ran_its_course(case, run);
        for (member, expected) in one.reported.as_object().into_iter().flatten() {
            assert_eq!(
                run.get(member),
                Some(expected),
                "case {case:?}: expected the run to report {member} as {expected}, got {run}"
            );
        }

        // The listing agrees with the read: the same run, in the same state.
        let listed = ok(&router, "GetJobRuns", &json!({ "JobName": &one.job_name })).await;
        let runs = listed["JobRuns"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            runs.len(),
            1,
            "case {case:?}: the job must hold exactly the run that was started, got {listed}"
        );
        assert_eq!(
            runs[0]["Id"].as_str(),
            Some(one.run_id.as_str()),
            "case {case:?}: the listed run must be the started one, got {listed}"
        );
        assert_eq!(
            runs[0]["JobRunState"].as_str(),
            Some(JOB_RUN_STATE_SUCCEEDED),
            "case {case:?}: the listing must agree with the read, got {listed}"
        );

        // The script's own effect, carrying the Python release the run's runtime ships: the run
        // EXECUTED rather than being reported as having executed.
        let report = object_body(&router, &one.report_key).await;
        let release = report.unwrap_or_else(|| {
            panic!(
                "case {case:?}: the run's script must have written its report at {:?}, and the \
                 object store serves nothing there",
                one.report_key
            )
        });
        let (major, minor) = release.split_once('.').unwrap_or_else(|| {
            panic!(
                "case {case:?}: a release is reported as major.minor, and the script reported \
                 {release:?}"
            )
        });
        assert_eq!(
            major, "3",
            "case {case:?}: a job run's script runs on a Python 3 runtime, and it reported \
             {release:?}"
        );
        assert!(
            !minor.is_empty() && minor.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: a release names its line as a number, and the script reported \
             {release:?}"
        );
        // A Python shell job's interpreter is the one its OWN command names ("the Python
        // version being used to run a Python shell job", `JobCommand$PythonVersion`), which the
        // job reads back as the release that line ships — so such a row's script must have run
        // on exactly the release the read-back names, rather than on any Python 3.
        let definition = ok(&router, "GetJob", &json!({ "JobName": &one.job_name })).await;
        let command = &definition["Job"]["Command"];
        if command["Name"].as_str() == Some("pythonshell") {
            assert_eq!(
                command["PythonVersion"].as_str(),
                Some(release.as_str()),
                "case {case:?}: expected the script to have run on the release the command reads \
                 back as, got {release:?} against {definition}"
            );
        }
    }
}

/// RULE: what moves a run through its lifecycle is the instants the service STORED for it, not
/// the act of reading it — so while those instants are held out the run stays exactly where it
/// is however often it is read, and when they fall due the same run comes to rest.
///
/// This is the other half of the rule above, and it is what tells the two records apart that
/// look alike: a run read INSIDE its provisioning phase reports `STARTING` with
/// `LastModifiedOn` equal to `StartedOn` and no `CompletedOn` — the record of a run whose next
/// state is not due yet — and that is not a run nothing is advancing, because the very same run
/// comes to rest once the instant it was owed arrives. Neither half depends on how fast the
/// host runs: the instants are moved THROUGH THE STORE, and the rest is polled for as a
/// condition.
#[tokio::test]
async fn reading_a_run_does_not_move_it_and_its_own_clock_does() {
    let case = "a pythonshell run whose owed instants are held out";
    let (router, engine) = emulator_with_a_bus();
    create_bucket(&router).await;

    let job_name = "lifecycle_on_the_stored_clock".to_string();
    let report_key = format!("reports/{job_name}.txt");
    let location = stage_script(
        &router,
        &format!("{SCRIPTS}{job_name}.py"),
        REPORTS_ITS_RUNTIME,
    )
    .await;
    ok(
        &router,
        "CreateJob",
        &json!({
            "Name": &job_name,
            "Role": ROLE_ARN,
            "Command": {
                "Name": "pythonshell",
                "PythonVersion": "3",
                "ScriptLocation": location,
            },
            "MaxCapacity": 0.0625,
            "MaxRetries": 0,
            "Timeout": 10,
        }),
    )
    .await;
    let started = ok(
        &router,
        "StartJobRun",
        &json!({
            "JobName": &job_name,
            "Arguments": { "--bucket": BUCKET, "--key": &report_key },
        }),
    )
    .await;
    let run_id = started["JobRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartJobRun must answer a JobRunId"))
        .to_string();

    // Every state the clock owes this run is pushed out of reach, so what the reads below
    // report is decided by the store and not by when they happened to be made.
    set_due_instant(&engine, &job_name, far_future());
    let first = ok(
        &router,
        "GetJobRun",
        &json!({ "JobName": &job_name, "RunId": &run_id }),
    )
    .await;
    let held = &first["JobRun"];
    assert!(
        held.get("CompletedOn").is_none(),
        "case {case:?}: a run whose next state is not due has not finished, got {held}"
    );
    assert_eq!(
        held["LastModifiedOn"], held["StartedOn"],
        "case {case:?}: a run the clock owes its next state has not been touched since it was \
         minted, got {held}"
    );
    let second = ok(
        &router,
        "GetJobRun",
        &json!({ "JobName": &job_name, "RunId": &run_id }),
    )
    .await;
    let read_again = &second["JobRun"];
    for member in ["JobRunState", "StartedOn", "LastModifiedOn"] {
        assert_eq!(
            read_again.get(member),
            held.get(member),
            "case {case:?}: reading a run must not move it, and {member} changed between two \
             reads: {held} then {read_again}"
        );
    }

    // The instant it was owed arrives: the same run comes to rest, which is what a run nothing
    // advances never does.
    set_due_instant(&engine, &job_name, already_past());
    let run = run_at_rest(&router, &engine, case, &job_name, &run_id).await;
    assert_ran_its_course(case, &run);
    // The script ran on the release the job's own command reads back as: "the Python version
    // being used to run a Python shell job" (`JobCommand$PythonVersion`), which a command
    // stating the line `3` reads back as the release that line ships.
    let definition = ok(&router, "GetJob", &json!({ "JobName": &job_name })).await;
    let read_back = definition["Job"]["Command"]["PythonVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        read_back, "3.9",
        "case {case:?}: a Python shell command stating PythonVersion 3 reads back as the release \
         that line ships, got {definition}"
    );
    let report = object_body(&router, &report_key).await;
    assert_eq!(
        report.as_deref(),
        Some(read_back.as_str()),
        "case {case:?}: the script must have run on the release the job reads back as \
         ({read_back}), and it reported {report:?}"
    );
}
