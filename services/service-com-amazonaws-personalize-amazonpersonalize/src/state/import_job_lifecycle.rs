// SPDX-License-Identifier: CC0-1.0

//! The LIFECYCLE a submitted bulk import walks, and what rests on it.
//!
//! RULE: a dataset import job is work a create ACCEPTS rather than completes, so the status
//! every reader of the job reports is a pure function of the two instants its record stores
//! — the documented progression `CREATE PENDING > CREATE IN_PROGRESS` while the span the
//! import was given is still running, and only from the instant it falls due the terminal
//! status, `ACTIVE` or `CREATE FAILED` carrying the reason
//! (`smithy_query(query="doc", shape="DatasetImportJob", member="status")`: "A dataset
//! import job can be in one of the following states: CREATE PENDING > CREATE IN_PROGRESS >
//! ACTIVE -or- CREATE FAILED"). Everything that rests on the records such a job imports
//! ([`super::holds_records`], the precondition `CreateSolution` and `CreateFilter` are
//! admitted under) therefore counts a job only once it has reached `ACTIVE`.
//!
//! The rows span what the rule generalises over: WHERE in the job's span the read falls —
//! at the submission, inside each half of it, at the instant it falls due and long past it
//! — and WHICH outcome the run recorded, so neither the progression nor the terminal status
//! can be keyed to one position or one outcome. The behavioural recording's case (the first
//! read of a just-submitted job) is the first row.
//!
//! The first test drives the derivation itself over records this suite stores the instants
//! of, which is what lets a case state WHERE in the span it reads. The second pins what a
//! SUBMISSION owes the job it accepts — a whole import span, and never less than its
//! dataset's own readiness — over the composition the create stores its due instant from.
//! The third drives the rows of the first over the wire, through both readers of a job, so
//! the status a client is answered with is the one the rule derives. The create itself,
//! end to end over a real import, is driven by
//! `tests/all/inference_pipeline/import_readiness.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::import::IMPORT_RUNS_FOR;
use super::pipeline::{
    dataset_import_job_arn, dataset_import_job_of, import_completes_at, import_job_status,
    DatasetImportJobRecord, DEFAULT_IMPORT_MODE,
};
use super::{
    dataset_arn, dataset_group_arn, holds_records, is_creating, service_state, DatasetGroupRecord,
    DatasetRecord, STATUS_ACTIVE, STATUS_CREATE_FAILED, STATUS_CREATE_IN_PROGRESS,
    STATUS_CREATE_PENDING,
};

/// The region the seeded ARNs and the requests' SigV4 credential scope name.
const REGION: &str = super::DEFAULT_REGION;

/// The name the seeded dataset group, dataset and schema share.
const SEEDED: &str = "import-job-lifecycle";

/// The dataset type the seeded dataset holds, in the spelling an ARN carries.
const DATASET_TYPE: &str = "INTERACTIONS";

/// The span one seeded job's import is given, long enough that a row reading a fixed
/// fraction into it cannot be carried into the next phase by however long this host takes
/// to answer. The LENGTH is not what the rule is about — a job's phases are the fractions
/// of whatever span its record stores — so the rows below are positions within it.
const SPAN: Duration = Duration::from_secs(1_000);

/// The reason a run that could not read its data recorded, worded the way the import
/// reports the class.
const FAILED_REASON: &str = "No data was found at s3://personalize-emulator/import-job-lifecycle/.";

/// One row: where in the job's span the read falls, and which outcome the run recorded.
struct Row {
    case: &'static str,
    /// How far into [`SPAN`] the read falls, in thousandths — `0` is the submission itself
    /// and `1_000` the instant the job falls due; past that the job has been due for a
    /// while. Where inside the outstanding window the reported status changes from the
    /// first transient status to the second is this emulator's own derivation
    /// ([`super::progress_status`]); the model fixes the ORDER of the progression and the
    /// instant the terminal status falls due, which is what every row rests on.
    elapsed_per_mille: u32,
    /// `Some` for a run that could not be carried out, which is what makes the terminal
    /// status `CREATE FAILED` rather than `ACTIVE`.
    failure_reason: Option<&'static str>,
    /// The status the rule derives for that position and that outcome.
    expected: &'static str,
}

/// The positions and outcomes the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        // The behavioural recording's own step: the very first read after the submission.
        Row {
            case: "the first read after the submission",
            elapsed_per_mille: 0,
            failure_reason: None,
            expected: STATUS_CREATE_PENDING,
        },
        Row {
            case: "a quarter of the way through the import",
            elapsed_per_mille: 250,
            failure_reason: None,
            expected: STATUS_CREATE_PENDING,
        },
        Row {
            case: "inside the first half of an import that will fail",
            elapsed_per_mille: 400,
            failure_reason: Some(FAILED_REASON),
            expected: STATUS_CREATE_PENDING,
        },
        Row {
            case: "past the middle of the import",
            elapsed_per_mille: 600,
            failure_reason: None,
            expected: STATUS_CREATE_IN_PROGRESS,
        },
        Row {
            case: "nearly due",
            elapsed_per_mille: 900,
            failure_reason: None,
            expected: STATUS_CREATE_IN_PROGRESS,
        },
        Row {
            case: "past the middle of an import that will fail",
            elapsed_per_mille: 900,
            failure_reason: Some(FAILED_REASON),
            expected: STATUS_CREATE_IN_PROGRESS,
        },
        Row {
            case: "the instant the import falls due",
            elapsed_per_mille: 1_000,
            failure_reason: None,
            expected: STATUS_ACTIVE,
        },
        Row {
            case: "the instant a failed import falls due",
            elapsed_per_mille: 1_000,
            failure_reason: Some(FAILED_REASON),
            expected: STATUS_CREATE_FAILED,
        },
        Row {
            case: "long after the import completed",
            elapsed_per_mille: 3_000,
            failure_reason: None,
            expected: STATUS_ACTIVE,
        },
        Row {
            case: "long after the import failed",
            elapsed_per_mille: 3_000,
            failure_reason: Some(FAILED_REASON),
            expected: STATUS_CREATE_FAILED,
        },
    ]
}

/// The job name, and so the last segment of the ARN, the `ordinal`-th row's record is held
/// under.
fn job_name(ordinal: usize) -> String {
    format!("{SEEDED}-{ordinal}")
}

impl Row {
    /// The record a create would have written for a job submitted `elapsed_per_mille` of
    /// [`SPAN`] ago: `creation_date_time` is the submission and `active_at` the instant
    /// the clock owes it its terminal status, one whole span later.
    fn record(&self, ordinal: usize) -> DatasetImportJobRecord {
        let submitted_at = SystemTime::now() - SPAN * self.elapsed_per_mille / 1_000;
        let job_name = job_name(ordinal);
        DatasetImportJobRecord {
            dataset_import_job_arn: dataset_import_job_arn(REGION, &job_name),
            job_name,
            dataset_arn: dataset_arn(REGION, SEEDED, DATASET_TYPE),
            data_location: Some(format!("s3://personalize-emulator/{SEEDED}/")),
            role_arn: Some(format!("arn:aws:iam::000000000000:role/personalize-{SEEDED}")),
            import_mode: DEFAULT_IMPORT_MODE.to_string(),
            publish_attribution_metrics_to_s3: false,
            // The rows the run read, for a run that read any: a job that failed imported
            // nothing at all.
            imported_rows: usize::from(self.failure_reason.is_none()),
            creation_date_time: submitted_at,
            last_updated_date_time: submitted_at,
            active_at: submitted_at + SPAN,
            failure_reason: self.failure_reason.map(str::to_string),
            tags: Vec::new(),
        }
    }
}

/// A store holding the seeded dataset group and dataset, so the precondition every create
/// resting on imported records is admitted under has a group to be asked about.
fn seeded_store() -> (Arc<engine::InMemoryEngine>, String) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let group = dataset_group_arn(REGION, SEEDED);
    let dataset = dataset_arn(REGION, SEEDED, DATASET_TYPE);
    let created_at = SystemTime::now();
    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        state.dataset_groups.insert(
            group.clone(),
            DatasetGroupRecord {
                name: SEEDED.to_string(),
                dataset_group_arn: group.clone(),
                region: REGION.to_string(),
                role_arn: None,
                kms_key_arn: None,
                domain: None,
                creation_date_time: created_at,
                last_updated_date_time: created_at,
                active_at: created_at,
                tags: Vec::new(),
            },
        );
        state.datasets.insert(
            dataset.clone(),
            DatasetRecord {
                name: SEEDED.to_string(),
                dataset_arn: dataset,
                dataset_group_arn: group.clone(),
                dataset_type: DATASET_TYPE.to_string(),
                schema_arn: super::schema_arn(REGION, SEEDED),
                tracking_id: None,
                creation_date_time: created_at,
                last_updated_date_time: created_at,
                active_at: created_at,
                tags: Vec::new(),
                // The rows a completed import left behind. The precondition keys off the
                // JOB's status rather than off these, which is what the cases below show.
                imported: vec![[("USER_ID".to_string(), "u1".to_string())]
                    .into_iter()
                    .collect()],
                latest_update: None,
            },
        );
    }
    (engine, group)
}

/// The status of a dataset import job is derived from the span its record stores: the
/// documented transient statuses while the import is outstanding — `CREATE PENDING` in the
/// first half of that span and `CREATE IN_PROGRESS` in the second — and the terminal status
/// only from the instant it falls due, `CREATE FAILED` for a run that recorded a reason and
/// `ACTIVE` for one that did not.
///
/// And what rests on it follows: the group's readiness counts a job only once it reached
/// `ACTIVE`, however many records the import already left in the dataset, so the window in
/// which the creates fitted to those records are refused really exists.
#[test]
fn an_import_jobs_status_walks_the_documented_progression_across_its_span() {
    let (engine, group) = seeded_store();
    let state = service_state(&*engine).expect("the shared engine holds this state");

    for (ordinal, row) in rows().into_iter().enumerate() {
        let record = row.record(ordinal);
        let case = row.case;

        let status = import_job_status(&record);
        assert_eq!(
            status, row.expected,
            "case {case:?}: expected the job to read {:?}, got {status:?}",
            row.expected
        );
        // What the service treats as work still OUTSTANDING — the question a second
        // submission for the same dataset is refused on — follows the same progression.
        let outstanding = row.expected == STATUS_CREATE_PENDING
            || row.expected == STATUS_CREATE_IN_PROGRESS;
        assert_eq!(
            is_creating(status),
            outstanding,
            "case {case:?}: expected a job reading {status:?} to count as outstanding \
             ({outstanding}), got {}",
            is_creating(status)
        );

        // "If a dataset import job fails, provides the reason why": a job whose run has
        // not fallen due yet reports none, whatever the run recorded.
        let reported = dataset_import_job_of(&record);
        let expected_reason = row.failure_reason.filter(|_| status == STATUS_CREATE_FAILED);
        assert_eq!(
            reported.failure_reason.as_deref(),
            expected_reason,
            "case {case:?}: expected the reported failureReason to be {expected_reason:?}, got \
             {:?}",
            reported.failure_reason
        );
        assert_eq!(
            reported.status.as_deref(),
            Some(status),
            "case {case:?}: expected the reported job to carry the derived status {status:?}, \
             got {:?}",
            reported.status
        );

        // The precondition the creates fitted to the imported records are admitted under,
        // with this row's job the only one the store holds.
        let ready = {
            let mut store = state.lock();
            store.dataset_import_jobs.clear();
            store
                .dataset_import_jobs
                .insert(record.dataset_import_job_arn.clone(), record.clone());
            holds_records(&store, None, &group)
        };
        assert_eq!(
            ready,
            status == STATUS_ACTIVE,
            "case {case:?}: expected a group whose only import job reads {status:?} to hold \
             records only once that job is {STATUS_ACTIVE:?}, got {ready}"
        );
    }
}

/// A SUBMISSION leaves its job outstanding: the instant the clock owes a job its terminal
/// status is a whole import span after the submission, and never before the dataset the
/// job imports into is itself due — so the first read of a just-submitted job reports a
/// status it has not settled in, whatever state the dataset was in when it was submitted.
///
/// The rows span the states the dataset can be in when the job is submitted: already due,
/// due at that very instant, and still pending.
#[test]
fn a_submitted_import_falls_due_a_span_after_the_submission() {
    // A dataset's own readiness is the other instant the job's due instant is composed
    // from, so the rows place it before, at and after the submission.
    let rows: Vec<(&str, Duration, bool)> = vec![
        ("a dataset that has long been active", Duration::from_secs(600), false),
        ("a dataset due at the instant of the submission", Duration::ZERO, false),
        ("a dataset whose own create is still pending", Duration::from_secs(600), true),
    ];

    for (case, offset, dataset_pending) in rows {
        let submitted_at = SystemTime::now();
        let dataset_active_at = if dataset_pending {
            submitted_at + offset
        } else {
            submitted_at - offset
        };
        let due_at = import_completes_at(submitted_at, dataset_active_at);

        assert!(
            due_at >= submitted_at + IMPORT_RUNS_FOR,
            "case {case:?}: expected the import to stay outstanding for its whole span after \
             the submission, got {:?} after it",
            due_at.duration_since(submitted_at)
        );
        assert!(
            due_at >= dataset_active_at + IMPORT_RUNS_FOR,
            "case {case:?}: expected the import never to fall due before the dataset it imports \
             into, got {due_at:?} against a dataset due at {dataset_active_at:?}"
        );

        // The record a create writes for that submission, read the way the first
        // `DescribeDatasetImportJob` after it reads it.
        let mut record = rows_first_record();
        record.creation_date_time = submitted_at;
        record.last_updated_date_time = submitted_at;
        record.active_at = due_at;
        let status = import_job_status(&record);
        assert!(
            is_creating(status),
            "case {case:?}: expected the first read of a just-submitted job to report a status \
             it has not settled in, got {status:?}"
        );
    }
}

/// A record of the shape a create writes, for a case that supplies the instants itself.
fn rows_first_record() -> DatasetImportJobRecord {
    Row {
        case: "a just-submitted job",
        elapsed_per_mille: 0,
        failure_reason: None,
        expected: STATUS_CREATE_PENDING,
    }
    .record(0)
}

/// Call one operation of this service through the production router, returning the HTTP
/// status and the parsed response.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                 /personalize/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Both readers of a dataset import job answer a client the status the rule derives for it,
/// and withhold the failure reason of a run whose completion is not due yet — so a client
/// polling `DescribeDatasetImportJob`, and one watching `ListDatasetImportJobs`, observe the
/// same documented progression.
#[tokio::test]
async fn both_readers_report_the_derived_status_of_every_outstanding_job() {
    let (engine, _group) = seeded_store();
    let mut router = MultiServiceRouter::new();
    // The suite drives unsigned requests, so signature verification is off; the
    // `Authorization` header is still what routes the request and names the region.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));

    let rows = rows();
    let mut expected: Vec<(String, &'static str, Option<&'static str>)> =
        Vec::with_capacity(rows.len());
    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        for (ordinal, row) in rows.iter().enumerate() {
            let record = row.record(ordinal);
            expected.push((
                record.dataset_import_job_arn.clone(),
                row.expected,
                row.failure_reason.filter(|_| row.expected == STATUS_CREATE_FAILED),
            ));
            state
                .dataset_import_jobs
                .insert(record.dataset_import_job_arn.clone(), record);
        }
    }

    let (listed_status, listing) = call(&router, "ListDatasetImportJobs", json!({})).await;
    assert_eq!(
        listed_status, 200,
        "expected ListDatasetImportJobs to answer 200, got {listed_status} {listing:?}"
    );
    let summaries = listing["datasetImportJobs"]
        .as_array()
        .expect("the listing carries its jobs");

    for (arn, status, reason) in expected {
        let (describe_status, described) = call(
            &router,
            "DescribeDatasetImportJob",
            json!({ "datasetImportJobArn": arn }),
        )
        .await;
        assert_eq!(
            describe_status, 200,
            "case {arn:?}: expected DescribeDatasetImportJob to answer 200, got \
             {describe_status} {described:?}"
        );
        let job = &described["datasetImportJob"];
        assert_eq!(
            job["status"].as_str(),
            Some(status),
            "case {arn:?}: expected DescribeDatasetImportJob to report {status:?}, got {job}"
        );
        assert_eq!(
            job["failureReason"].as_str(),
            reason,
            "case {arn:?}: expected the reported failureReason to be {reason:?}, got {job}"
        );

        let summary = summaries
            .iter()
            .find(|summary| summary["datasetImportJobArn"].as_str() == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {arn:?}: expected the listing to carry the job"));
        assert_eq!(
            summary["status"].as_str(),
            Some(status),
            "case {arn:?}: expected ListDatasetImportJobs to report {status:?}, got {summary}"
        );
        assert_eq!(
            summary["failureReason"].as_str(),
            reason,
            "case {arn:?}: expected the summary's failureReason to be {reason:?}, got {summary}"
        );
    }
}
