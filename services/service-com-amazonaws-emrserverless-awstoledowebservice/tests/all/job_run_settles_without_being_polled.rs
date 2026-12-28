// SPDX-License-Identifier: CC0-1.0

//! A submitted job run comes to rest ON THE CLOCK, as soon as the work it submitted answered —
//! not on the next call that happens to read it.
//!
//! RULE: "A job run is a unit of work … that you submit to an Amazon EMR Serverless
//! application" (`JobRun` doc), `JobRun$startedAt` is "the date and time when the job moved to
//! the RUNNING state" and `endedAt` "when the job was terminated". So the terminal
//! `JobRunState` a submitted run reports is what RUNNING that unit of work came to, and it is
//! owed to the run by the clock from the instant that execution ANSWERED: a run reaches it
//! whether or not anybody is polling, and the first read taken after the owed span has passed
//! reports the run at rest. A reporting call is not what performs the work's outcome, so how
//! often — and how late — a client looks changes neither which state the run comes to rest in
//! nor when.
//!
//! What each row therefore does is wait, WITHOUT CALLING THE SERVICE AT ALL, for the terminal
//! state to be owed to the run in the store, and only then take its ONE read of `GetJobRun`: a
//! run whose outcome is only recorded by a reader cannot pass that, because nothing has read
//! it. The span the clock then owes is made due THROUGH THE STORE rather than slept out, so
//! what these rows observe does not depend on how fast the host runs. That is the half
//! `job_run_comes_to_rest.rs` does not cover: it reads the run while it waits.
//!
//! The rows differ along what the rule generalises over: what the submitted program comes to
//! (it writes its output and exits cleanly, it does its work and then raises), how many
//! partitions its work is sliced into, and whether its writes leave objects behind — the one
//! further end a program can come to, exiting with a status of its own, is driven beside it by
//! `job_run_runs_its_submitted_program.rs`, so each program this suite really runs adds a
//! dimension of its own rather than a second execution of one. Every program is an object a
//! client PUT in Amazon S3 and every output is read back through the object store, which this
//! crate's own test router mounts beside this service
//! (`application_lifecycle::emulator_with_engine`).

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::json;

use service_com_amazonaws_emrserverless_awstoledowebservice::state::service_state;

use super::application_lifecycle::{
    emulator_with_engine, get_job_run, get_object, given_spark_bucket, keys_under, put_object,
    start_job_run, started_application, EXECUTION_ROLE, SPARK_BUCKET,
};

/// The `JobRunState` values a run never leaves, as the model's own `JobRunState` enum lists
/// them (`smithy_query(query="shape",shape="JobRunState")`) — written out here rather than
/// imported from `src/`, so a wrong constant in the implementation cannot make this suite pass.
const TERMINAL_STATES: [&str; 3] = ["SUCCESS", "FAILED", "CANCELLED"];

/// How long a poll waits for the condition it waits on before declaring that the work never
/// happened.
///
/// Generous rather than tight: what it waits for is one execution of a submitted program, which
/// is work of this emulator's own and not a span anybody waits out, and a host running a whole
/// suite at once must not be the thing that trips it. Nothing here asserts how long anything
/// took, so the bound only has to be far enough above the work to be no part of what is
/// observed.
const PATIENCE: Duration = Duration::from_secs(120);

/// How often a poll asks again.
const POLL: Duration = Duration::from_millis(25);

/// Wait — reading the STORE and calling the service for nothing at all — until the terminal
/// state the run's own execution decided is OWED to it, and answer that state.
///
/// This is the half of the rule a reader cannot stand in for: the execution's outcome is
/// recorded on the run as that execution answers, so it is owed to the run before anybody has
/// asked about it. A run whose outcome only a reporting call would record never satisfies this,
/// because this poll makes no such call.
async fn terminal_state_owed(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    application_id: &str,
    job_run_id: &str,
) -> String {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let owed = {
            let state =
                service_state(&**engine).expect("the engine carries the EMR Serverless store");
            let store = state.lock();
            store
                .applications
                .get(application_id)
                .and_then(|application| application.job_runs.get(job_run_id))
                .and_then(|run| {
                    if TERMINAL_STATES.contains(&run.job_run.state.as_str()) {
                        return Some(run.job_run.state.clone());
                    }
                    run.pending
                        .iter()
                        .find(|pending| TERMINAL_STATES.contains(&pending.state.as_str()))
                        .map(|pending| pending.state.clone())
                })
        };
        if let Some(owed) = owed {
            return owed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run's execution must leave a terminal state owed to it without \
             anything reading the run, and run {job_run_id:?} has none"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Make every state the clock still owes this run DUE, by moving its due instants into the
/// past through the store — the span itself is not what any row is about, so it is moved rather
/// than slept out.
fn make_owed_states_due(
    engine: &Arc<engine::InMemoryEngine>,
    application_id: &str,
    job_run_id: &str,
) {
    let already_past = SystemTime::now() - Duration::from_secs(1);
    let state = service_state(&**engine).expect("the engine carries the EMR Serverless store");
    let mut store = state.lock();
    let Some(run) = store
        .applications
        .get_mut(application_id)
        .and_then(|application| application.job_runs.get_mut(job_run_id))
    else {
        panic!("the run {job_run_id:?} of {application_id:?} is held in the store");
    };
    for pending in &mut run.pending {
        pending.due = already_past;
    }
}

/// What a row's program comes to.
enum Ends {
    /// It exited cleanly: the run succeeds, and these `(key, content)` pairs are the objects the
    /// program really wrote.
    Succeeds(Vec<(&'static str, String)>),
    /// It failed: the run's `stateDetails` carry every one of these fragments, and these keys
    /// are the objects its work left behind before it failed.
    Fails(Vec<&'static str>, Vec<&'static str>),
}

/// One row: the program this job run submits, and the end it must reach.
struct Row {
    case: &'static str,
    /// The key the program is PUT at, so each row's program is its own object.
    key: &'static str,
    /// The idempotency token the submit carries, inside `ClientToken`'s modelled
    /// `^[A-Za-z0-9._-]+$`.
    token: &'static str,
    source: &'static str,
    /// The arguments the submit passes the program, after its own path.
    arguments: Vec<String>,
    /// Keys no row's program may leave behind — the output prefix of a run that failed.
    absent: Vec<&'static str>,
    ends: Ends,
}

/// Work sliced into two partitions, so the objects it leaves are the ones its own
/// partitioning produced.
const WRITES_TWO_PARTITIONS: &str = r#"
import sys
from pyspark import SparkContext

sc = SparkContext.getOrCreate()
sc.parallelize([value * 3 for value in range(1, 5)], 2).saveAsTextFile(sys.argv[1])
sc.stop()
"#;

/// A program that does its work, leaves a marker of having done it, and then raises — the shape
/// of a driver that fails after building its session.
const RAISES_AFTER_ITS_WORK: &str = r#"
import sys
from pyspark.sql import SparkSession

spark = SparkSession.builder.getOrCreate()
total = spark.sparkContext.parallelize(range(1, 5), 1).sum()
spark.sparkContext.parallelize([str(total)], 1).saveAsTextFile(sys.argv[1])
raise RuntimeError("the driver gave up after %d" % total)
"#;

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a program whose work is sliced into two partitions",
            key: "settles/job/writes_two_partitions.py",
            token: "settled-two-partitions",
            source: WRITES_TWO_PARTITIONS,
            arguments: vec![format!("s3://{SPARK_BUCKET}/settles/out/partitions")],
            absent: Vec::new(),
            // The values the program's own arithmetic produced, one object per partition.
            ends: Ends::Succeeds(vec![
                ("settles/out/partitions/part-00000", "3\n6\n".to_string()),
                ("settles/out/partitions/part-00001", "9\n12\n".to_string()),
                ("settles/out/partitions/_SUCCESS", String::new()),
            ]),
        },
        Row {
            case: "a program that does its work and then raises",
            key: "settles/job/raises_after_work.py",
            token: "settled-raises-after-work",
            source: RAISES_AFTER_ITS_WORK,
            arguments: vec![format!("s3://{SPARK_BUCKET}/settles/out/raised")],
            // Its work was sliced into ONE partition, so a second part file is an object its
            // own partitioning never produced.
            absent: vec!["settles/out/raised/part-00001"],
            // The program's OWN exception, as the engine that ran it reported it, and the
            // objects its work really left behind before it raised.
            ends: Ends::Fails(
                vec!["RuntimeError", "the driver gave up after 10"],
                vec!["settles/out/raised/part-00000"],
            ),
        },
    ]
}

/// Whether the object store holds an object at `key`, asked through the listing so an absent
/// object is an answer rather than a failed read.
async fn holds_object(router: &smithy_server_runtime::MultiServiceRouter, key: &str) -> bool {
    keys_under(router, key).await.iter().any(|held| held == key)
}

/// THE RULE: the terminal state a submitted run reports is what RUNNING its work came to, owed
/// to the run from the instant that execution answered — so it is owed before anything has read
/// the run, and the first read taken once the owed span has passed reports the run at rest with
/// the instants and the duration that span really took.
#[tokio::test]
async fn a_submitted_run_comes_to_rest_without_being_polled_for_it() {
    let (router, engine) = emulator_with_engine();
    given_spark_bucket(&router).await;
    let application_id = started_application(&router, "settled-runs-token").await;

    for row in rows() {
        let case = row.case;
        put_object(&router, row.key, Bytes::from_static(row.source.as_bytes())).await;
        let submitted = start_job_run(
            &router,
            &application_id,
            json!({
                "clientToken": row.token,
                "executionRoleArn": EXECUTION_ROLE,
                "jobDriver": {
                    "sparkSubmit": {
                        "entryPoint": format!("s3://{SPARK_BUCKET}/{}", row.key),
                        "entryPointArguments": row.arguments,
                    }
                },
            }),
        )
        .await;
        assert_eq!(
            submitted.status, 200,
            "case {case:?}: StartJobRun expected 200, got {} with {:?}",
            submitted.status, submitted.body
        );
        let job_run_id = submitted
            .at("/jobRunId")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartJobRun answers a jobRunId"))
            .to_string();

        // Nothing reads the run here: the outcome its execution answered is owed to it by the
        // clock, so it is the STORE that shows the terminal state before any call does.
        let owed = terminal_state_owed(&engine, case, &application_id, &job_run_id).await;
        make_owed_states_due(&engine, &application_id, &job_run_id);

        // ... and the ONE read this row takes of the run reports it at rest.
        let run = get_job_run(&router, &application_id, &job_run_id)
            .await
            .at("/jobRun");
        let state = run["state"].as_str().unwrap_or_default().to_string();
        assert!(
            TERMINAL_STATES.contains(&state.as_str()),
            "case {case:?}: the first read after the run's work answered must report it at rest, \
             got {state:?} with {run}"
        );
        assert_eq!(
            state, owed,
            "case {case:?}: the state the clock owed the run is the one it reports, expected \
             {owed:?}, got {state:?}"
        );

        // "The date and time when the job moved to the RUNNING state" and "when the job was
        // terminated": a run that executed carries both, in that order, and the duration it
        // reports is the span between them.
        let started_at = run["startedAt"].as_f64();
        let ended_at = run["endedAt"].as_f64();
        assert!(
            started_at.is_some() && ended_at.is_some(),
            "case {case:?}: a run that executed carries startedAt and endedAt, got {run}"
        );
        assert!(
            started_at <= ended_at,
            "case {case:?}: expected startedAt {started_at:?} at or before endedAt {ended_at:?}"
        );
        let duration = run["totalExecutionDurationSeconds"].as_i64();
        assert!(
            duration.is_some_and(|seconds| seconds >= 1),
            "case {case:?}: a run that executed reports the seconds it took, got {duration:?}"
        );

        match &row.ends {
            Ends::Succeeds(objects) => {
                assert_eq!(
                    state, "SUCCESS",
                    "case {case:?}: a program that exited cleanly succeeds, got {state:?} with \
                     stateDetails {:?}",
                    run["stateDetails"]
                );
                for (key, content) in objects {
                    let held = String::from_utf8_lossy(&get_object(&router, key).await).to_string();
                    assert_eq!(
                        &held, content,
                        "case {case:?}: s3://{SPARK_BUCKET}/{key} must hold what the program \
                         wrote, got {held:?}"
                    );
                }
            }
            Ends::Fails(fragments, left_behind) => {
                assert_eq!(
                    state, "FAILED",
                    "case {case:?}: a program that failed fails its run, got {state:?}"
                );
                let details = run["stateDetails"].as_str().unwrap_or_default().to_string();
                for fragment in fragments {
                    assert!(
                        details.contains(fragment),
                        "case {case:?}: the run's stateDetails must carry the program's own \
                         {fragment:?}, got {details:?}"
                    );
                }
                for key in left_behind {
                    assert!(
                        holds_object(&router, key).await,
                        "case {case:?}: the work the program did before it failed must leave \
                         s3://{SPARK_BUCKET}/{key} behind"
                    );
                }
            }
        }

        for key in &row.absent {
            assert!(
                !holds_object(&router, key).await,
                "case {case:?}: a run that wrote nothing leaves no s3://{SPARK_BUCKET}/{key}"
            );
        }
    }
}
