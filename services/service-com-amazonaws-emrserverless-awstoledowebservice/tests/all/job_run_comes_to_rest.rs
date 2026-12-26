// SPDX-License-Identifier: CC0-1.0

//! WHAT A SUBMITTED JOB RUN COMES TO: that every accepted run LEAVES the states it is
//! admitted through and comes to REST, end to end over HTTP.
//!
//! RULE: `SUBMITTED`, `PENDING`, `QUEUED`, `SCHEDULED` and `RUNNING` are states a job run is
//! admitted THROUGH and leaves — `JobRun$queuedDurationMilliseconds` is "the total time for a
//! job in the QUEUED state", `startedAt` is "the date and time when the job moved to the
//! RUNNING state" and `endedAt` is "when the job was terminated" — so a run whose own work
//! has answered comes to rest in a terminal `JobRunState` within the span this service
//! chooses for a run's admission, carrying the instants and the spans those transitions
//! stamp. A client that submits work and then waits for its outcome is therefore given one:
//! `GetJobRun` reports the terminal state and `ListJobRuns` reports the same run in it.
//!
//! The rows differ along what the rule generalises over: WHAT the submitted work is — the
//! example an Amazon EMR image ships, which is what a client smoke-tests an application with;
//! a Python application of the caller's own that computes; one that raises its own exception;
//! an entry point the object store holds nothing at; an entry point on the image that ships no
//! program; and a Hive query, which is a driver this emulator runs nothing for — and so along
//! the terminal state each one comes to rest in. Every one of them must come to REST: that is
//! the rule, and the state it rests in is whatever its own work came to.
//!
//! Every run is submitted FIRST and read back afterwards, so the runs are in flight together
//! and the suite waits out one run's window rather than one per row. The wait is a POLL for
//! the condition with a generous deadline, never a sleep of a fixed length.

use bytes::Bytes;
use serde_json::{json, Value};

use service_com_amazonaws_emrserverless_awstoledowebservice::state::{
    non_terminal_job_run_window, JOB_RUN_STAGE_TRANSITION,
};

use super::application_lifecycle::{
    emulator, given_spark_bucket, list_job_runs, put_object, settled_job_run, start_job_run,
    started_application, Answer, EXECUTION_ROLE, SPARK_BUCKET,
};

/// The examples JAR an Amazon EMR image ships, named with the scheme `spark-submit` names a
/// file already on the image with.
const IMAGE_EXAMPLES_JAR: &str = "local:///usr/lib/spark/examples/jars/spark-examples.jar";

/// One submitted workload and the state the run of it must come to rest in.
struct Row {
    case: &'static str,
    /// The `jobDriver` the submit carries.
    driver: Value,
    /// The program the object store is to hold at the row's entry point, when the row names
    /// one of its own.
    program: Option<&'static str>,
    /// The `JobRunState` the run comes to rest in.
    resting: &'static str,
    /// A fragment the run's `stateDetails` must carry, for a run that did not run to its end:
    /// what happened instead. A run that ran to its end carries no detail beyond its state.
    detail: Option<&'static str>,
}

/// The rows the rule is asserted over. See the suite docs for what they span.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the example an Amazon EMR image ships, submitted as its JAR's main class",
            driver: json!({
                "sparkSubmit": {
                    "entryPoint": IMAGE_EXAMPLES_JAR,
                    "entryPointArguments": ["2"],
                    "sparkSubmitParameters":
                        "--class org.apache.spark.examples.SparkPi --conf \
                         spark.dynamicAllocation.enabled=false --conf spark.executor.instances=1",
                }
            }),
            program: None,
            resting: "SUCCESS",
            detail: None,
        },
        Row {
            case: "a Python application of the caller's own that computes",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/rest/computes.py") }
            }),
            program: Some("value = sum(index for index in range(100))\n"),
            resting: "SUCCESS",
            detail: None,
        },
        Row {
            case: "a Python application that raises its own exception",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/rest/raises.py") }
            }),
            program: Some("raise RuntimeError(\"the application stopped itself\")\n"),
            resting: "FAILED",
            detail: Some("RuntimeError"),
        },
        Row {
            case: "an entry point the object store holds nothing at",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/rest/absent.py") }
            }),
            program: None,
            resting: "FAILED",
            detail: Some("unable to download the application"),
        },
        Row {
            case: "an entry point on the image that ships no program",
            driver: json!({
                "sparkSubmit": { "entryPoint": "local:///usr/lib/spark/examples/jars/none.jar" }
            }),
            program: None,
            resting: "FAILED",
            detail: Some("this image holds no program"),
        },
        Row {
            case: "a Hive query, which is a driver nothing here runs",
            driver: json!({ "hive": { "query": "SELECT 1" } }),
            program: None,
            resting: "FAILED",
            detail: Some("executes no Hive query"),
        },
    ]
}

/// The instant `member` of the run names, asserted to be one.
fn instant_of(case: &str, answer: &Answer, member: &str) -> f64 {
    let reported = answer.at(&format!("/jobRun/{member}"));
    reported.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: a run at rest carries {member}, got {reported:?}")
    })
}

/// RULE: every accepted job run leaves the states it is admitted through and comes to rest in
/// a terminal `JobRunState`, carrying the instants and the spans its transitions stamp —
/// whatever the submitted work was and whatever that work came to.
#[tokio::test]
async fn every_submitted_job_run_leaves_the_states_it_is_admitted_through_and_comes_to_rest() {
    let router = emulator();
    given_spark_bucket(&router).await;
    let application_id = started_application(&router, "tok-comes-to-rest").await;

    let rows = rows();
    let mut submitted: Vec<String> = Vec::new();
    for (ordinal, row) in rows.iter().enumerate() {
        let case = row.case;
        if let Some(program) = row.program {
            let key = row
                .driver
                .pointer("/sparkSubmit/entryPoint")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .rsplit_once(&format!("{SPARK_BUCKET}/"))
                .map(|(_bucket, key)| key.to_string())
                .unwrap_or_default();
            assert!(
                !key.is_empty(),
                "case {case:?}: a row that stages a program names one in the bucket under test"
            );
            put_object(&router, &key, Bytes::from(program)).await;
        }
        let answer = start_job_run(
            &router,
            &application_id,
            json!({
                "clientToken": format!("rest-{ordinal}"),
                "executionRoleArn": EXECUTION_ROLE,
                "name": format!("comes-to-rest-{ordinal}"),
                "jobDriver": row.driver,
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: StartJobRun expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        submitted.push(
            answer
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
    }

    for (ordinal, row) in rows.iter().enumerate() {
        let case = row.case;
        let job_run_id = &submitted[ordinal];
        // The run is read once it has come to REST: the shared helper polls `GetJobRun` for
        // the CONDITION rather than waiting out a length of time
        // (`super::application_lifecycle::settled_job_run`).
        let rested = settled_job_run(&router, &application_id, job_run_id).await;

        assert_eq!(
            rested.at("/jobRun/state"),
            json!(row.resting),
            "case {case:?}: expected the run to rest in {}, got {:?} with {:?}",
            row.resting,
            rested.at("/jobRun/state"),
            rested.at("/jobRun/stateDetails")
        );
        let details = rested
            .at("/jobRun/stateDetails")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if let Some(fragment) = row.detail {
            assert!(
                details.contains(fragment),
                "case {case:?}: a run that did not run to its end says what happened, \
                 expected {fragment:?} in {details:?}"
            );
        }

        // "The date and time when the job moved to the RUNNING state" and "when the job was
        // terminated": a run that has come to rest has made both moves, in that order after
        // its own creation.
        let created_at = instant_of(case, &rested, "createdAt");
        let started_at = instant_of(case, &rested, "startedAt");
        let ended_at = instant_of(case, &rested, "endedAt");
        assert!(
            created_at <= started_at && started_at <= ended_at,
            "case {case:?}: expected createdAt <= startedAt <= endedAt, got {created_at} \
             then {started_at} then {ended_at}"
        );
        assert_eq!(
            rested.at("/jobRun/updatedAt").as_f64(),
            Some(ended_at),
            "case {case:?}: the last change a run made is the one that ended it, got {:?}",
            rested.at("/jobRun/updatedAt")
        );

        // "The job run total execution duration in seconds", and "the total time for a job in
        // the QUEUED state in milliseconds": the run passed through both states, so both
        // spans are reported — the queued one being the span between the instant the run
        // entered that state and the instant it left it, both of them instants the clock owed,
        // which is one of the spans a run spends per state.
        let duration = rested.at("/jobRun/totalExecutionDurationSeconds");
        assert!(
            duration.as_i64().is_some_and(|seconds| seconds >= 1),
            "case {case:?}: a run that executed reports the seconds it took, got {duration:?}"
        );
        let queued = rested.at("/jobRun/queuedDurationMilliseconds");
        let state_span = i64::try_from(JOB_RUN_STAGE_TRANSITION.as_millis()).unwrap_or(i64::MAX);
        let window = i64::try_from(non_terminal_job_run_window().as_millis()).unwrap_or(i64::MAX);
        assert!(
            queued
                .as_i64()
                .is_some_and(|milliseconds| milliseconds == state_span
                    && (1..=window).contains(&milliseconds)),
            "case {case:?}: a run reports the span it spent QUEUED, which is the {state_span} ms \
             one state of its admission lasts and inside the {window} ms the whole admission \
             takes, got {queued:?}"
        );

        // ... and the listing a client filters on the terminal states reports the same run in
        // the same state, because both read the one stored record.
        let listed = list_job_runs(
            &router,
            &application_id,
            &format!("?states={}", row.resting),
        )
        .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListJobRuns expected 200, got {} with {:?}",
            listed.status, listed.body
        );
        let reported = listed
            .body
            .get("jobRuns")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            reported.iter().any(|summary| {
                summary["id"].as_str() == Some(job_run_id.as_str())
                    && summary["state"].as_str() == Some(row.resting)
            }),
            "case {case:?}: a listing filtered on {} reports the run in it, got {reported:?}",
            row.resting
        );
    }
}
