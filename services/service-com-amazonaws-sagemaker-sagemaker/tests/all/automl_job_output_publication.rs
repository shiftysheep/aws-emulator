// SPDX-License-Identifier: CC0-1.0

//! WHEN and WHERE an AutoML job's own output appears in the caller's Amazon S3 bucket —
//! driven end to end over the wire with SageMaker, Amazon S3 and IAM on ONE shared engine, the
//! way the production router mounts every service, so what is asserted is what a client sees.
//!
//! RULE: the objects an AutoML job's run builds — one `model.tar.gz` per candidate and the two
//! notebooks `AutoMLJobArtifacts` reports — appear under `OutputDataConfig.S3OutputPath` when
//! the stage of the work that writes them falls due, and nowhere else; so a job whose work a
//! caller forced to shut down before that stage ("a method for forcing a running job to shut
//! down", `StopAutoMLJob`) adds NOTHING to the bucket, however long the caller then waits.
//!
//! That is the invariant a teardown depends on: a client that deletes the objects it put in a
//! bucket can then delete the bucket itself, because a job it stopped left nothing of its own
//! behind for `DeleteBucket` to refuse — and a bucket that does still hold a finished job's
//! output is refused until the client deletes what the listing shows it.
//!
//! The rows differ along what the rule generalises over: where the output path points (a
//! prefix of the dataset's own bucket, that prefix without its trailing delimiter, the
//! bucket's root), and — across the two tests — whether the job was stopped or left to run.
//!
//! Every wait here is a poll for the CONDITION, bounded by this suite's one generous deadline
//! ([`super::sagemaker_job_execution_over_s3::SETTLE_BUDGET`]), so a loaded host takes more
//! turns of the loop rather than reaching a different answer.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    AUTO_ML_JOB_TERMINAL_AFTER, CANDIDATE_EPOCH_BUDGETS,
};

use super::model_artifact_admission::{str_field, Emulator};
use super::sagemaker_job_execution_over_s3::{
    allow, given_job_role, listed_keys, look_again, SETTLE_BUDGET,
};

/// How long after the last create the stopped rows keep watching their buckets: past the
/// instant the clock would have owed those jobs' own work its end
/// (`state::AUTO_ML_JOB_TERMINAL_AFTER`), with room to spare, so a run whose output was only
/// deferred rather than dropped is caught publishing it.
const WATCH_PAST_THE_WORK: Duration = AUTO_ML_JOB_TERMINAL_AFTER.saturating_add(Duration::from_secs(2));

/// How often the watch above looks again.
const WATCH_POLL: Duration = Duration::from_millis(100);

/// How many objects one run's candidates produce: one fitted model each, which is the length
/// of the budgets the run fits its candidates over (read from the constant, so the expectation
/// tracks it).
const CANDIDATES: usize = CANDIDATE_EPOCH_BUDGETS.len();

/// The members of `AutoMLJobArtifacts`, each naming one notebook object the job wrote
/// (`smithy_query(query="shape",shape="AutoMLJobArtifacts")`).
const ARTIFACT_MEMBERS: [&str; 2] = [
    "DataExplorationNotebookLocation",
    "CandidateDefinitionNotebookLocation",
];

/// One row: the bucket it stages its dataset in, the job it submits over it, and the output
/// location that job writes under.
struct Row {
    case: &'static str,
    bucket: &'static str,
    job: &'static str,
    /// The key the output path names under the row's own bucket; empty for the bucket's root.
    output_key: &'static str,
}

/// The key every row stages its dataset at.
const DATASET_KEY: &str = "data/train.csv";

/// Comma-separated records of the tabular form an AutoML channel carries: a numeric target in
/// the first column and two numeric features after it, under the header row the default
/// `ContentType` of a tabular channel declares (`text/csv;header=present`).
fn dataset() -> String {
    let mut csv = String::from("y,x1,x2\n");
    for row in 0..20u32 {
        let first = f64::from(row);
        let second = f64::from(row % 7);
        csv.push_str(&format!("{},{first},{second}\n", 3.0 + first + second));
    }
    csv
}

/// The `CreateAutoMLJobV2` body for `row`, as a tabular job over the dataset its bucket holds.
fn create_body(row: &Row, role_arn: &str) -> Value {
    json!({
        "AutoMLJobName": row.job,
        "AutoMLJobInputDataConfig": [{
            "ChannelType": "training",
            "ContentType": "text/csv;header=present",
            "CompressionType": "None",
            "DataSource": {
                "S3DataSource": {
                    "S3DataType": "S3Prefix",
                    "S3Uri": format!("s3://{}/data/", row.bucket),
                },
            },
        }],
        "OutputDataConfig": { "S3OutputPath": format!("s3://{}/{}", row.bucket, row.output_key) },
        "AutoMLProblemTypeConfig": { "TabularJobConfig": { "TargetAttributeName": "y" } },
        "RoleArn": role_arn,
    })
}

/// The grant the rows' execution role carries: every Amazon S3 action a job needs, over every
/// bucket the rows use.
fn grant_over(buckets: &[&str]) -> Value {
    let mut resources: Vec<Value> = Vec::new();
    for bucket in buckets {
        resources.push(json!(format!("arn:aws:s3:::{bucket}")));
        resources.push(json!(format!("arn:aws:s3:::{bucket}/*")));
    }
    allow(
        json!(["s3:GetObject", "s3:PutObject", "s3:ListBucket"]),
        Value::Array(resources),
    )
}

/// Stage `row`'s bucket and dataset, then submit its job.
async fn given_job(emulator: &Emulator, row: &Row, role_arn: &str) {
    emulator.given_bucket(row.bucket).await;
    emulator
        .given_object(row.bucket, DATASET_KEY, &dataset())
        .await;
    emulator
        .sagemaker_ok(row.case, "CreateAutoMLJobV2", &create_body(row, role_arn))
        .await;
}

/// Describe `job` again until its `AutoMLJobStatus` is `wanted`, answering the read that saw
/// it. The wait is on the CONDITION, so a slower host takes more turns of the loop.
async fn poll_until_status(emulator: &Emulator, case: &str, job: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = emulator
            .sagemaker_ok(case, "DescribeAutoMLJobV2", &json!({ "AutoMLJobName": job }))
            .await;
        if str_field(&read, "AutoMLJobStatus") == wanted {
            return read;
        }
        look_again(
            deadline,
            case,
            &format!("the AutoML job {job} reaches {wanted}"),
            &format!("{read}"),
        )
        .await;
    }
}

/// The key part of an `s3://<bucket>/<key>` location.
fn key_of(uri: &str) -> String {
    uri.split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map_or_else(String::new, |(_, key)| key.to_string())
}

/// Where a job's own output goes under `output_key`: the location's own prefix, then the job's
/// name, which is the prefix every object of that job sits under.
fn job_prefix(output_key: &str, job: &str) -> String {
    let prefix = output_key.trim_end_matches('/');
    if prefix.is_empty() {
        format!("{job}/")
    } else {
        format!("{prefix}/{job}/")
    }
}

/// Delete `key` from `bucket`, as a client clearing up after itself does.
async fn delete_object(emulator: &Emulator, case: &str, bucket: &str, key: &str) {
    let (status, body) = emulator
        .s3("DELETE", &format!("/{bucket}/{key}"), &[])
        .await;
    assert_eq!(
        status,
        204,
        "case {case:?}: deleting {bucket}/{key} must answer 204, got {status} {}",
        String::from_utf8_lossy(&body)
    );
}

/// `DELETE /<bucket>` — `DeleteBucket` — as the (status, body) pair it answered.
async fn delete_bucket(emulator: &Emulator, bucket: &str) -> (u16, String) {
    let (status, body) = emulator.s3("DELETE", &format!("/{bucket}"), &[]).await;
    (status, String::from_utf8_lossy(&body).to_string())
}

/// RULE: a job whose work a caller forced to shut down adds nothing of its own to the bucket,
/// however long the caller then waits — so a client that deletes the objects it staged can
/// delete the bucket itself, which `DeleteBucket` answers 204.
///
/// The rows differ along where the job's output path points, which is what decides where its
/// output would have gone.
#[tokio::test]
async fn an_auto_ml_job_a_caller_stops_leaves_nothing_in_the_bucket() {
    let rows = [
        Row {
            case: "a prefix of the dataset's own bucket",
            bucket: "automl-stopped-prefix",
            job: "stoppedprefix",
            output_key: "output/",
        },
        Row {
            case: "an output path with no trailing delimiter",
            bucket: "automl-stopped-bare",
            job: "stoppedbare",
            output_key: "output",
        },
        Row {
            case: "the bucket's own root",
            bucket: "automl-stopped-root",
            job: "stoppedroot",
            output_key: "",
        },
    ];

    let emulator = Emulator::new();
    let buckets: Vec<&str> = rows.iter().map(|row| row.bucket).collect();
    let role_arn = given_job_role(&emulator, &grant_over(&buckets)).await;

    // Every row's job is submitted and then shut down, so all of them wait out ONE window
    // below rather than one each.
    for row in &rows {
        given_job(&emulator, row, &role_arn).await;
        let (status, stopped) = emulator
            .sagemaker("StopAutoMLJob", &json!({ "AutoMLJobName": row.job }))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected StopAutoMLJob to answer 200, got {status} with {stopped}",
            row.case
        );
    }
    for row in &rows {
        poll_until_status(&emulator, row.case, row.job, "Stopped").await;
    }

    // Past the instant the clock would have owed each job's own work its end: a run whose
    // output was merely deferred rather than dropped would publish it inside this window.
    let watch_until = Instant::now() + WATCH_PAST_THE_WORK;
    loop {
        for row in &rows {
            let held = listed_keys(&emulator, row.bucket, "").await;
            assert_eq!(
                held,
                vec![DATASET_KEY.to_string()],
                "case {:?}: a job that was shut down adds nothing, got {held:?}",
                row.case
            );
        }
        if Instant::now() >= watch_until {
            break;
        }
        tokio::time::sleep(WATCH_POLL).await;
    }

    // So the teardown a client drives from its own listing empties the bucket, and the bucket
    // itself can then be deleted.
    for row in &rows {
        delete_object(&emulator, row.case, row.bucket, DATASET_KEY).await;
        let (status, body) = delete_bucket(&emulator, row.bucket).await;
        assert_eq!(
            status, 204,
            "case {:?}: deleting the emptied bucket must answer 204, got {status} {body}",
            row.case
        );
    }
}

/// RULE: a job left to run publishes the objects its run built — one fitted model per candidate
/// and the two notebooks it reports as its artifacts — under its OWN output location and
/// nowhere else; a bucket still holding them is refused `DeleteBucket` until the client deletes
/// what the listing shows it, and then answers 204.
///
/// The rows differ along where the job's output path points.
#[tokio::test]
async fn an_auto_ml_job_left_to_run_publishes_its_output_under_its_own_location() {
    let rows = [
        Row {
            case: "a prefix of the dataset's own bucket",
            bucket: "automl-ran-prefix",
            job: "ranprefix",
            output_key: "output/",
        },
        Row {
            case: "an output path with no trailing delimiter",
            bucket: "automl-ran-bare",
            job: "ranbare",
            output_key: "output",
        },
        Row {
            case: "the bucket's own root",
            bucket: "automl-ran-root",
            job: "ranroot",
            output_key: "",
        },
    ];

    let emulator = Emulator::new();
    let buckets: Vec<&str> = rows.iter().map(|row| row.bucket).collect();
    let role_arn = given_job_role(&emulator, &grant_over(&buckets)).await;

    // Every row's job is submitted first, so all of them walk their stages inside ONE window.
    for row in &rows {
        given_job(&emulator, row, &role_arn).await;
    }

    for row in &rows {
        let case = row.case;
        let settled = poll_until_status(&emulator, case, row.job, "Completed").await;

        // Every object the job reports is one Amazon S3 really holds, and every object the
        // bucket gained sits under the job's own output location.
        let prefix = job_prefix(row.output_key, row.job);
        let held = listed_keys(&emulator, row.bucket, "").await;
        for member in ARTIFACT_MEMBERS {
            let reported = str_field(
                settled
                    .get("AutoMLJobArtifacts")
                    .unwrap_or_else(|| panic!("case {case:?}: no AutoMLJobArtifacts in {settled}")),
                member,
            );
            let key = key_of(&reported);
            assert!(
                held.contains(&key),
                "case {case:?}: {member} names {reported}, which the bucket must hold, got \
                 {held:?}"
            );
        }
        let artifact = key_of(&str_field(
            settled
                .pointer("/BestCandidate/InferenceContainers/0")
                .unwrap_or_else(|| panic!("case {case:?}: no inference container in {settled}")),
            "ModelDataUrl",
        ));
        assert!(
            held.contains(&artifact),
            "case {case:?}: the best candidate's ModelDataUrl {artifact} must be an object the \
             bucket holds, got {held:?}"
        );
        for key in &held {
            assert!(
                key == DATASET_KEY || key.starts_with(&prefix),
                "case {case:?}: the job writes only under {prefix}, got the key {key:?} among \
                 {held:?}"
            );
        }
        // What the run produced, and nothing else: the dataset the caller staged, one fitted
        // model per candidate and the two notebooks.
        assert_eq!(
            held.len(),
            1 + CANDIDATES + ARTIFACT_MEMBERS.len(),
            "case {case:?}: the bucket holds the dataset, one model per candidate and both \
             notebooks, got {held:?}"
        );

        // A bucket that still holds a finished job's output is not empty, so the delete is
        // refused; once the client has deleted everything the listing shows it, it is served.
        let (status, body) = delete_bucket(&emulator, row.bucket).await;
        assert_eq!(
            status, 409,
            "case {case:?}: a bucket still holding the job's output must be refused, got \
             {status} {body}"
        );
        for key in &held {
            delete_object(&emulator, case, row.bucket, key).await;
        }
        let (status, body) = delete_bucket(&emulator, row.bucket).await;
        assert_eq!(
            status, 204,
            "case {case:?}: deleting the emptied bucket must answer 204, got {status} {body}"
        );
    }
}
