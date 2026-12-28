// SPDX-License-Identifier: CC0-1.0

//! An EMR Serverless job run RUNS the program its driver submitted, end to end over HTTP.
//!
//! RULE: a job run's end is the outcome of running the work its driver named. "A job run is a
//! unit of work, such as a Spark JAR, Hive query, or SparkSQL query, that you submit to an
//! Amazon EMR Serverless application" (`JobRun` doc), and the modelled lifecycle takes it
//! through `RUNNING` ("`startedAt`: the date and time when the job moved to the RUNNING state")
//! to a state it never leaves — so a `sparkSubmit` of a Python application in Amazon S3 is
//! really executed: a program that exits cleanly reaches `SUCCESS` with the objects it wrote
//! readable afterwards, and one that raises or exits non-zero reaches the modelled failure
//! state carrying its OWN error. A run that terminated then reports what it took:
//! `startedAt <= endedAt`, `totalExecutionDurationSeconds` derived from that span ("only
//! available for job runs in a COMPLETED, FAILED, or CANCELLED state"),
//! `queuedDurationMilliseconds` for the time it spent `QUEUED`, and the two utilisation
//! structures — the aggregate "from the time the job starts to execute, until the time the job
//! terminates" and the billed one, which "include a 1-minute minimum usage for workers, plus
//! additional storage over 20 GB per worker".
//!
//! The program that runs is an object a client put in Amazon S3 with `PutObject`, and the
//! objects the program writes are read back with `GetObject` — never through anything this
//! suite handed EMR Serverless. Those are the only two services it needs, and this crate's own
//! test router mounts both over one engine (`application_lifecycle::emulator`), which is why
//! the suite lives in the crate that owns the runs it drives.
//!
//! The rows differ along what the rule generalises over: what the program comes to (it writes
//! and exits cleanly, it raises, it exits with a status of its own), which Spark surface it
//! computes through, how many partitions the work is sliced into, and how the submit sizes the
//! driver it is measured over. The second test spans a dimension of its own: how the submit
//! names the run's mode and retry policy, and what every read then reports.
//!
//! Every wait is a POLL for the condition, never a sleep of a fixed length, and nothing here
//! asserts on elapsed time.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    emulator, get_job_run, get_object, given_spark_bucket, put_object, settled_job_run,
    start_job_run, started_application, EXECUTION_ROLE, SPARK_BUCKET,
};

/// The shortest usage a worker is billed for, as `JobRun$billedResourceUtilization` documents
/// it ("a 1-minute minimum usage for workers"), in hours.
const BILLED_MINIMUM_HOURS: f64 = 1.0 / 60.0;

/// The `JobRunState` values a run never leaves, as the model's own `JobRunState` enum lists
/// them (`smithy_query(query="shape",shape="JobRunState")`) — written out here rather than
/// imported from `src/`, so a wrong constant in the implementation cannot make this suite pass.
const TERMINAL_STATES: [&str; 3] = ["SUCCESS", "FAILED", "CANCELLED"];

/// The sum of every value in `1..=100` whose remainder modulo three is `remainder`, computed
/// here so the expected output is this suite's own arithmetic rather than the emulator's.
fn modular_sum(remainder: u32) -> u32 {
    (1..=100u32).filter(|value| value % 3 == remainder).sum()
}

/// What a row's program comes to.
enum Ends {
    /// It exited cleanly: the run succeeds, and these `(key, content)` pairs are the objects
    /// the program really wrote.
    Succeeds(Vec<(String, String)>),
    /// It failed: the run's `stateDetails` carry every one of these fragments.
    Fails(Vec<String>),
}

/// One row: the program this job run submits, how the submit sizes its driver, and the end it
/// must reach.
struct Row {
    case: &'static str,
    source: String,
    /// The arguments the submit passes the program, after its own path.
    arguments: Vec<String>,
    /// The `sparkSubmitParameters` the submit carries, which is what sizes the driver the run
    /// is measured over.
    parameters: Option<&'static str>,
    ends: Ends,
}

fn rows() -> Vec<Row> {
    let expected_sums = format!(
        "0,{}\n1,{}\n2,{}\n",
        modular_sum(0),
        modular_sum(1),
        modular_sum(2)
    );
    vec![
        Row {
            case: "a keyed reduction written through the Hadoop filesystem",
            source: r#"
import sys
from pyspark.sql import SparkSession

spark = SparkSession.builder.getOrCreate()
rows = (
    spark.sparkContext.parallelize(range(1, 101), 2)
    .map(lambda value: (value % 3, value))
    .reduceByKey(lambda left, right: left + right)
    .sortByKey()
    .collect()
)
text = "".join("%d,%d\n" % row for row in rows)
path = spark._jvm.org.apache.hadoop.fs.Path(sys.argv[1])
out = path.getFileSystem(spark._jsc.hadoopConfiguration()).create(path, True)
out.write(bytearray(text.encode("utf-8")))
out.close()
spark.stop()
"#
            .to_string(),
            arguments: vec![format!("s3://{SPARK_BUCKET}/execution/out/sums.csv")],
            parameters: Some(
                "--conf spark.driver.cores=2 --conf spark.driver.memory=8g --conf \
                 spark.executor.instances=1",
            ),
            ends: Ends::Succeeds(vec![(
                "execution/out/sums.csv".to_string(),
                expected_sums,
            )]),
        },
        Row {
            case: "a filtered dataset saved as text, one part file per partition",
            source: r#"
import sys
from pyspark import SparkContext

sc = SparkContext.getOrCreate()
(
    sc.parallelize(range(1, 11), 3)
    .filter(lambda value: value % 2 == 0)
    .map(lambda value: value * value)
    .saveAsTextFile(sys.argv[1])
)
sc.stop()
"#
            .to_string(),
            arguments: vec![format!("s3://{SPARK_BUCKET}/execution/out/squares")],
            parameters: None,
            ends: Ends::Succeeds(vec![
                (
                    "execution/out/squares/part-00000".to_string(),
                    "4\n16\n".to_string(),
                ),
                (
                    "execution/out/squares/part-00001".to_string(),
                    "36\n".to_string(),
                ),
                (
                    "execution/out/squares/part-00002".to_string(),
                    "64\n100\n".to_string(),
                ),
                (
                    "execution/out/squares/_SUCCESS".to_string(),
                    String::new(),
                ),
            ]),
        },
        Row {
            case: "a program that raises",
            source: r#"
raise ValueError("the submitted program failed")
"#
            .to_string(),
            arguments: Vec::new(),
            parameters: None,
            // The program's OWN exception, as the engine that ran it reported it.
            ends: Ends::Fails(vec![
                "ValueError".to_string(),
                "the submitted program failed".to_string(),
            ]),
        },
        Row {
            case: "a program that exits with a status of its own",
            source: r#"
import sys

sys.exit(3)
"#
            .to_string(),
            arguments: Vec::new(),
            parameters: None,
            // A non-zero exit is the program failing, and the STATUS it exited with is what the
            // run reports: "the main function must exit with a zero exit code" is the rule a
            // submitted program's run ends by, so what failed the run is that status and not
            // the interpreter's class for an exit.
            ends: Ends::Fails(vec!["exited with status".to_string(), "3".to_string()]),
        },
    ]
}

/// The key one row's program is put under.
fn program_key(ordinal: usize) -> String {
    format!("execution/programs/program-{ordinal}.py")
}

/// A floating-point member of a utilisation structure, which must be present.
fn utilisation(case: &str, utilisation: &Value, member: &str) -> f64 {
    utilisation[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to be reported, got {utilisation}")
    })
}

/// The text of one object of the suite's bucket.
async fn object_text(router: &MultiServiceRouter, key: &str) -> String {
    String::from_utf8_lossy(&get_object(router, key).await).to_string()
}

#[tokio::test]
async fn a_job_run_runs_its_submitted_program_and_reports_what_it_took() {
    let router = emulator();
    let rows = rows();
    given_spark_bucket(&router).await;
    let application_id = started_application(&router, "tok-job-run-execution").await;

    // Every program is put first and every run submitted before any is polled, so the clock
    // walks them together rather than one after another.
    for (ordinal, row) in rows.iter().enumerate() {
        put_object(
            &router,
            &program_key(ordinal),
            Bytes::from(row.source.clone()),
        )
        .await;
    }
    let mut submitted: Vec<String> = Vec::new();
    for (ordinal, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut driver = json!({
            "sparkSubmit": {
                "entryPoint": format!("s3://{SPARK_BUCKET}/{}", program_key(ordinal)),
                "entryPointArguments": row.arguments.clone(),
            }
        });
        if let Some(parameters) = row.parameters {
            driver["sparkSubmit"]["sparkSubmitParameters"] = json!(parameters);
        }
        let answered = start_job_run(
            &router,
            &application_id,
            json!({
                "clientToken": format!("tok-run-{ordinal}"),
                "executionRoleArn": EXECUTION_ROLE,
                "jobDriver": driver,
                "tags": { "owner": "suite" },
                "retryPolicy": { "maxAttempts": 1 },
                "configurationOverrides": {
                    "monitoringConfiguration": {
                        "managedPersistenceMonitoringConfiguration": { "enabled": true }
                    }
                },
            }),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: StartJobRun expected 200, got {} with {:?}",
            answered.status, answered.body
        );
        submitted.push(
            answered
                .at("/jobRunId")
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: StartJobRun answers a jobRunId, got {:?}", answered.body)
                })
                .to_string(),
        );
    }

    for (row, job_run_id) in rows.iter().zip(&submitted) {
        let case = row.case;
        let run = settled_job_run(&router, &application_id, job_run_id)
            .await
            .at("/jobRun");
        let state = run["state"].as_str().unwrap_or_default().to_string();
        assert!(
            TERMINAL_STATES.contains(&state.as_str()),
            "case {case:?}: the run must come to rest, got {state:?} with {run}"
        );

        // Whatever the program came to, the run reports what the submit asked for and what the
        // run itself took.
        assert_eq!(
            run["mode"],
            json!("BATCH"),
            "case {case:?}: a run submitted with no mode is a BATCH run, got {run}"
        );
        assert_eq!(
            run["retryPolicy"]["maxAttempts"],
            json!(1),
            "case {case:?}: the submitted retry policy is reported back, got {run}"
        );
        assert_eq!(
            run["tags"],
            json!({ "owner": "suite" }),
            "case {case:?}: the submitted tags are reported back, got {run}"
        );
        assert_eq!(
            run["configurationOverrides"]["monitoringConfiguration"]
                ["managedPersistenceMonitoringConfiguration"]["enabled"],
            json!(true),
            "case {case:?}: the submitted configuration overrides are reported back, got {run}"
        );
        assert_eq!(
            run["extendedSupportEnabled"],
            json!(false),
            "case {case:?}: the run reports its extended-support flag, got {run}"
        );

        // It EXECUTED: it moved to RUNNING, it ended no earlier than it started, and the
        // duration it reports is that span.
        let started_at = run["startedAt"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a run that executed reports startedAt, got {run}")
        });
        let ended_at = run["endedAt"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a terminated run reports endedAt, got {run}")
        });
        assert!(
            started_at <= ended_at,
            "case {case:?}: expected startedAt <= endedAt, got {started_at} and {ended_at}"
        );
        let duration = run["totalExecutionDurationSeconds"]
            .as_f64()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a terminated run reports its duration, got {run}")
            });
        let span = ended_at - started_at;
        assert!(
            duration >= span && duration <= span + 1.0,
            "case {case:?}: expected the duration to be the span it executed ({span}s) rounded \
             up, got {duration}"
        );
        let queued = run["queuedDurationMilliseconds"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: the run reports the time it spent QUEUED, got {run}")
        });
        assert!(
            queued >= 0.0,
            "case {case:?}: expected a queued duration, got {queued}"
        );

        // ... and what it consumed: the aggregate over the span it executed, and the billed
        // figures under the documented one-minute minimum and 20 GB of free storage.
        let total = run["totalResourceUtilization"].clone();
        let billed = run["billedResourceUtilization"].clone();
        for member in ["vCPUHour", "memoryGBHour", "storageGBHour"] {
            assert!(
                utilisation(case, &total, member) > 0.0,
                "case {case:?}: expected {member} to be what the run used, got {total}"
            );
        }
        let total_v_cpu = utilisation(case, &total, "vCPUHour");
        let billed_v_cpu = utilisation(case, &billed, "vCPUHour");
        assert!(
            billed_v_cpu >= total_v_cpu,
            "case {case:?}: the billed vCPU-hours cover at least the minimum usage, got \
             {billed_v_cpu} against {total_v_cpu}"
        );
        // Each row's driver holds the per-worker storage that is not billed, so nothing of its
        // storage is.
        assert_eq!(
            utilisation(case, &billed, "storageGBHour"),
            0.0,
            "case {case:?}: a worker at the free storage size is billed no storage, got {billed}"
        );
        let v_cpu_per_hour = total_v_cpu / (duration / 3600.0);
        assert!(
            billed_v_cpu >= v_cpu_per_hour * BILLED_MINIMUM_HOURS - f64::EPSILON,
            "case {case:?}: expected at least the one-minute minimum billed, got {billed}"
        );

        match &row.ends {
            Ends::Succeeds(objects) => {
                assert_eq!(
                    run["state"],
                    json!("SUCCESS"),
                    "case {case:?}: a program that exited cleanly succeeds, got {run}"
                );
                assert_eq!(
                    run["stateDetails"],
                    json!(""),
                    "case {case:?}: a successful run carries no state details, got {run}"
                );
                // The objects the program wrote are objects the store really holds.
                for (key, expected) in objects {
                    let stored = object_text(&router, key).await;
                    assert_eq!(
                        &stored, expected,
                        "case {case:?}: expected {key:?} to hold {expected:?}, got {stored:?}"
                    );
                }
            }
            Ends::Fails(fragments) => {
                assert_eq!(
                    run["state"],
                    json!("FAILED"),
                    "case {case:?}: a program that failed fails its run, got {run}"
                );
                let details = run["stateDetails"].as_str().unwrap_or_default().to_string();
                for fragment in fragments {
                    assert!(
                        details.contains(fragment),
                        "case {case:?}: expected the details to carry {fragment:?}, got \
                         {details:?}"
                    );
                }
                assert!(
                    !details.contains("emulator"),
                    "case {case:?}: a run that really failed reports the program's own error, \
                     got {details:?}"
                );
            }
        }
    }
}

/// The MODE a run is in and the retry policy in force on it are reported by every read: the
/// submit's own values, or the default for the mode where the submit named none.
///
/// The rows differ along the mode (named and absent) and along which member of the policy the
/// submit set — `RetryPolicy$maxAttempts` "is only applicable for BATCH mode" and
/// `maxFailedAttemptsPerHour` "is only applicable for STREAMING mode", so each mode's own
/// member is the one that carries a value.
#[tokio::test]
async fn a_read_reports_the_mode_and_the_retry_policy_in_force() {
    /// One row of the projection table: how the submit names the mode and the retry policy,
    /// and what a read must then report.
    struct Projection {
        case: &'static str,
        mode: Option<&'static str>,
        policy: Option<Value>,
        expected_mode: &'static str,
        max_attempts: Option<i64>,
        per_hour: Option<i64>,
    }

    let cases = [
        Projection {
            case: "no mode and no policy",
            mode: None,
            policy: None,
            expected_mode: "BATCH",
            max_attempts: Some(1),
            per_hour: None,
        },
        Projection {
            case: "a batch run with a policy of its own",
            mode: Some("BATCH"),
            policy: Some(json!({ "maxAttempts": 4 })),
            expected_mode: "BATCH",
            max_attempts: Some(4),
            per_hour: None,
        },
        Projection {
            case: "a streaming run with no policy",
            mode: Some("STREAMING"),
            policy: None,
            expected_mode: "STREAMING",
            max_attempts: None,
            per_hour: Some(5),
        },
        Projection {
            case: "a streaming run with a policy of its own",
            mode: Some("STREAMING"),
            policy: Some(json!({ "maxFailedAttemptsPerHour": 2 })),
            expected_mode: "STREAMING",
            max_attempts: None,
            per_hour: Some(2),
        },
    ];

    let router = emulator();
    given_spark_bucket(&router).await;
    let application_id = started_application(&router, "tok-job-run-projection").await;
    // One program, submitted by every row: what is under test is the projection of the submit,
    // which is set when the run is accepted.
    let key = "execution/programs/noop.py";
    put_object(&router, key, Bytes::from_static(b"pass\n")).await;

    for (index, row) in cases.into_iter().enumerate() {
        let case = row.case;
        let mut request = json!({
            "clientToken": format!("tok-projection-{index}"),
            "executionRoleArn": EXECUTION_ROLE,
            "jobDriver": {
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/{key}") }
            },
        });
        if let Some(mode) = row.mode {
            request["mode"] = json!(mode);
        }
        if let Some(policy) = row.policy {
            request["retryPolicy"] = policy;
        }
        let answered = start_job_run(&router, &application_id, request).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: StartJobRun expected 200, got {} with {:?}",
            answered.status, answered.body
        );
        let job_run_id = answered
            .at("/jobRunId")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartJobRun answers a jobRunId"))
            .to_string();
        let read = get_job_run(&router, &application_id, &job_run_id)
            .await
            .at("/jobRun");

        assert_eq!(
            read["mode"],
            json!(row.expected_mode),
            "case {case:?}: expected mode {:?}, got {read}",
            row.expected_mode
        );
        assert_eq!(
            read["retryPolicy"]["maxAttempts"].as_i64(),
            row.max_attempts,
            "case {case:?}: expected maxAttempts {:?}, got {read}",
            row.max_attempts
        );
        assert_eq!(
            read["retryPolicy"]["maxFailedAttemptsPerHour"].as_i64(),
            row.per_hour,
            "case {case:?}: expected maxFailedAttemptsPerHour {:?}, got {read}",
            row.per_hour
        );
        // A run submitted with no tags carries the EMPTY tag map, not no tag map, and the
        // monitoring configuration in force is reported whether the submit named one or not.
        assert_eq!(
            read["tags"],
            json!({}),
            "case {case:?}: expected the empty tag map, got {read}"
        );
        assert_eq!(
            read["configurationOverrides"]["monitoringConfiguration"]
                ["managedPersistenceMonitoringConfiguration"]["enabled"],
            json!(true),
            "case {case:?}: expected the monitoring configuration in force, got {read}"
        );
    }
}
