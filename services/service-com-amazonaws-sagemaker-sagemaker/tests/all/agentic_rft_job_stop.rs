// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `StopJob`, over the model-customization jobs
//! `CreateJob` persists.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, and
//! every stop is proven by reading the job back through `DescribeJob` and `ListJobs`.
//!
//! RULE: a stop of a running job sets its status to `Stopping`, and the CLOCK — not a read
//! — then owes it the terminal `Stopped`, with the instant that move fell due reported as
//! the job's `EndTime` and as the end of its `Stopping` stretch. A pair naming no job is
//! refused with the modelled `ResourceNotFound`, and a job whose run is already over has
//! nothing left to stop.
//!
//! The tests assert that rule over a TABLE of inputs rather than one recorded call: the
//! job's category, the shape of its name on both published bounds of `JobName`, the Region
//! the caller signed for, and whether the create carried `Tags` — none of which has any
//! bearing on whether a running job can be stopped. Every wait is a poll for the CONDITION
//! under a deadline far longer than the span the state gives the stop, so no case is
//! decided by how fast this host ran.
//!
//! The harness (`Emulator`, `error_code`, `message`, `str_field`) is the one
//! `inference_deployment_lifecycle` defines for this target.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// Far longer than `state::JOB_STOPS_AFTER`, the span the state gives the stop, so a loaded
/// host still settles well inside it: the deadline bounds a BROKEN emulator, never the
/// condition a case waits for.
const STOPPED_DEADLINE: Duration = Duration::from_secs(120);

/// How often a poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// A `JobConfigSchemaVersion` satisfying the modelled `^\d+\.\d+\.\d+$` and `len 5..16`.
const SCHEMA_VERSION: &str = "1.0.0";

/// The two reinforcement-fine-tuning members of the `JobCategory` enum this service's job
/// operations take.
///
/// Catalog source: `smithy_query(query="operation", operation="StopJob")` — `JobCategory`
/// is `one of: AgentRFT | AgentRFTEvaluation`.
const JOB_CATEGORIES: [&str; 2] = ["AgentRFT", "AgentRFTEvaluation"];

/// The job KEY a stop names, as the ARN the refusal of an unresolved pair reports it by:
/// `arn:aws:sagemaker:<region>:<account>:job/<JobCategory>/<JobName>`, written out here
/// rather than derived, so the expectation does not come from the code under test.
///
/// Form source: `JobArn`'s own pattern
/// (`^arn:(aws[a-z\-]*):sagemaker:[a-z0-9\-]+:[0-9]{12}:job/[a-zA-Z0-9]+/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`),
/// which puts the category between the resource type and the name.
fn job_key_arn(region: &str, category: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:job/{category}/{name}")
}

/// A `JobConfigDocument` conforming to the schema this service publishes for both
/// categories through `DescribeJobSchemaVersion`.
fn config_document() -> String {
    json!({
        "AgentConfig": { "MaxTurns": 8 },
        "InputDataConfig": { "S3Uri": "s3://prompts/train" },
        "ModelPackageConfig": { "BaseModel": "demo-model" },
        "OutputDataConfig": { "S3Uri": "s3://artifacts/out" },
        "TrainingConfig": { "Epochs": 1 },
    })
    .to_string()
}

/// One row of the stop table: what the rule generalises over.
struct Row {
    case: &'static str,
    name: &'static str,
    category: &'static str,
    region: &'static str,
    tagged: bool,
}

/// The stop table. Rows differ along the job's category, the shape of its name (`JobName`
/// is `len 1..63` with pattern `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, so the rows sit on
/// both published bounds and in between), the Region the caller signed for, and whether
/// the create carried `Tags`.
fn stop_rows() -> [Row; 4] {
    [
        Row {
            case: "the shortest name a job can have",
            // `JobName`'s minimum length of 1.
            name: "j",
            category: JOB_CATEGORIES[0],
            region: "us-east-1",
            tagged: false,
        },
        Row {
            case: "a hyphenated name, another region",
            name: "agentic-rft-rollout-1",
            category: JOB_CATEGORIES[0],
            region: "eu-west-1",
            tagged: true,
        },
        Row {
            case: "the evaluation category",
            name: "eval2run3",
            category: JOB_CATEGORIES[1],
            region: "us-west-2",
            tagged: false,
        },
        Row {
            case: "the 63-character maximum",
            // `JobName`'s maximum length of 63.
            name: "a234567890123456789012345678901234567890123456789012345678901b",
            category: JOB_CATEGORIES[1],
            region: "ap-southeast-2",
            tagged: true,
        },
    ]
}

/// A `CreateJob` body for `row`.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "JobName": row.name,
        "JobCategory": row.category,
        "JobConfigSchemaVersion": SCHEMA_VERSION,
        "JobConfigDocument": config_document(),
        "RoleArn": ROLE_ARN,
    });
    if row.tagged {
        body["Tags"] = json!([{ "Key": "team", "Value": "rl" }]);
    }
    body
}

/// Create the row's job, requiring the create to answer 200.
async fn given_job(emulator: &Emulator, row: &Row) {
    let (status, created) = emulator
        .call_in(row.region, "CreateJob", &create_body(row))
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected CreateJob to answer 200, got {status} with {created}",
        row.case
    );
}

/// `StopJob` for `category` / `name` in `region`, as the raw (status, body) pair, so a
/// test can assert on a refusal as well as on a stopped job.
async fn stop(emulator: &Emulator, region: &str, category: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "StopJob",
            &json!({ "JobName": name, "JobCategory": category }),
        )
        .await
}

/// `DescribeJob` for `category` / `name` in `region`, as the raw (status, body) pair.
async fn describe(emulator: &Emulator, region: &str, category: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DescribeJob",
            &json!({ "JobName": name, "JobCategory": category }),
        )
        .await
}

/// `DescribeJob` for the row's job, requiring a 200.
async fn described(emulator: &Emulator, row: &Row) -> Value {
    let (status, body) = describe(emulator, row.region, row.category, row.name).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected DescribeJob to answer 200, got {status} with {body}",
        row.case
    );
    body
}

/// Poll `DescribeJob` until the row's job reports `status`, answering that last read.
///
/// The wait is on the CONDITION rather than on a span, so a loaded host takes more turns of
/// this loop rather than reaching a different answer.
async fn poll_until_status(emulator: &Emulator, row: &Row, status: &str) -> Value {
    let deadline = Instant::now() + STOPPED_DEADLINE;
    loop {
        let read = described(emulator, row).await;
        if str_field(&read, "JobStatus") == status {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the job {} must reach {status} within {STOPPED_DEADLINE:?}; last saw \
             {read}",
            row.case,
            row.name
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `(Status, StartTime, EndTime)` triples a read reports as the job's secondary-status
/// history, in the order it reports them.
fn transitions(read: &Value, case: &str) -> Vec<(String, f64, Option<f64>)> {
    read.get("SecondaryStatusTransitions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: SecondaryStatusTransitions is required: {read}"))
        .iter()
        .map(|entry| {
            let start = entry
                .get("StartTime")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("case {case:?}: expected a StartTime in {entry}"));
            (
                str_field(entry, "Status"),
                start,
                entry.get("EndTime").and_then(Value::as_f64),
            )
        })
        .collect()
}

/// The `f64` a required timestamp member carries.
fn instant(read: &Value, member: &str, case: &str) -> f64 {
    read.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected {member} in {read}"))
}

/// The `JobSummary` `ListJobs` reports for the row's job.
async fn summary(emulator: &Emulator, row: &Row) -> Value {
    let (status, listed) = emulator
        .call_in(
            row.region,
            "ListJobs",
            &json!({ "JobCategory": row.category }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected ListJobs to answer 200, got {status} with {listed}",
        row.case
    );
    listed
        .get("JobSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| str_field(summary, "JobName") == row.name)
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the listing to report the job {}, got {listed}",
                row.case, row.name
            )
        })
}

/// RULE: a stop of a running job sets its status to `Stopping` — observable, because the
/// span is never zero — and the CLOCK then owes it the terminal `Stopped`, whose due
/// instant is the job's `EndTime`, the end of its `Stopping` stretch and its
/// `LastModifiedTime`, stable across later reads and reported by every reader.
#[tokio::test]
async fn stopping_a_running_job_moves_it_to_stopping_then_stopped() {
    for row in stop_rows() {
        let case = row.case;
        let emulator = Emulator::new();
        given_job(&emulator, &row).await;

        let created = described(&emulator, &row).await;
        let created_at = instant(&created, "CreationTime", case);

        let (status, answered) = stop(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StopJob to answer 200, got {status} with {answered}"
        );

        // "When you call StopJob, Amazon SageMaker sets the job status to Stopping": the
        // span is never zero, so the first read a caller can make still finds the transient
        // status.
        let stopping = described(&emulator, &row).await;
        assert_eq!(
            (
                str_field(&stopping, "JobStatus"),
                str_field(&stopping, "SecondaryStatus")
            ),
            ("Stopping".to_string(), "Stopping".to_string()),
            "case {case:?}: expected the transient Stopping status after the stop, got \
             {stopping}"
        );
        assert!(
            stopping.get("EndTime").is_none(),
            "case {case:?}: a job that has not finished stopping has not ended, so it reports \
             no EndTime, got {stopping}"
        );
        let in_flight = transitions(&stopping, case);
        let requested_at = instant(&stopping, "LastModifiedTime", case);
        assert_eq!(
            in_flight
                .iter()
                .map(|(status, _, end)| (status.as_str(), end.is_some()))
                .collect::<Vec<_>>(),
            vec![("Starting", true), ("Stopping", false)],
            "case {case:?}: expected the Starting stretch closed and the Stopping one open, \
             got {stopping}"
        );
        assert_eq!(
            (in_flight[0].1, in_flight[0].2, in_flight[1].1),
            (created_at, Some(requested_at), requested_at),
            "case {case:?}: expected the Starting stretch to run from the creation to the \
             stop and the Stopping one to start there, got {stopping}"
        );

        // "After the job stops, the status changes to Stopped": owed by the clock, so the
        // wait is a poll for that status.
        let stopped = poll_until_status(&emulator, &row, "Stopped").await;
        assert_eq!(
            str_field(&stopped, "SecondaryStatus"),
            "Stopped",
            "case {case:?}: expected the secondary status to follow the job's own, got \
             {stopped}"
        );
        let ended_at = instant(&stopped, "EndTime", case);
        assert!(
            ended_at > requested_at && ended_at > created_at,
            "case {case:?}: expected the job to have ended after the stop that asked it to \
             ({requested_at}) and after its creation ({created_at}), got {ended_at} in \
             {stopped}"
        );
        assert_eq!(
            instant(&stopped, "LastModifiedTime", case),
            ended_at,
            "case {case:?}: expected the job's last modification to be the move that ended \
             it, got {stopped}"
        );
        assert_eq!(
            transitions(&stopped, case)
                .iter()
                .map(|(status, start, end)| (status.clone(), *start, *end))
                .collect::<Vec<_>>(),
            vec![
                ("Starting".to_string(), created_at, Some(requested_at)),
                ("Stopping".to_string(), requested_at, Some(ended_at)),
                ("Stopped".to_string(), ended_at, None),
            ],
            "case {case:?}: expected the three stretches the job has been through, got \
             {stopped}"
        );
        assert!(
            stopped.get("FailureReason").is_none(),
            "case {case:?}: a job the caller stopped has not failed, got {stopped}"
        );
        // What the create stored is replayed unchanged by the stop.
        assert_eq!(
            (
                str_field(&stopped, "JobArn"),
                str_field(&stopped, "JobConfigDocument"),
                str_field(&stopped, "RoleArn"),
            ),
            (
                job_key_arn(row.region, row.category, row.name),
                config_document(),
                ROLE_ARN.to_string(),
            ),
            "case {case:?}: expected the stop to leave the stored job's own members alone, \
             got {stopped}"
        );

        // The move happened once: a later read reports exactly the same job, so the
        // terminal status and its instants are stable and no read re-stamps them.
        let again = described(&emulator, &row).await;
        assert_eq!(
            again, stopped,
            "case {case:?}: expected the stopped job to be stable across reads, got {again}"
        );

        // The listing reports the status and the end a read reports, so a client that polls
        // either one sees the same job.
        let listed = summary(&emulator, &row).await;
        assert_eq!(
            (
                str_field(&listed, "JobStatus"),
                str_field(&listed, "JobSecondaryStatus"),
                listed.get("EndTime").and_then(Value::as_f64),
            ),
            ("Stopped".to_string(), "Stopped".to_string(), Some(ended_at)),
            "case {case:?}: expected the listing to agree with the reader, got {listed}"
        );
    }
}

/// RULE: a stop of a job whose stop is already in flight is accepted and changes nothing —
/// the job stays `Stopping` and the passage the first stop started is not restarted, so the
/// terminal status still falls due when that first stop made it due.
#[tokio::test]
async fn a_stop_already_in_flight_is_not_restarted() {
    for row in stop_rows() {
        let case = row.case;
        let emulator = Emulator::new();
        given_job(&emulator, &row).await;

        let (status, first) = stop(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first stop to answer 200, got {status} with {first}"
        );
        let in_flight = described(&emulator, &row).await;

        for repeat in 0..2 {
            let (status, again) = stop(&emulator, row.region, row.category, row.name).await;
            assert_eq!(
                status, 200,
                "case {case:?} repeat {repeat}: expected a repeated stop to answer 200, got \
                 {status} with {again}"
            );
            let repeated = described(&emulator, &row).await;
            // Every member, not only the status: a repeat that restarted the passage would
            // move the Stopping stretch's start and the job's LastModifiedTime with it.
            assert_eq!(
                repeated, in_flight,
                "case {case:?} repeat {repeat}: expected the repeated stop to change nothing, \
                 got {repeated}"
            );
        }

        let stopped = poll_until_status(&emulator, &row, "Stopped").await;
        let requested_at = instant(&in_flight, "LastModifiedTime", case);
        assert_eq!(
            transitions(&stopped, case)
                .get(1)
                .map(|(status, start, _)| (status.clone(), *start)),
            Some(("Stopping".to_string(), requested_at)),
            "case {case:?}: expected the terminal status to follow the passage the FIRST stop \
             started at {requested_at}, got {stopped}"
        );
    }
}

/// RULE: `StopJob` stops a RUNNING job, so a job that has reached a status nothing leaves
/// on its own has no run left to stop: the call is refused HTTP 400 `ValidationException`
/// naming the job and the status it found, and the stored job is left exactly as it was.
#[tokio::test]
async fn a_job_that_is_no_longer_running_has_nothing_to_stop() {
    for row in stop_rows() {
        let case = row.case;
        let emulator = Emulator::new();
        given_job(&emulator, &row).await;

        let (status, accepted) = stop(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first stop to answer 200, got {status} with {accepted}"
        );
        let stopped = poll_until_status(&emulator, &row, "Stopped").await;

        let (status, refused) = stop(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a stop of a Stopped job to be refused 400 \
             ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "The job \"{}\" is Stopped and is not running, so there is nothing to stop.",
                row.name
            ),
            "case {case:?}: refusal sentence, got {refused}"
        );

        let unchanged = described(&emulator, &row).await;
        assert_eq!(
            unchanged, stopped,
            "case {case:?}: expected the refused stop to leave the stored job untouched, got \
             {unchanged}"
        );
    }
}

/// RULE: a `(JobCategory, JobName)` pair the account holds no job under names nothing to
/// stop, so the stop is refused with the modelled `ResourceNotFound` — the sentence every job
/// operation words that fact with, naming the name as the caller sent it and the job type its
/// category is spelled by — and creates nothing.
#[tokio::test]
async fn a_pair_that_names_no_job_is_refused_with_resource_not_found() {
    let emulator = Emulator::new();
    let held = Row {
        case: "the one stored job",
        name: "stop-present",
        category: JOB_CATEGORIES[0],
        region: "us-east-1",
        tagged: false,
    };
    given_job(&emulator, &held).await;

    // Rows differ along WHY the pair resolves to nothing: the name was never created, it is
    // a prefix or a suffix of one that was, it differs in case, it is held under the OTHER
    // category (the category is part of a job's identity), or it was never created in
    // another Region.
    let misses: [(&str, &str, &str, &str); 6] = [
        ("never created", "us-east-1", JOB_CATEGORIES[0], "stop-absent"),
        ("a prefix of a stored name", "us-east-1", JOB_CATEGORIES[0], "stop"),
        (
            "a suffix added to a stored name",
            "us-east-1",
            JOB_CATEGORIES[0],
            "stop-present2",
        ),
        (
            "a different case of a stored name",
            "us-east-1",
            JOB_CATEGORIES[0],
            "STOP-PRESENT",
        ),
        (
            "the stored name under the other category",
            "us-east-1",
            JOB_CATEGORIES[1],
            "stop-present",
        ),
        (
            "never created, in another region",
            "eu-central-1",
            JOB_CATEGORIES[0],
            "stop-elsewhere",
        ),
    ];
    for (case, region, category, name) in misses {
        let (status, refused) = stop(&emulator, region, category, name).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ResourceNotFound".to_string()),
            "case {case:?}: expected the modelled ResourceNotFound, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "RFT job not found for key: {}",
                job_key_arn(region, category, name)
            ),
            "case {case:?}: refusal sentence, got {refused}"
        );

        // The refused stop created nothing under the pair it could not resolve.
        let (status, described) = describe(&emulator, region, category, name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the pair to still resolve to no job, got {status} with \
             {described}"
        );
    }

    // The job that IS held was not touched by any of those refusals.
    assert_eq!(
        str_field(&described(&emulator, &held).await, "JobStatus"),
        "InProgress",
        "case {:?}: expected the stored job to be left running",
        held.case
    );
}

/// RULE: a stop acts on the ONE job it names: every other stored job keeps the status it
/// had, whichever of them the caller stopped.
#[tokio::test]
async fn a_stop_moves_only_the_job_it_names() {
    let emulator = Emulator::new();
    // `JobName` is unique to the account whatever category it is created under, so the rows
    // hold three distinct names across both categories: the one that is stopped, one of the
    // same category and one of the other.
    let rows = [
        Row {
            case: "the stopped job",
            name: "stop-shared",
            category: JOB_CATEGORIES[0],
            region: "us-east-1",
            tagged: false,
        },
        Row {
            case: "a job of the other category",
            name: "stop-eval",
            category: JOB_CATEGORIES[1],
            region: "us-east-1",
            tagged: false,
        },
        Row {
            case: "another job of the stopped job's category",
            name: "stop-other",
            category: JOB_CATEGORIES[0],
            region: "us-east-1",
            tagged: true,
        },
    ];
    for row in &rows {
        given_job(&emulator, row).await;
    }

    let (status, answered) = stop(&emulator, rows[0].region, rows[0].category, rows[0].name).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the stop to answer 200, got {status} with {answered}",
        rows[0].case
    );

    for (index, row) in rows.iter().enumerate() {
        let expected = if index == 0 { "Stopping" } else { "InProgress" };
        let read = described(&emulator, row).await;
        assert_eq!(
            str_field(&read, "JobStatus"),
            expected,
            "case {:?}: expected {expected} after stopping {}/{}, got {read}",
            row.case,
            rows[0].category,
            rows[0].name
        );
    }
}
